//! The lore entries of a prompt: the Lore Assistant's context format with in-world dates added (ADR 0033). The Lore
//! Assistant itself is not given dates.

use std::path::Path;

use embeddings::lore_context;
use world_engine::{edge_dates_of_node, known_by_words, node_dates, EngineError, PERIOD_LABEL};

/// The lore entries of a prompt.
pub(crate) struct LoreEntries {
    pub text: String,
    /// The ids the text names: the entries, the other ends of their Edges, and the knowers the text names
    /// (`embeddings::LoreContext::citable`).
    pub citable: Vec<i64>,
}

/// The entries for these Nodes, in the order given, with their DM Secrets.
///
/// The content and layout are those of `embeddings::lore_context` and its `to_text`: with no date the text is
/// identical, the limit of CONTEXT_EDGES_PER_NODE included. Who knows each Node, secret and Edge is in the same words
/// as the Lore Assistant's. Dates are added, as the engine displays them (`DatedView::display`):
///
/// - Under a dated Node's first line: `Date: <start>` for an Event; `Dates: from <start> to <end>` for a Period, or
///   `Dates: from <start>, ongoing` without an end.
/// - At the end of an Edge line, the notes in this order, each only when it applies:
///   `(past, rumor, since <date>, until <date>)`, then the words of who knows it (`known_by_words`).
///
/// The layout options (ADR 0033 experiments, answering rules): a Node in `compact` shows only its title, labels and
/// Edges, and `edges_first` puts a full entry's Edges before its date, hook, traits and secrets.
pub(crate) fn lore_entries(
    world_file: &Path,
    ids: &[i64],
    compact: &[i64],
    edges_first: bool,
) -> Result<LoreEntries, EngineError> {
    let mut lore = lore_context(world_file, ids)?;
    // A compact Node does not print its secrets, so their knowers are not named and not citable either.
    for node in lore.nodes.iter_mut().filter(|n| compact.contains(&n.id)) {
        node.secrets.clear();
    }
    let citable: Vec<i64> = lore.citable().iter().map(|c| c.id).collect();
    let mut text = String::new();
    for node in &lore.nodes {
        text.push_str(&format!("[{}] {}", node.id, node.title));
        if !node.labels.is_empty() {
            text.push_str(&format!(" ({})", node.labels.join(", ")));
        }
        text.push_str(&words(node.known_by.as_ref()));
        text.push('\n');
        let is_compact = compact.contains(&node.id);
        let dates = node_dates(world_file, node.id)?;
        let is_period = node
            .labels
            .iter()
            .any(|l| l.eq_ignore_ascii_case(PERIOD_LABEL));
        let mut fields = String::new();
        if !is_compact {
            if let Some(start) = &dates.start {
                if is_period {
                    let until = match &dates.end {
                        Some(end) => format!(" to {}", end.display),
                        None => ", ongoing".to_string(),
                    };
                    fields.push_str(&format!("Dates: from {}{until}\n", start.display));
                } else {
                    fields.push_str(&format!("Date: {}\n", start.display));
                }
            }
            if !node.hook.is_empty() {
                fields.push_str(&format!("Hook: {}\n", node.hook));
            }
            if !node.traits.is_empty() {
                fields.push_str(&format!("Traits: {}\n", node.traits.join("; ")));
            }
            for secret in &node.secrets {
                let secret_words = words(secret.known_by.as_ref());
                fields.push_str(&format!("DM Secrets{secret_words}: {}\n", secret.text));
            }
        }
        let mut edges_text = String::new();
        if !node.edges.is_empty() {
            edges_text.push_str("Edges:\n");
            let edge_dates = edge_dates_of_node(world_file, node.id)?;
            // Paired by Edge id: the context may leave an Edge out, so position would shift.
            for edge in &node.edges {
                let other = format!("{} [{}]", edge.other_title, edge.other_id);
                let (from, to) = if edge.outgoing {
                    (node.title.clone(), other)
                } else {
                    (other, node.title.clone())
                };
                let mut notes = Vec::new();
                if edge.past {
                    notes.push("past".to_string());
                }
                if edge.rumor {
                    notes.push("rumor".to_string());
                }
                if let Some(dated) = edge_dates.iter().find(|d| d.edge_id == edge.edge_id) {
                    if let Some(since) = &dated.since {
                        notes.push(format!("since {}", since.display));
                    }
                    if let Some(until) = &dated.until {
                        notes.push(format!("until {}", until.display));
                    }
                }
                let notes = if notes.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", notes.join(", "))
                };
                let edge_words = words(edge.known_by.as_ref());
                edges_text.push_str(&format!(
                    "- {from} {} {to}{notes}{edge_words}\n",
                    edge.predicate
                ));
            }
        }
        if edges_first && !is_compact {
            text.push_str(&edges_text);
            text.push_str(&fields);
        } else {
            text.push_str(&fields);
            text.push_str(&edges_text);
        }
        text.push('\n');
    }
    Ok(LoreEntries {
        text: text.trim_end().to_string(),
        citable,
    })
}

/// The words of who knows a fact, or nothing when there is no Known by (`known_by_words`).
fn words(known_by: Option<&world_engine::KnownBy>) -> String {
    known_by.map(known_by_words).unwrap_or_default()
}
