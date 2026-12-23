//! The lore entries of a prompt: the Lore Assistant's context format with in-world dates and Audiences added
//! (ADR 0033). The Lore Assistant itself does not show them.

use std::path::Path;

use world_engine::EngineError;

/// The lore entries of a prompt.
pub(crate) struct LoreEntries {
    pub text: String,
    /// The ids the text names: the entries, the other ends of their Edges, and the Audiences of those Edges.
    pub citable: Vec<i64>,
}

/// The entries for these Nodes, in the order given, with DM Secrets only when `include_secrets`.
///
/// The content and layout are those of `embeddings::lore_context` and its `to_text`: with no date and no Audience
/// the text is identical, the limit of CONTEXT_EDGES_PER_NODE included. Two things are added, both as the engine
/// displays them (`DatedView::display`):
///
/// - Under a dated Node's first line: `Date: <start>` for an Event; `Dates: from <start> to <end>` for a Period, or
///   `Dates: from <start>, ongoing` without an end.
/// - At the end of an Edge line, the notes in this order, each only when it applies:
///   `(past, rumor, since <date>, until <date>)`, then in brackets of its own
///   `(known only to <title> [<id>], <title> [<id>])`, lowest id first. Audiences show whatever `include_secrets`
///   is: the DM always sees everything (ADR 0028).
pub(crate) fn lore_entries(
    world_file: &Path,
    ids: &[i64],
    include_secrets: bool,
) -> Result<LoreEntries, EngineError> {
    let _ = (world_file, ids, include_secrets);
    todo!("ticket 03")
}
