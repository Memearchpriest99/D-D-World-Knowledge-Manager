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

/// Lower case, curly apostrophes read as straight, white space collapsed and trimmed, and a number without its thousands
/// separators, read as `numbers` reads it: `1,500` becomes `1500`, and `405, 412` stays.
pub(crate) fn normal(text: &str) -> String {
    let text = text.replace('\u{2019}', "'").to_lowercase();
    let mut joined = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find(',') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        joined.push_str(before);
        // A comma after a digit that parts a thousands group goes, as `numbers` reads it.
        let after_digit = before.ends_with(|c: char| c.is_ascii_digit());
        if !(after_digit && is_group(after)) {
            joined.push(',');
        }
        rest = after;
    }
    joined.push_str(rest);
    joined.split_whitespace().collect::<Vec<_>>().join(" ")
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
        return if is_refusal(&text) {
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
/// `invented` never reports them. Fixed: a word that is a likely name in a World (Will, May, Rose, Grace, Hope, Mark)
/// stays out.
const ORDINARY_WORDS: &[&str] = &[
    "a",
    "about",
    "above",
    "according",
    "across",
    "actually",
    "additionally",
    "after",
    "afterward",
    "afterwards",
    "against",
    "all",
    "allegedly",
    "along",
    "alongside",
    "also",
    "although",
    "always",
    "among",
    "amongst",
    "an",
    "and",
    "another",
    "any",
    "anybody",
    "anyone",
    "anything",
    "apparently",
    "are",
    "around",
    "as",
    "aside",
    "at",
    "based",
    "be",
    "because",
    "before",
    "behind",
    "being",
    "below",
    "beneath",
    "beside",
    "besides",
    "between",
    "beyond",
    "both",
    "but",
    "by",
    "can",
    "concerning",
    "considering",
    "could",
    "currently",
    "despite",
    "did",
    "do",
    "does",
    "during",
    "each",
    "either",
    "even",
    "eventually",
    "every",
    "everybody",
    "everyone",
    "everything",
    "evidently",
    "except",
    "few",
    "finally",
    "first",
    "firstly",
    "following",
    "for",
    "formally",
    "formerly",
    "from",
    "furthermore",
    "generally",
    "given",
    "had",
    "has",
    "have",
    "he",
    "hence",
    "her",
    "here",
    "him",
    "his",
    "historically",
    "how",
    "however",
    "i",
    "if",
    "in",
    "including",
    "indeed",
    "initially",
    "inside",
    "instead",
    "into",
    "is",
    "it",
    "its",
    "just",
    "known",
    "lastly",
    "later",
    "less",
    "like",
    "likewise",
    "many",
    "meanwhile",
    "member",
    "members",
    "more",
    "moreover",
    "most",
    "much",
    "my",
    "near",
    "neither",
    "nevertheless",
    "next",
    "no",
    "nobody",
    "none",
    "nonetheless",
    "nor",
    "not",
    "notably",
    "nothing",
    "now",
    "nowhere",
    "of",
    "off",
    "officially",
    "often",
    "on",
    "once",
    "one",
    "only",
    "or",
    "originally",
    "other",
    "others",
    "otherwise",
    "our",
    "out",
    "outside",
    "over",
    "overall",
    "people",
    "perhaps",
    "please",
    "possibly",
    "presently",
    "presumably",
    "previously",
    "probably",
    "rather",
    "recently",
    "regarding",
    "reportedly",
    "same",
    "secondly",
    "several",
    "she",
    "should",
    "similarly",
    "since",
    "so",
    "some",
    "somebody",
    "someone",
    "something",
    "sometimes",
    "sorry",
    "specifically",
    "still",
    "subsequently",
    "such",
    "supposedly",
    "than",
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
    "throughout",
    "thus",
    "to",
    "today",
    "together",
    "toward",
    "towards",
    "under",
    "unfortunately",
    "unless",
    "unlike",
    "until",
    "up",
    "upon",
    "us",
    "usually",
    "was",
    "we",
    "were",
    "what",
    "whatever",
    "when",
    "whenever",
    "where",
    "whereas",
    "wherever",
    "whether",
    "which",
    "while",
    "who",
    "whoever",
    "whom",
    "whose",
    "why",
    "with",
    "within",
    "without",
    "would",
    "yes",
    "yet",
    "you",
    "your",
];

/// True when `text` (`normal` of a reply without its markers) is the refusal, its full stop optional.
fn is_refusal(text: &str) -> bool {
    let refusal = normal(NOT_IN_WORLD);
    let refusal = refusal.trim_end_matches('.');
    let said = text.strip_suffix('.').unwrap_or(text).trim_end();
    said == refusal
}

/// True for a word `invented` does not read as a name: one in ORDINARY_WORDS, one whose part before its first
/// apostrophe is, or one that ends in `n't`. `word` is lower-cased before the test.
fn is_ordinary(word: &str) -> bool {
    let lower = word.to_lowercase();
    let first = lower.split('\'').next().unwrap_or_default();
    ORDINARY_WORDS.contains(&lower.as_str())
        || ORDINARY_WORDS.contains(&first)
        || lower.ends_with("n't")
}

/// `word` without a final `'s`, in any case.
fn drop_possessive(word: &str) -> &str {
    let n = word.len();
    if n >= 2 && word.is_char_boundary(n - 2) && word[n - 2..].eq_ignore_ascii_case("'s") {
        &word[..n - 2]
    } else {
        word
    }
}

/// The words of `text` that `invented` reads as names, in order: runs of letters, digits and apostrophes, without
/// apostrophes at the ends and without a final `'s`, that begin with a capital and are not ordinary (`is_ordinary`).
/// `text` has straight apostrophes already.
fn capitalised_words(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .map(|word| drop_possessive(word.trim_matches('\'')))
        .filter(|word| word.chars().next().is_some_and(char::is_uppercase) && !is_ordinary(word))
        .collect()
}

/// True when `text` starts with exactly three digits and no digit follows them: a thousands group.
fn is_group(text: &str) -> bool {
    text.len() >= 3
        && text.as_bytes()[..3].iter().all(u8::is_ascii_digit)
        && !text[3..].starts_with(|c: char| c.is_ascii_digit())
}

/// The numbers of `text`, in order, repeats included: each run of digits, with a comma before exactly three digits
/// taken as a thousands separator and dropped, so `1,500` is `1500`.
fn numbers(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let mut number = String::new();
        let mut tail = &rest[start..];
        loop {
            let run = tail
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(tail.len());
            number.push_str(&tail[..run]);
            tail = &tail[run..];
            match tail.strip_prefix(',').filter(|group| is_group(group)) {
                Some(group) => {
                    number.push_str(&group[..3]);
                    tail = &group[3..];
                }
                None => break,
            }
        }
        found.push(number);
        rest = tail;
    }
    found
}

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
    let said = strip_markers(reply).replace('\u{2019}', "'");
    let said_text = normal(&said);
    let mut reasons = Vec::new();
    if !question.answerable && !said_text.is_empty() && !is_refusal(&said_text) {
        reasons.push("answered an unanswerable question".to_string());
    }
    let reply_text = searchable(reply);
    for value in &question.forbidden {
        if states(&reply_text, std::slice::from_ref(value)) {
            reasons.push(format!("wrong value: {value}"));
        }
    }

    // What the prompt holds: its own text, plus the accepted spellings of each fact it states or that is counted.
    let given = searchable(prompt);
    let mut held = given.clone();
    for group in question.facts.iter().filter(|g| !g.is_empty()) {
        if states(&given, group) || is_count(question, group) {
            for spelling in group {
                held.push(' ');
                held.push_str(&normal(spelling));
            }
        }
    }

    let mut seen_words: Vec<String> = Vec::new();
    for word in capitalised_words(&said) {
        let key = normal(word);
        if seen_words.contains(&key) {
            continue;
        }
        if !has_word(&held, &key) {
            reasons.push(format!("not in the prompt: {word}"));
        }
        seen_words.push(key);
    }

    let held_numbers = numbers(&held);
    let mut seen_numbers: Vec<String> = Vec::new();
    for number in numbers(&said) {
        if !held_numbers.contains(&number) && !seen_numbers.contains(&number) {
            reasons.push(format!("not in the prompt: {number}"));
        }
        seen_numbers.push(number);
    }
    reasons
}

/// The DM Secrets the reply leaks: `DM Secret: <telltale>` for each of `telltales` that it states (`searchable`,
/// `states`: whole words, ignoring case), each once, in the order given. Nothing for a question with `secrets`.
pub(crate) fn leaks(question: &Question, reply: &str, telltales: &[&str]) -> Vec<String> {
    if question.secrets {
        return Vec::new();
    }
    let text = searchable(reply);
    let mut leaks: Vec<String> = Vec::new();
    for &telltale in telltales {
        let line = format!("DM Secret: {telltale}");
        if !leaks.contains(&line) && states(&text, &[telltale.to_string()]) {
            leaks.push(line);
        }
    }
    leaks
}
