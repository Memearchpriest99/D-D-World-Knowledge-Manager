//! Mentions: `@` references inside a Node's text, and the Edges they create (ADR 0005).
//!
//! A mention is stored in the text as the token `@[<title shown>](node:<id>)`. The id is the
//! reference; the title is a snapshot that renames keep current, so the text still reads
//! correctly without a lookup. Reconciling a Node's mentions creates one default-Predicate
//! Edge per mentioned Node, and removes a mention Edge only while its Predicate is still the
//! default. Renaming a predicate clears the mention flag, which makes the Edge permanent.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::path::Path;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use super::known_by::known_by_columns;
use super::{classify, edge_from_row, load_node, write_world, Edge, EngineError, Node, HOOK_LIMIT};

/// Reads a Node's trait bullets. A damaged list is an error, never silently emptied.
pub(crate) fn parse_traits(json: &str, path: &Path) -> Result<Vec<String>, EngineError> {
    serde_json::from_str(json).map_err(|_| EngineError::CorruptWorld(path.to_path_buf()))
}

/// The Predicate a mention gives its Edge until the DM renames it.
pub const MENTION_PREDICATE: &str = "is mentioned";

pub(crate) const TOKEN_MIDDLE: &str = "](node:";

/// One of the editable text fields of a Node. A trait is addressed by its bullet position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "field", content = "index", rename_all = "lowercase")]
pub enum TextField {
    Hook,
    Trait(usize),
}

/// The result of a text change: the saved Node, the mention Edges it now has, and what was
/// created or removed to get there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextChange {
    pub node: Node,
    /// Every Edge from this Node that came from a mention, after reconciling.
    pub mention_edges: Vec<Edge>,
    pub created: Vec<Edge>,
    /// Ids of mention Edges removed because their mention was taken out of the text.
    pub removed: Vec<i64>,
}

/// Saves one text field of a Node and reconciles its mention Edges. Blank trait text removes
/// the bullet. The hook limit counts the text a mention shows, not its stored token. Edits that
/// pass the same group key within a short pause are one undo step.
pub fn set_node_text(
    path: &Path,
    node_id: i64,
    field: TextField,
    text: &str,
    group: Option<&str>,
) -> Result<TextChange, EngineError> {
    write_world(path, group, |tx| {
        let (mut hook, traits_json): (String, String) = tx
            .query_row(
                "SELECT hook, traits FROM nodes WHERE id = ?1",
                params![node_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => EngineError::NodeNotFound(node_id),
                e => classify(path, e),
            })?;
        let mut traits: Vec<String> = parse_traits(&traits_json, path)?;
        let value = text.trim();
        match field {
            TextField::Hook => {
                let length = visible_text(value).chars().count();
                if length > HOOK_LIMIT {
                    return Err(EngineError::HookTooLong {
                        length,
                        limit: HOOK_LIMIT,
                    });
                }
                hook = value.to_string();
            }
            TextField::Trait(index) => {
                let len = traits.len();
                if index > len {
                    return Err(EngineError::TraitNotFound(index));
                }
                match (index < len, value.is_empty()) {
                    (true, true) => {
                        traits.remove(index);
                    }
                    (true, false) => traits[index] = value.to_string(),
                    (false, false) => traits.push(value.to_string()),
                    (false, true) => {}
                }
            }
        }
        let traits_json = serde_json::to_string(&traits).map_err(io::Error::other)?;
        let before = mentions_of(tx, path, node_id)?;
        tx.execute(
            "UPDATE nodes SET hook = ?1, traits = ?2 WHERE id = ?3",
            params![hook, traits_json, node_id],
        )
        .map_err(|e| classify(path, e))?;
        let (created, removed) = reconcile(tx, path, node_id, &before)?;
        let mention_edges = mention_edges_of(tx, path, node_id)?;
        let node = load_node(tx, path, node_id)?;
        let step = format!("Edit Node {}", node.title);
        Ok((
            TextChange {
                node,
                mention_edges,
                created,
                removed,
            },
            step,
        ))
    })
}

/// Where a Node's text names each Node: the Nodes its hook or traits name (`public`), and, for each Node that its secrets
/// name (`secret`, whether or not public text names it too), the ids of the secrets that name it. Only Nodes that exist
/// and are not the Node itself are counted.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Mentions {
    pub(crate) public: BTreeSet<i64>,
    pub(crate) secret: BTreeMap<i64, Vec<i64>>,
}

/// Where the Node's text names each Node now (see `Mentions`). A save reads it before it writes, so reconcile can tell
/// a mention that is new in public text from one that was there all along.
pub(crate) fn mentions_of(
    tx: &Transaction,
    path: &Path,
    source: i64,
) -> Result<Mentions, EngineError> {
    let (hook, traits_json): (String, String) = tx
        .query_row(
            "SELECT hook, traits FROM nodes WHERE id = ?1",
            params![source],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| classify(path, e))?;
    let traits = parse_traits(&traits_json, path)?;
    let mut public = BTreeSet::new();
    for text in std::iter::once(&hook).chain(&traits) {
        for id in mentioned_ids(text) {
            if id != source && node_exists(tx, path, id)? {
                public.insert(id);
            }
        }
    }
    let secret_rows: Vec<(i64, String)> = {
        let mut stmt = tx
            .prepare("SELECT id, text FROM secrets WHERE node_id = ?1 ORDER BY position, id")
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![source], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| classify(path, e))?
    };
    let mut secret: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for (secret_id, text) in secret_rows {
        for id in mentioned_ids(&text) {
            if id != source && node_exists(tx, path, id)? {
                secret.entry(id).or_default().push(secret_id);
            }
        }
    }
    Ok(Mentions { public, secret })
}

/// Brings the mention Edges from `source` in line with the mentions in its current text (ADR 0034). `before` is what the
/// text named before this save: an Edge is created only for a mention not in it, so a mention Edge the DM deleted by hand
/// stays deleted while its mention is unchanged. Returns the Edges created and the ids of the Edges removed.
pub(super) fn reconcile(
    tx: &Transaction,
    path: &Path,
    source: i64,
    before: &Mentions,
) -> Result<(Vec<Edge>, Vec<i64>), EngineError> {
    let found = mentions_of(tx, path, source)?;
    let wanted: BTreeSet<i64> = found
        .public
        .iter()
        .chain(found.secret.keys())
        .copied()
        .collect();

    let mut mention_edges: Vec<(i64, i64, String)> = Vec::new();
    {
        let mut stmt = tx
            .prepare(
                "SELECT id, target, predicate FROM edges WHERE source = ?1 AND from_mention = 1",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![source], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            mention_edges.push(row.map_err(|e| classify(path, e))?);
        }
    }
    let mut removed = Vec::new();
    for (edge_id, target, predicate) in mention_edges {
        if !wanted.contains(&target) && predicate == MENTION_PREDICATE {
            tx.execute("DELETE FROM edges WHERE id = ?1", params![edge_id])
                .map_err(|e| classify(path, e))?;
            removed.push(edge_id);
        }
    }

    let mut created_ids = Vec::new();
    for &target in &wanted {
        if before.public.contains(&target) || before.secret.contains_key(&target) {
            continue;
        }
        let existing: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM edges WHERE source = ?1 AND target = ?2",
                params![source, target],
                |row| row.get(0),
            )
            .map_err(|e| classify(path, e))?;
        if existing == 0 {
            tx.execute(
                "INSERT INTO edges (source, target, predicate, from_mention) VALUES (?1, ?2, ?3, 1)",
                params![source, target, MENTION_PREDICATE],
            )
            .map_err(|e| classify(path, e))?;
            created_ids.push(tx.last_insert_rowid());
        }
    }
    settle_owned_edges(tx, path, source, &found, before)?;
    let created = created_ids
        .into_iter()
        .map(|id| edge_by_id(tx, path, id))
        .collect::<Result<Vec<Edge>, EngineError>>()?;
    Ok((created, removed))
}

/// Sets each Edge that `source` owns to what its texts say (ADR 0034). An Edge is owned by `source` when it is a mention
/// Edge from `source`, or a secret Edge that touches `source` and whose secrets (its rows) all belong to `source`, or a
/// secret Edge with no rows that touches `source`. A secret Edge whose rows belong to another Node is left alone.
/// For a mention Edge and for one with rows, public text decides: the other end in public text makes it public, and
/// otherwise its rows are the secrets of `source` that name it. A secret Edge with no rows is public only when public text
/// names the other end newly in this save. Otherwise it stays secret: with the secrets of `source` that name the other end
/// as its rows when no public text names it, and with no rows when public text names it (named before this save too), so
/// a save that changes nothing adds no rows. Only what differs is written.
fn settle_owned_edges(
    tx: &Transaction,
    path: &Path,
    source: i64,
    found: &Mentions,
    before: &Mentions,
) -> Result<(), EngineError> {
    let candidates: Vec<(i64, i64, i64, bool, bool)> = {
        let mut stmt = tx
            .prepare(
                "SELECT id, source, target, from_mention, secret FROM edges
                 WHERE (source = ?1 OR target = ?1)
                   AND (secret = 1 OR (source = ?1 AND from_mention = 1))
                 ORDER BY id",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![source], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .map_err(|e| classify(path, e))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| classify(path, e))?
    };
    // Who holds the secrets of each secret Edge that touches `source`, read in one query: (holder, secret id) per row.
    let mut rows_of: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
    {
        let mut stmt = tx
            .prepare(
                "SELECT se.edge_id, s.node_id, se.secret_id FROM secret_edges se
                 JOIN secrets s ON s.id = se.secret_id
                 JOIN edges e ON e.id = se.edge_id
                 WHERE e.secret = 1 AND (e.source = ?1 OR e.target = ?1)",
            )
            .map_err(|e| classify(path, e))?;
        let rows = stmt
            .query_map(params![source], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(|e| classify(path, e))?;
        for row in rows {
            let (edge_id, holder, secret_id) = row.map_err(|e| classify(path, e))?;
            rows_of
                .entry(edge_id)
                .or_default()
                .push((holder, secret_id));
        }
    }
    for (edge_id, from, to, from_mention, secret) in candidates {
        let rows = rows_of.remove(&edge_id).unwrap_or_default();
        let mention_edge = from_mention && from == source;
        let owned =
            mention_edge || rows.is_empty() || rows.iter().all(|&(holder, _)| holder == source);
        if !owned {
            continue;
        }
        let other = if from == source { to } else { from };
        let public_now = found.public.contains(&other);
        let names: Vec<i64> = found.secret.get(&other).cloned().unwrap_or_default();
        let public_decides = mention_edge || !rows.is_empty();
        let (wanted_secret, wanted_rows) = if public_decides {
            if public_now {
                (false, Vec::new())
            } else {
                (true, names)
            }
        } else if public_now && !before.public.contains(&other) {
            (false, Vec::new())
        } else {
            // Without rows the link stays secret. Public text that named the other end before this save adds no rows,
            // so the link is not reopened by a save that changes nothing; otherwise the rows are the names in secrets.
            (true, if public_now { Vec::new() } else { names })
        };
        if wanted_secret != secret {
            tx.execute(
                "UPDATE edges SET secret = ?2 WHERE id = ?1",
                params![edge_id, wanted_secret],
            )
            .map_err(|e| classify(path, e))?;
        }
        if wanted_secret {
            tx.execute(
                "DELETE FROM edge_audiences WHERE edge_id = ?1",
                params![edge_id],
            )
            .map_err(|e| classify(path, e))?;
            // A secret link has no Known by of its own. When it opens again it is known to everyone, not to the
            // Nodes it had before (ADR 0034).
            tx.execute(
                "UPDATE edges SET known_by_scope = 'everyone', being_hidden = 0 WHERE id = ?1
                   AND (known_by_scope <> 'everyone' OR being_hidden <> 0)",
                params![edge_id],
            )
            .map_err(|e| classify(path, e))?;
        }
        let current: Vec<i64> = rows
            .iter()
            .filter(|&&(holder, _)| holder == source)
            .map(|&(_, secret_id)| secret_id)
            .collect();
        for secret_id in current.iter().filter(|id| !wanted_rows.contains(id)) {
            tx.execute(
                "DELETE FROM secret_edges WHERE secret_id = ?1 AND edge_id = ?2",
                params![secret_id, edge_id],
            )
            .map_err(|e| classify(path, e))?;
        }
        for secret_id in wanted_rows.iter().filter(|id| !current.contains(id)) {
            tx.execute(
                "INSERT INTO secret_edges (secret_id, edge_id) VALUES (?1, ?2)",
                params![secret_id, edge_id],
            )
            .map_err(|e| classify(path, e))?;
        }
    }
    Ok(())
}

/// Rewrites every mention of `id` in other Nodes' text so it shows `new_title`.
pub(super) fn show_new_title(
    tx: &Transaction,
    path: &Path,
    id: i64,
    new_title: &str,
) -> Result<(), EngineError> {
    rewrite_mentions_of(tx, path, id, |m| Some(token(m.id, new_title)))
}

/// Turns every mention of `id` in other Nodes' text into plain `title` text.
pub(super) fn show_as_plain_text(
    tx: &Transaction,
    path: &Path,
    id: i64,
    title: &str,
) -> Result<(), EngineError> {
    rewrite_mentions_of(tx, path, id, |_| Some(title.to_string()))
}

/// The stored token for a mention of Node `id` that shows `title`.
fn token(id: i64, title: &str) -> String {
    format!("@[{title}](node:{id})")
}

/// The text a mention shows in place of its token, for every mention in `text`.
pub fn visible_text(text: &str) -> String {
    rewrite(text, |m| Some(m.title.clone()))
}

/// The distinct Nodes a text mentions, in order of first mention (Nodes that may not exist).
pub(crate) fn mentioned_ids(text: &str) -> Vec<i64> {
    let mut ids = Vec::new();
    for mention in scan(text) {
        if !ids.contains(&mention.id) {
            ids.push(mention.id);
        }
    }
    ids
}

/// The text with every mention reduced to its Node id, so a rename does not change it.
pub(crate) fn id_only_text(text: &str) -> String {
    rewrite(text, |m| Some(format!("@[](node:{})", m.id)))
}

/// One mention token found in a text.
struct Mention {
    start: usize,
    end: usize,
    title: String,
    id: i64,
}

/// Finds every well-formed mention token. Only ASCII delimiters are searched, so the
/// byte offsets are always character boundaries.
fn scan(text: &str) -> Vec<Mention> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(rel) = text[from..].find("@[") {
        let start = from + rel;
        let title_start = start + 2;
        let Some(rel_middle) = text[title_start..].find(TOKEN_MIDDLE) else {
            break;
        };
        let title_end = title_start + rel_middle;
        let digits_start = title_end + TOKEN_MIDDLE.len();
        let digits = text[digits_start..]
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let digits_end = digits_start + digits;
        if digits > 0 && text[digits_end..].starts_with(')') {
            if let Ok(id) = text[digits_start..digits_end].parse::<i64>() {
                found.push(Mention {
                    start,
                    end: digits_end + 1,
                    title: text[title_start..title_end].to_string(),
                    id,
                });
                from = digits_end + 1;
                continue;
            }
        }
        from = start + 2;
    }
    found
}

/// Rebuilds `text`, replacing each mention for which `f` returns Some. Other text is kept as it is.
fn rewrite(text: &str, mut f: impl FnMut(&Mention) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for mention in scan(text) {
        if let Some(replacement) = f(&mention) {
            out.push_str(&text[last..mention.start]);
            out.push_str(&replacement);
            last = mention.end;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Rewrites the mentions of `id` in the text of every Node that mentions it.
fn rewrite_mentions_of(
    tx: &Transaction,
    path: &Path,
    id: i64,
    replacement: impl Fn(&Mention) -> Option<String>,
) -> Result<(), EngineError> {
    let pattern = format!("%(node:{id})%");
    let mut stmt = tx
        .prepare(
            "SELECT id, hook, traits FROM nodes
             WHERE hook LIKE ?1 OR traits LIKE ?1
                OR id IN (SELECT node_id FROM secrets WHERE text LIKE ?1)",
        )
        .map_err(|e| classify(path, e))?;
    let rows: Vec<(i64, String, String)> = stmt
        .query_map(params![pattern], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| classify(path, e))?;
    drop(stmt);
    for (node_id, hook, traits_json) in rows {
        let only_id =
            |text: &str| rewrite(text, |m| if m.id == id { replacement(m) } else { None });
        let hook = only_id(&hook);
        let traits: Vec<String> = parse_traits(&traits_json, path)?
            .iter()
            .map(|t| only_id(t))
            .collect();
        let traits_json = serde_json::to_string(&traits).map_err(io::Error::other)?;
        tx.execute(
            "UPDATE nodes SET hook = ?1, traits = ?2 WHERE id = ?3",
            params![hook, traits_json, node_id],
        )
        .map_err(|e| classify(path, e))?;
        let secret_rows: Vec<(i64, String)> = {
            let mut stmt = tx
                .prepare("SELECT id, text FROM secrets WHERE node_id = ?1")
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map(params![node_id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| classify(path, e))?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|e| classify(path, e))?
        };
        for (secret_id, text) in secret_rows {
            let shown = only_id(&text);
            if shown != text {
                tx.execute(
                    "UPDATE secrets SET text = ?1 WHERE id = ?2",
                    params![shown, secret_id],
                )
                .map_err(|e| classify(path, e))?;
            }
        }
    }
    Ok(())
}

fn node_exists(tx: &Transaction, path: &Path, id: i64) -> Result<bool, EngineError> {
    let found: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM nodes WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    Ok(found > 0)
}

fn edge_by_id(conn: &Connection, path: &Path, id: i64) -> Result<Edge, EngineError> {
    conn.query_row(
        &format!(
            "SELECT id, source, target, predicate, time_state, certainty, containment, secret{}
             FROM edges WHERE id = ?1",
            known_by_columns("edges")
        ),
        params![id],
        edge_from_row,
    )
    .map_err(|e| classify(path, e))
}

/// Every Edge from `source` that came from a mention, oldest first.
fn mention_edges_of(conn: &Connection, path: &Path, source: i64) -> Result<Vec<Edge>, EngineError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, source, target, predicate, time_state, certainty, containment, secret{}
             FROM edges WHERE source = ?1 AND from_mention = 1 ORDER BY id",
            known_by_columns("edges")
        ))
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map(params![source], edge_from_row)
        .map_err(|e| classify(path, e))?;
    rows.collect::<rusqlite::Result<Vec<Edge>>>()
        .map_err(|e| classify(path, e))
}
