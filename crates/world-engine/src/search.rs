//! Title search for the DM's search box and, later, the `@` autocomplete.
//! Titles are matched case-insensitively with a small scorer: exact, prefix, word
//! prefix, substring, all words, then a typo allowance. DM Secrets, hooks and traits
//! are never searched.

use std::path::Path;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{classify, connect, load_node, require_label, EngineError, Label};

/// The most hits one search returns, best first.
pub const SEARCH_LIMIT: usize = 20;

/// One match: enough to tell apart Nodes that share a title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub id: i64,
    pub title: String,
    pub hook: String,
    /// The Labels on this Node, sorted by name.
    pub labels: Vec<Label>,
}

/// Nodes whose title matches `query`, best match first, at most SEARCH_LIMIT.
/// An empty query matches nothing. `label_id`, when given, keeps only Nodes carrying that Label
/// and fails if the Label does not exist.
pub fn search_nodes(
    path: &Path,
    query: &str,
    label_id: Option<i64>,
) -> Result<Vec<SearchHit>, EngineError> {
    let conn = connect(path)?;
    if let Some(id) = label_id {
        require_label(&conn, path, id)?;
    }
    let query = normalize_query(query);
    if query.is_empty() {
        return Ok(Vec::new());
    }

    let candidates: Vec<(i64, String)> = match label_id {
        None => {
            let mut stmt = conn
                .prepare("SELECT id, title FROM nodes")
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| classify(path, e))?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|e| classify(path, e))?
        }
        Some(label) => {
            let mut stmt = conn
                .prepare(
                    "SELECT n.id, n.title FROM nodes n
                     JOIN node_labels nl ON nl.node_id = n.id
                     WHERE nl.label_id = ?1",
                )
                .map_err(|e| classify(path, e))?;
            let rows = stmt
                .query_map(params![label], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| classify(path, e))?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|e| classify(path, e))?
        }
    };

    let mut scored: Vec<(u32, usize, String, i64)> = candidates
        .into_iter()
        .filter_map(|(id, title)| {
            score_title(&query, &title).map(|score| (score, title.chars().count(), title, id))
        })
        .collect();
    // Best score first, then shorter titles, then alphabetical, then oldest Node.
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.cmp(&b.3))
    });
    scored.truncate(SEARCH_LIMIT);

    scored
        .into_iter()
        .map(|(_, _, _, id)| {
            let node = load_node(&conn, path, id)?;
            Ok(SearchHit {
                id: node.id,
                title: node.title,
                hook: node.hook,
                labels: node.labels,
            })
        })
        .collect()
}

fn normalize_query(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// How well a title matches the (normalized, lowercase) query, or None for no match.
fn score_title(query: &str, title: &str) -> Option<u32> {
    let title = title.to_lowercase();
    let words: Vec<&str> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();

    if title == query {
        return Some(100);
    }
    if title.starts_with(query) {
        return Some(90);
    }
    if words.iter().any(|w| w.starts_with(query)) {
        return Some(80);
    }
    if title.contains(query) {
        return Some(70);
    }
    let tokens: Vec<&str> = query.split(' ').collect();
    if tokens
        .iter()
        .all(|t| words.iter().any(|w| w.starts_with(t)))
    {
        return Some(60);
    }
    // Typo allowance: each word, and its prefix of the query's length, may differ by a few edits.
    let allowed = match query.chars().count() {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    };
    if allowed > 0 {
        let query_len = query.chars().count();
        let best = words
            .iter()
            .flat_map(|w| {
                let prefix: String = w.chars().take(query_len).collect();
                [edit_distance(query, w), edit_distance(query, &prefix)]
            })
            .min();
        if let Some(distance) = best.filter(|d| *d <= allowed) {
            return Some(50 - 10 * distance as u32);
        }
    }
    None
}

/// Levenshtein distance over characters.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut row = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            let substitution = prev[j] + usize::from(ca != cb);
            row[j + 1] = substitution.min(prev[j + 1] + 1).min(row[j] + 1);
        }
        prev = row;
    }
    prev[b.len()]
}
