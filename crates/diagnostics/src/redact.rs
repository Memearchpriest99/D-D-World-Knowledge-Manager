//! The default content rule: free text is logged as its length and a hash, never as text.

use serde_json::{json, Value};

/// FNV-1a, 64 bits, as 16 hex digits. Stable across builds and platforms, so the same text gives the same
/// hash in every log. It is not secret: it shows that two lines carry the same text, and a guessed text can
/// be checked against it (ADR 0021).
pub fn hash_text(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// What the log keeps of a piece of free text: its length in characters and its hash.
pub fn text_summary(text: &str) -> Value {
    json!({ "len": text.chars().count(), "hash": hash_text(text) })
}

/// AI text (a prompt, a reply, retrieved Node text): whole only when verbose AI logging is on, otherwise
/// summarised like any other free text.
pub fn ai_text(verbose_ai: bool, text: &str) -> Value {
    if verbose_ai {
        Value::String(text.to_string())
    } else {
        text_summary(text)
    }
}

/// An identifier the code wrote (an event name, a field key, an error kind): ASCII letters, digits and
/// `_ . : -`, starting with a letter, at most 64 characters. Anything else may be user text.
pub(crate) fn is_code_identifier(text: &str) -> bool {
    text.len() <= 64
        && text.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
}

/// A UI field value made safe: numbers, booleans and null stay; strings become a summary; arrays and objects
/// are cleaned the same way, a few levels deep and a few items wide.
pub(crate) fn sanitize_value(value: &Value, depth: usize) -> Value {
    const MAX_ITEMS: usize = 50;
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(s) => text_summary(s),
        Value::Array(items) if depth < 3 => Value::Array(
            items
                .iter()
                .take(MAX_ITEMS)
                .map(|v| sanitize_value(v, depth + 1))
                .collect(),
        ),
        Value::Object(map) if depth < 3 => Value::Object(
            map.iter()
                .filter(|(k, _)| is_code_identifier(k))
                .take(MAX_ITEMS)
                .map(|(k, v)| (k.clone(), sanitize_value(v, depth + 1)))
                .collect(),
        ),
        Value::Array(items) => json!({ "items": items.len() }),
        Value::Object(map) => json!({ "keys": map.len() }),
    }
}

/// At most `max` characters of a code-written text (an error message or stack), marked when cut.
pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(max).collect();
        cut.push_str("…[cut]");
        cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_fnv1a_64() {
        assert_eq!(hash_text(""), "cbf29ce484222325");
        assert_eq!(hash_text("a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn identifiers_are_code_words_only() {
        assert!(is_code_identifier("node.select"));
        assert!(is_code_identifier("ContainmentLoop"));
        assert!(!is_code_identifier("King Aldric"));
        assert!(!is_code_identifier("1abc"));
        assert!(!is_code_identifier(""));
    }

    #[test]
    fn strings_inside_fields_are_summarised_at_every_depth() {
        let cleaned = sanitize_value(&json!({ "a": ["x", { "b": "y" }], "Bad key": 1 }), 0);
        assert_eq!(cleaned["a"][0]["len"], 1);
        assert_eq!(cleaned["a"][1]["b"]["len"], 1);
        assert!(cleaned.get("Bad key").is_none());
    }
}
