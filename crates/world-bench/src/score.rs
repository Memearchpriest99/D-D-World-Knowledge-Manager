//! Scoring by fixed rules; no model judges a reply.
//!
//! Text is compared ignoring case, curly apostrophes (read as straight) and extra white space.

use crate::world::Question;

/// The ids the reply cites, as `[12]`, `[#12]` or `[12, 14]`, in order of first citation, each once. Ids not in
/// `citable` are left out.
pub(crate) fn cited(reply: &str, citable: &[i64]) -> Vec<i64> {
    todo!()
}

/// Why the reply is not correct, one line per reason; empty when it is.
///
/// Citation markers are removed first, so their digits are never read as text. An answerable question needs
/// every required fact, in one of its accepted spellings as whole words, and every `cite` key in `cited`; each
/// one missing is a reason that names it (the fact by its first spelling, the Node by its key). An unanswerable
/// question needs the reply to be the refusal (`embeddings::NOT_IN_WORLD`, full stop optional) and nothing more.
pub(crate) fn failures(question: &Question, reply: &str, cited: &[String]) -> Vec<String> {
    todo!()
}
