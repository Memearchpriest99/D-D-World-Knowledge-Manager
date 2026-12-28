//! Lore search: by meaning when the embedding model is on, by keyword otherwise.

use std::path::Path;

use diagnostics::{log, Level, Origin};
use inference::{Ai, AiState, Priority};
use serde::{Deserialize, Serialize};
use serde_json::json;
use world_engine::{
    embedding_progress, keyword_search, keyword_search_with_secrets, semantic_search, EngineError,
    Label, VectorIndex, SECRET_LABEL,
};

/// The instruction Qwen3-Embedding expects before a query (documents are embedded as they are). The same
/// text was used for the recall measurements in the model spike.
pub const QUERY_PREFIX: &str =
    "Instruct: Given a question about a fantasy world, retrieve the lore entries that answer it.\nQuery: ";
/// The most results one search returns.
pub const SEARCH_LIMIT: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchMode {
    /// By meaning, over the public or the full index.
    Semantic,
    /// Words over titles and hooks only.
    Keyword,
}

/// Why a search fell back to keywords.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FallbackReason {
    /// The embedding model is not running.
    AiUnavailable,
    /// The model runs but no Node has been embedded yet.
    NotIndexed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoreHit {
    pub id: i64,
    pub title: String,
    pub hook: String,
    pub labels: Vec<Label>,
    /// Cosine similarity for a search by meaning; None for a keyword match.
    pub score: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoreSearch {
    pub mode: SearchMode,
    pub fallback: Option<FallbackReason>,
    /// For a search by meaning, whether the full index (with DM Secrets) was searched. For a keyword search, which
    /// reads titles and hooks only, whether a secret Node is among the hits: the only secret a keyword can give.
    pub include_secrets: bool,
    pub hits: Vec<LoreHit>,
}

impl LoreSearch {
    /// The hits scoring at least `min_score`, best match first. Empty is a weak match. A keyword hit has no score,
    /// so it is never in the list.
    pub fn relevant(&self, min_score: f32) -> Vec<&LoreHit> {
        self.hits
            .iter()
            .filter(|h| h.score.is_some_and(|s| s >= min_score))
            .collect()
    }
}

/// Searches the World for `query`. With the embedding model on, the query is embedded (foreground
/// priority) and matched against the public index, or the full index when `include_secrets`; otherwise
/// the result is a keyword search over titles and hooks, which reads no secret text. With secrets off a
/// secret Node is never a hit (ADR 0034).
pub fn search(
    ai: &Ai,
    model: &str,
    world: &Path,
    query: &str,
    include_secrets: bool,
) -> Result<LoreSearch, EngineError> {
    let result = retrieve(ai, model, world, query, include_secrets, SEARCH_LIMIT)?;
    log(
        Level::Info,
        Origin::Engine,
        "lore_search",
        json!({
            "mode": result.mode,
            "fallback": result.fallback,
            "include_secrets": result.include_secrets,
            "query_chars": query.chars().count(),
            "hits": result.hits.len(),
        }),
    );
    Ok(result)
}

/// The search itself, at most `limit` hits, without the log line: by meaning over the chosen index when the
/// embedding model is on and the World is indexed, else by keyword over titles and hooks. The Lore Assistant's
/// retrieval; the lore benchmark (ADR 0033) measures it.
pub fn retrieve(
    ai: &Ai,
    model: &str,
    world: &Path,
    query: &str,
    include_secrets: bool,
    limit: usize,
) -> Result<LoreSearch, EngineError> {
    let fallback = if ai.status().state != AiState::Ready {
        Some(FallbackReason::AiUnavailable)
    } else if embedding_progress(world, model)?.embedded == 0 {
        Some(FallbackReason::NotIndexed)
    } else {
        None
    };
    let result = match fallback {
        None => match ai.embed(&format!("{QUERY_PREFIX}{query}"), Priority::Foreground) {
            Ok(vector) => {
                let index = if include_secrets {
                    VectorIndex::Full
                } else {
                    VectorIndex::Public
                };
                let hits = semantic_search(world, model, &vector, index, limit)?;
                LoreSearch {
                    mode: SearchMode::Semantic,
                    fallback: None,
                    include_secrets,
                    hits: hits
                        .into_iter()
                        .map(|h| LoreHit {
                            id: h.id,
                            title: h.title,
                            hook: h.hook,
                            labels: h.labels,
                            score: Some(h.score),
                        })
                        .collect(),
                }
            }
            Err(_) => keywords(
                world,
                query,
                FallbackReason::AiUnavailable,
                limit,
                include_secrets,
            )?,
        },
        Some(reason) => keywords(world, query, reason, limit, include_secrets)?,
    };
    Ok(result)
}

fn keywords(
    world: &Path,
    query: &str,
    reason: FallbackReason,
    limit: usize,
    include_secrets: bool,
) -> Result<LoreSearch, EngineError> {
    let hits = if include_secrets {
        keyword_search_with_secrets(world, query, limit)?
    } else {
        keyword_search(world, query, limit)?
    };
    let hits: Vec<LoreHit> = hits
        .into_iter()
        .map(|h| LoreHit {
            id: h.id,
            title: h.title,
            hook: h.hook,
            labels: h.labels,
            score: None,
        })
        .collect();
    Ok(LoreSearch {
        mode: SearchMode::Keyword,
        fallback: Some(reason),
        include_secrets: hits
            .iter()
            .any(|h| h.labels.iter().any(|l| l.name == SECRET_LABEL)),
        hits,
    })
}
