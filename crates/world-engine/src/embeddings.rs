//! Embeddings (ADR 0012): two vectors per Node, kept in a derived table in the World file. The public
//! vector is built from the title, the Labels, the hook and the traits; the full vector also from the DM
//! Secrets. Each vector is tagged with the embedding model that made it and a hash of the text it was
//! made from, so a vector whose model or text no longer matches is stale.
//!
//! The engine never runs a model. It says which vectors are stale and what text each should embed,
//! stores the vectors it is given, and searches them by brute-force cosine similarity. Vectors are derived
//! data: storing one bumps no revision and records no undo step (ADR 0020), a Node delete removes its
//! vectors, and Checkpoints copy them with the rest of the file (ADR 0019).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::mentions::visible_text;
use super::search::SearchHit;
use super::secrets;
use super::{classify, connect, load_nodes, require_node, EngineError, Node};

/// The length of every stored vector (Qwen3-Embedding-0.6B at full size).
pub const EMBEDDING_DIMENSIONS: usize = 1024;
/// The most characters embedded for one vector: the embedding model reads 512 tokens.
pub const EMBED_TEXT_LIMIT: usize = 1600;

/// Which of a Node's two vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VectorIndex {
    /// Title, Labels, hook and traits. Searched unless the DM includes secrets.
    Public,
    /// Everything in the public vector plus the DM Secrets.
    Full,
}

impl VectorIndex {
    const ALL: [VectorIndex; 2] = [VectorIndex::Public, VectorIndex::Full];

    fn as_str(self) -> &'static str {
        match self {
            VectorIndex::Public => "public",
            VectorIndex::Full => "full",
        }
    }
}

/// A vector to (re)compute: the text to embed and the hash to store it under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingJob {
    pub node_id: i64,
    pub index: VectorIndex,
    pub text: String,
    pub content_hash: String,
}

/// How many Nodes have both vectors fresh for the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingProgress {
    pub nodes: usize,
    pub embedded: usize,
}

/// One semantic search result. `score` is the cosine similarity, 1 at best.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SemanticHit {
    pub id: i64,
    pub title: String,
    pub hook: String,
    pub labels: Vec<super::Label>,
    pub score: f32,
}

/// The text a Node's vector is made from. Mentions read as the title they show. The secrets go before
/// the traits in the full text, one line each in the DM's order, so a long trait list cannot push them past the
/// length limit.
fn vector_text(node: &Node, secrets: &[String], index: VectorIndex) -> String {
    let mut text = node.title.clone();
    if !node.labels.is_empty() {
        let names: Vec<&str> = node.labels.iter().map(|l| l.name.as_str()).collect();
        text += &format!("\nType: {}", names.join(", "));
    }
    if !node.hook.is_empty() {
        text += &format!("\nHook: {}", visible_text(&node.hook));
    }
    if index == VectorIndex::Full {
        for secret in secrets {
            text += &format!("\nDM Secrets: {}", visible_text(secret));
        }
    }
    if !node.traits.is_empty() {
        text += "\nTraits:";
        for t in &node.traits {
            text += &format!("\n- {}", visible_text(t));
        }
    }
    match text.char_indices().nth(EMBED_TEXT_LIMIT) {
        Some((cut, _)) => text[..cut].to_string(),
        None => text,
    }
}

fn hash_of(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn job(node: &Node, secrets: &[String], index: VectorIndex) -> EmbeddingJob {
    let text = vector_text(node, secrets, index);
    EmbeddingJob {
        node_id: node.id,
        index,
        content_hash: hash_of(&text),
        text,
    }
}

/// Every Node's id, oldest first.
fn all_node_ids(conn: &Connection, path: &Path) -> Result<Vec<i64>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT id FROM nodes ORDER BY id")
        .map_err(|e| classify(path, e))?;
    let ids = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<i64>>>()
        .map_err(|e| classify(path, e))?;
    Ok(ids)
}

/// The (node, index) pairs whose stored vector was made by `model`, with the hash it was made from.
fn stored_tags(
    conn: &Connection,
    path: &Path,
    model: &str,
) -> Result<HashMap<(i64, String), String>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT node_id, kind, content_hash FROM node_vectors WHERE model = ?1")
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![model], |row| {
            Ok(((row.get(0)?, row.get(1)?), row.get(2)?))
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<HashMap<(i64, String), String>>>()
        .map_err(|e| classify(path, e))?;
    Ok(rows)
}

fn stale_on(conn: &Connection, path: &Path, model: &str) -> Result<Vec<EmbeddingJob>, EngineError> {
    let tags = stored_tags(conn, path, model)?;
    let ids = all_node_ids(conn, path)?;
    let mut nodes = load_nodes(conn, path, &ids)?;
    nodes.sort_by_key(|n| n.id);
    let secret_texts = secrets::texts_of_many(conn, path, &ids)?;
    let secret = secrets::secret_ids_of(conn, path, &ids)?;
    let mut jobs = Vec::new();
    for node in &nodes {
        let texts = secret_texts.get(&node.id).map_or(&[][..], Vec::as_slice);
        for index in VectorIndex::ALL {
            // A secret Node has only the full vector: its public text is never made (ADR 0034).
            if index == VectorIndex::Public && secret.contains(&node.id) {
                continue;
            }
            let wanted = job(node, texts, index);
            let stored = tags.get(&(node.id, index.as_str().to_string()));
            if stored != Some(&wanted.content_hash) {
                jobs.push(wanted);
            }
        }
    }
    Ok(jobs)
}

/// Every vector that is missing or stale for `model` (made by another model, or from text the Node no
/// longer has), oldest Node first, public before full.
pub fn stale_embeddings(path: &Path, model: &str) -> Result<Vec<EmbeddingJob>, EngineError> {
    let conn = connect(path)?;
    stale_on(&conn, path, model)
}

/// How many Nodes there are and how many have both vectors fresh for `model`.
pub fn embedding_progress(path: &Path, model: &str) -> Result<EmbeddingProgress, EngineError> {
    let conn = connect(path)?;
    let nodes = all_node_ids(&conn, path)?.len();
    let stale: HashSet<i64> = stale_on(&conn, path, model)?
        .into_iter()
        .map(|j| j.node_id)
        .collect();
    Ok(EmbeddingProgress {
        nodes,
        embedded: nodes - stale.len(),
    })
}

/// Stores a vector made by `model` from the text whose hash is `content_hash`. Returns false, storing
/// nothing, when the Node is gone or its text has changed since the job was handed out (the vector is
/// out of date; the next refresh makes a new one). Records no undo step and leaves the revision alone.
pub fn store_embedding(
    path: &Path,
    node_id: i64,
    index: VectorIndex,
    model: &str,
    content_hash: &str,
    vector: &[f32],
) -> Result<bool, EngineError> {
    if vector.len() != EMBEDDING_DIMENSIONS || vector.iter().any(|x| !x.is_finite()) {
        return Err(EngineError::InvalidVector {
            length: vector.len(),
            expected: EMBEDDING_DIMENSIONS,
        });
    }
    let unit = normalized(vector);
    // Held like a write, so a vector never lands in a file that a restore is replacing.
    let _histories = super::undo::lock_history();
    let conn = connect(path)?;
    if require_node(&conn, path, node_id).is_err() {
        return Ok(false);
    }
    let node = load_nodes(&conn, path, &[node_id])?
        .pop()
        .ok_or(EngineError::NodeNotFound(node_id))?;
    if index == VectorIndex::Public && secrets::has_secret_label(&conn, path, node_id)? {
        return Ok(false);
    }
    let texts = secrets::texts_of(&conn, path, node_id)?;
    if job(&node, &texts, index).content_hash != content_hash {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO node_vectors (node_id, kind, model, content_hash, vector)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (node_id, kind) DO UPDATE SET
             model = excluded.model, content_hash = excluded.content_hash, vector = excluded.vector",
        params![node_id, index.as_str(), model, content_hash, to_blob(&unit)],
    )
    .map_err(|e| classify(path, e))?;
    Ok(true)
}

fn normalized(vector: &[f32]) -> Vec<f32> {
    let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm <= f32::EPSILON {
        return vector.to_vec();
    }
    vector.iter().map(|x| x / norm).collect()
}

fn to_blob(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn from_blob(blob: &[u8]) -> Vec<f32> {
    blob.as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

/// Candidates loaded per round while walking the ranking for fresh vectors.
const SEARCH_BATCH: usize = 64;

/// Marks every stored vector stale: no text hashes to the empty string, so each one now differs from
/// the text its Node has. Used when a restore brings back a file whose vectors may not match its text
/// (ADR 0019). The refresh replaces them.
pub(crate) fn mark_vectors_stale(conn: &Connection, path: &Path) -> Result<(), EngineError> {
    conn.execute("UPDATE node_vectors SET content_hash = ''", [])
        .map_err(|e| classify(path, e))?;
    Ok(())
}

/// Deletes the public vector of each secret Node, or of just `node_id` when given (ADR 0034). Called in the write that
/// adds the Secret Label, and in undo's replay, which does not go through the label write. Vectors are not journaled.
pub(crate) fn drop_secret_public_vectors(
    conn: &Connection,
    path: &Path,
    node_id: Option<i64>,
) -> Result<(), EngineError> {
    conn.execute(
        &format!(
            "DELETE FROM node_vectors WHERE kind = 'public' AND (?1 IS NULL OR node_id = ?1)
             AND node_id IN ({})",
            secrets::secret_ids_sql(2)
        ),
        params![node_id, super::SECRET_LABEL],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// The Nodes whose `index` vector from `model` is most similar to `query` (cosine), best first, at most
/// `limit`. Nodes scoring zero or less are left out. The public index holds no secrets, so a phrase found
/// only in DM Secrets is never returned from it. A stale vector (its Node's text has changed since it was
/// made, or a restore marked it) is skipped until the refresh replaces it, so a moved sentence cannot match
/// through its old text; a stale Node is not an error. Vectors from another model never count.
pub fn semantic_search(
    path: &Path,
    model: &str,
    query: &[f32],
    index: VectorIndex,
    limit: usize,
) -> Result<Vec<SemanticHit>, EngineError> {
    let conn = connect(path)?;
    let query = normalized(query);
    // The public index never returns a secret Node, even one whose public vector a past write left in the file.
    let hide_secrets = index == VectorIndex::Public;
    let sql = format!(
        "SELECT node_id, vector, content_hash FROM node_vectors
         WHERE model = ?1 AND kind = ?2
           AND (?3 = 0 OR node_id NOT IN ({}))",
        secrets::secret_ids_sql(4)
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(
            params![
                model,
                index.as_str(),
                !hide_secrets as i64,
                super::SECRET_LABEL
            ],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .map_err(|e| classify(path, e))?;
    let mut scored: Vec<(f32, i64, String)> = Vec::new();
    for row in rows {
        let (id, blob, stored_hash) = row.map_err(|e| classify(path, e))?;
        let vector = from_blob(&blob);
        if vector.len() != query.len() {
            continue;
        }
        let score: f32 = vector.iter().zip(&query).map(|(a, b)| a * b).sum();
        if score > 0.0 {
            scored.push((score, id, stored_hash));
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));

    // Walk the ranking best first, keeping only fresh vectors, until `limit` hits are found.
    let mut hits = Vec::new();
    if limit == 0 {
        return Ok(hits);
    }
    for batch in scored.chunks(SEARCH_BATCH) {
        let ids: Vec<i64> = batch.iter().map(|(_, id, _)| *id).collect();
        let mut nodes: HashMap<i64, Node> = load_nodes(&conn, path, &ids)?
            .into_iter()
            .map(|n| (n.id, n))
            .collect();
        let secret_texts = secrets::texts_of_many(&conn, path, &ids)?;
        for (score, id, stored_hash) in batch {
            let Some(node) = nodes.remove(id) else {
                continue;
            };
            let texts = secret_texts.get(id).map_or(&[][..], Vec::as_slice);
            if job(&node, texts, index).content_hash != *stored_hash {
                continue;
            }
            hits.push(SemanticHit {
                id: node.id,
                title: node.title,
                hook: node.hook,
                labels: node.labels,
                score: *score,
            });
            if hits.len() == limit {
                return Ok(hits);
            }
        }
    }
    Ok(hits)
}

/// The fallback when the embedding model is unavailable: Nodes whose title or hook contains any word of
/// `query` (or a word starting with it), best first by full-text rank with titles weighted above hooks.
/// Traits and DM Secrets are never searched. Secret Nodes (ADR 0034) are left out, before the limit: the DM's
/// own title search is `search_nodes`, and the assistant with secrets on uses `keyword_search_with_secrets`.
pub fn keyword_search(
    path: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchHit>, EngineError> {
    keyword_search_on(path, query, limit, false)
}

/// `keyword_search`, with the secret Nodes included: for the assistant when it includes DM Secrets (ADR 0034).
pub fn keyword_search_with_secrets(
    path: &Path,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchHit>, EngineError> {
    keyword_search_on(path, query, limit, true)
}

fn keyword_search_on(
    path: &Path,
    query: &str,
    limit: usize,
    include_secrets: bool,
) -> Result<Vec<SearchHit>, EngineError> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"*", w.to_lowercase()))
        .collect();
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let expression = format!("{{title hook}} : ({})", words.join(" OR "));
    let conn = connect(path)?;
    let sql = format!(
        "SELECT rowid FROM node_fts WHERE node_fts MATCH ?1
           AND (?3 = 0 OR rowid NOT IN ({}))
         ORDER BY bm25(node_fts, 4.0, 1.0, 0.0), rowid LIMIT ?2",
        secrets::secret_ids_sql(4)
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| classify(path, e))?;
    let ids = stmt
        .query_map(
            params![
                expression,
                limit as i64,
                !include_secrets as i64,
                super::SECRET_LABEL
            ],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<i64>>>()
        .map_err(|e| classify(path, e))?;
    let mut nodes: HashMap<i64, Node> = load_nodes(&conn, path, &ids)?
        .into_iter()
        .map(|n| (n.id, n))
        .collect();
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            nodes.remove(&id).map(|n| SearchHit {
                id: n.id,
                title: n.title,
                hook: n.hook,
                labels: n.labels,
            })
        })
        .collect())
}
