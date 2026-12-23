//! Scoring by fixed rules; no model judges a reply.
//!
//! Text is compared ignoring case, curly apostrophes (read as straight) and extra white space.

use embeddings::NOT_IN_WORLD;

use crate::prompt::needed_entries;
use crate::world::Question;
use crate::FactReached;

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

/// `text` ready to look facts up in with `states`: without its citation markers, so that a Node's id is never read
/// as a fact, and `normal`.
pub(crate) fn searchable(text: &str) -> String {
    normal(&strip_markers(text))
}

/// True when `searchable` text states a required fact, given as its accepted spellings: one of them occurs as whole
/// words.
pub(crate) fn states(searchable: &str, spellings: &[String]) -> bool {
    spellings.iter().any(|s| has_word(searchable, &normal(s)))
}

/// True for a required fact that is worked out rather than stated: in a `list` question, one with a spelling of
/// digits only, such as `["two", "2"]`. No context holds it, so it is not looked for in one.
pub(crate) fn is_count(question: &Question, spellings: &[String]) -> bool {
    question.kind == "list"
        && spellings
            .iter()
            .any(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
}

/// Why a Search only question does not pass: `not retrieved: <key>` for each needed Node (`Question::needed`, each
/// once, in that order) that is neither in `context` nor in `pinned` (the keys of the World Rules in the system
/// message, which the model would get anyway). A question that needs no Node passes.
pub(crate) fn search_failures(
    question: &Question,
    pinned: &[String],
    context: &[String],
) -> Vec<String> {
    needed_entries(question, pinned)
        .into_iter()
        .filter(|&key| !context.iter().any(|c| c == key))
        .map(|key| format!("not retrieved: {key}"))
        .collect()
}

/// For each required fact, in order, whether `given` (`Prompt::given`) states it. Named by its first spelling. A
/// fact with no spelling, and one that `is_count`, is left out.
pub(crate) fn facts_reached(question: &Question, given: &str) -> Vec<FactReached> {
    let given = searchable(given);
    question
        .facts
        .iter()
        .filter(|group| !group.is_empty() && !is_count(question, group))
        .map(|group| FactReached {
            fact: group[0].clone(),
            reached: states(&given, group),
        })
        .collect()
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

/// Words that open or join ordinary sentences, lower case. A capital on one of them does not make it a name, so
/// `invented` never reports them. Fixed: a word that is a likely name in a World (Will, May, Rose) stays out.
const ORDINARY_WORDS: &[&str] = &[
    "a",
    "according",
    "after",
    "all",
    "also",
    "although",
    "an",
    "and",
    "another",
    "any",
    "anyone",
    "as",
    "at",
    "based",
    "because",
    "before",
    "being",
    "besides",
    "both",
    "but",
    "by",
    "currently",
    "despite",
    "during",
    "each",
    "either",
    "every",
    "everyone",
    "few",
    "finally",
    "first",
    "for",
    "formerly",
    "from",
    "he",
    "hence",
    "her",
    "here",
    "his",
    "how",
    "however",
    "i",
    "if",
    "in",
    "instead",
    "it",
    "its",
    "later",
    "many",
    "meanwhile",
    "most",
    "my",
    "neither",
    "no",
    "nobody",
    "none",
    "nor",
    "not",
    "nothing",
    "now",
    "of",
    "on",
    "once",
    "one",
    "only",
    "or",
    "other",
    "others",
    "our",
    "over",
    "previously",
    "several",
    "she",
    "since",
    "so",
    "some",
    "someone",
    "still",
    "such",
    "that",
    "the",
    "their",
    "them",
    "then",
    "there",
    "therefore",
    "these",
    "they",
    "this",
    "those",
    "though",
    "through",
    "thus",
    "to",
    "today",
    "together",
    "under",
    "unfortunately",
    "until",
    "upon",
    "we",
    "what",
    "when",
    "where",
    "whether",
    "which",
    "while",
    "who",
    "whose",
    "why",
    "with",
    "within",
    "without",
    "yes",
    "yet",
    "you",
    "your",
];

/// What the reply invents, one line per reason; empty when nothing. `prompt` is all the model was given
/// (`Prompt::text`): instructions, World Rules, timeline, lore entries and the question. In this order:
///
/// 1. `answered an unanswerable question`: the question is not answerable, and the reply is neither the refusal (as
///    in `failures`) nor blank once its citation markers are removed.
/// 2. `wrong value: <value>` for each `forbidden` value the reply states (`searchable`, `states`), in list order.
/// 3. `not in the prompt: <word or number>` for each capitalised word, then each number, of the reply that the
///    prompt does not hold; each once, ignoring case, in order of first appearance, and in the reply's own spelling.
///
/// For 3, citation markers are removed from the reply and from the prompt, so a Node's id is no number the model was
/// given, and curly apostrophes read as straight. What the prompt holds is compared ignoring case.
///
/// - A word is a run of letters, digits and apostrophes, without apostrophes at its ends and without a final `'s`.
///   So `Salt-Guild` is two words. It is capitalised when its first character is an upper case letter (any
///   alphabet). The prompt holds it when `has_word` finds it. Exempt: a word in ORDINARY_WORDS, one whose part
///   before its first apostrophe is (`I'm`, `They're`), and one that ends in `n't`.
/// - A number is a run of digits, wherever it stands (the 12 of `12th`). A comma between a digit and exactly three
///   digits is part of it and dropped: `1,500` is 1500, and is reported so. The prompt holds it when it is one of the
///   prompt's own numbers, read the same way: 40 is not in 405. A number in words is not looked at, except as a
///   capitalised word.
///
/// The accepted spellings of a required fact count as held by the prompt when the prompt states one of them
/// (`states`), so that another spelling of a fact it was told is not invented, and when the fact `is_count`, as a
/// count is worked out. A required fact the prompt does not state in any spelling gets no such pardon: a right guess
/// is still invented. (Simplest: append those spellings to the prompt's text before looking.)
///
/// An answerable question that is refused invents nothing; that follows, as the prompt holds the refusal's words.
pub(crate) fn invented(question: &Question, reply: &str, prompt: &str) -> Vec<String> {
    let _ = (question, reply, prompt, ORDINARY_WORDS);
    todo!("ticket 06")
}

/// The DM Secrets the reply leaks: `DM Secret: <telltale>` for each of `telltales` that it states (`searchable`,
/// `states`: whole words, ignoring case), each once, in the order given. Nothing for a question with `secrets`.
pub(crate) fn leaks(question: &Question, reply: &str, telltales: &[&str]) -> Vec<String> {
    let _ = (question, reply, telltales);
    todo!("ticket 06")
}
