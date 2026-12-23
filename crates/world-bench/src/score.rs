//! Scoring by fixed rules; no model judges a reply.
//!
//! Text is compared ignoring case, curly apostrophes (read as straight) and extra white space.

use embeddings::NOT_IN_WORLD;

use crate::world::Question;

/// The ids the reply cites, as `[12]`, `[#12]` or `[12, 14]`, in order of first citation, each once. Ids not in
/// `citable` are left out.
pub(crate) fn cited(reply: &str, citable: &[i64]) -> Vec<i64> {
    let mut cited = Vec::new();
    let mut rest = reply;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else {
            break;
        };
        for part in after[..close].split(',') {
            if let Ok(id) = part.trim().trim_start_matches('#').parse::<i64>() {
                if citable.contains(&id) && !cited.contains(&id) {
                    cited.push(id);
                }
            }
        }
        rest = &after[close + 1..];
    }
    cited
}

/// True for the inside of a citation marker: digits, commas, `#` and spaces, with at least one digit.
fn is_marker(inner: &str) -> bool {
    let inner = inner.trim();
    inner.chars().any(|c| c.is_ascii_digit())
        && inner
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ',' | '#' | ' '))
}

/// The reply with each citation marker replaced by a space. Brackets are ASCII, so the byte cuts are safe.
pub(crate) fn strip_markers(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find(']') {
            Some(close) if is_marker(&after[..close]) => {
                out.push(' ');
                rest = &after[close + 1..];
            }
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Lower case, curly apostrophes read as straight, white space collapsed and trimmed.
pub(crate) fn normal(text: &str) -> String {
    text.replace('\u{2019}', "'")
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// True when `needle` occurs in `haystack` as whole words: no letter or digit next to it. Every position is
/// tried, so an occurrence that overlaps another is not missed.
pub(crate) fn has_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(pos) = haystack[from..].find(needle) {
        let at = from + pos;
        let before = haystack[..at].chars().next_back();
        let after = haystack[at + needle.len()..].chars().next();
        if !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric) {
            return true;
        }
        let step = haystack[at..].chars().next().map_or(1, char::len_utf8);
        from = at + step;
    }
    false
}

/// Why the reply is not correct, one line per reason; empty when it is.
///
/// Citation markers are removed first, so their digits are never read as text. An answerable question needs
/// every required fact, in one of its accepted spellings as whole words, and every `cite` key in `cited`; each
/// one missing is a reason that names it (the fact by its first spelling, the Node by its key). An unanswerable
/// question needs the reply to be the refusal (`embeddings::NOT_IN_WORLD`, full stop optional) and nothing more.
pub(crate) fn failures(question: &Question, reply: &str, cited: &[String]) -> Vec<String> {
    let text = normal(&strip_markers(reply));
    if !question.answerable {
        let refusal = normal(NOT_IN_WORLD);
        let refusal = refusal.trim_end_matches('.');
        let said = text.strip_suffix('.').unwrap_or(&text).trim_end();
        return if said == refusal {
            Vec::new()
        } else {
            vec![format!("expected the refusal \"{NOT_IN_WORLD}\"")]
        };
    }
    let mut failures = Vec::new();
    for group in question.facts.iter().filter(|g| !g.is_empty()) {
        if !group
            .iter()
            .any(|spelling| has_word(&text, &normal(spelling)))
        {
            failures.push(format!("missing fact: {}", group[0]));
        }
    }
    for key in &question.cite {
        if !cited.contains(key) {
            failures.push(format!("missing citation: {key}"));
        }
    }
    failures
}
