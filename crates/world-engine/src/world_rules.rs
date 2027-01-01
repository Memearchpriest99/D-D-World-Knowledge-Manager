//! World Rules as pinned context (ADR 0027). A World Rules Node is a short statement of how the setting works
//! ("there is no spellcasting"). Its public hook and traits are sent to the model on every AI turn that uses
//! pinned context, at the start of the prompt, so retrieval cannot miss them. This module builds that text
//! once, for every caller: the lore assistant and session proposals (ADR 0009, 0014). The budget is in
//! tokens, estimated (ADR 0027 leaves the tokenizer to implementation; see `estimate_tokens`).
//! Reads only; nothing here writes the World.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::known_by::{KnownBy, KnownByLevel};
use crate::mentions::visible_text;
use crate::secrets::{AudienceNode, Secret};
use crate::{connect, load_node, EngineError, Label, Node, NEEDS_DETAIL_LABEL};

/// The built-in Label of the World Rules Nodes. Recognised by name, cannot be renamed or deleted (ADR 0027).
pub const WORLD_RULES_LABEL: &str = "World Rules";

/// The first line of the pinned text. Constant, so the text is identical on every turn.
const PINNED_HEADER: &str =
    "World Rules. These hold in this World: follow them and do not contradict them.";

/// The estimate of ASCII characters per token. Three is conservative for English prose (about four is typical), so
/// the estimate runs high and the budget holds with a real tokenizer too.
const ASCII_CHARS_PER_TOKEN: usize = 3;
/// The estimated tokens of one non-ASCII character. CJK and other non-English text takes about one token per
/// character, so a third of a token would undercount it badly (ticket 34). Two keeps a margin for accented Latin
/// and mixed scripts.
const NON_ASCII_TOKENS: usize = 2;

/// The most knowers named for one fact, so that a fact many know does not fill a small prompt.
const KNOWERS_NAMED: usize = 10;

/// The words for a fact that nobody knows, with their leading space. An Era's secret carries them too: it has no Known by,
/// and nobody in the World is taken to know it.
pub(crate) const KNOWN_TO_NOBODY: &str = " (known to nobody in the World)";

/// One rule, by id and title: what the pinned text names, and what a warning names when it is left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedRule {
    pub id: i64,
    pub title: String,
}

/// The pinned text for one prompt, and which rules it holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedContext {
    /// The text to put at the start of the prompt; empty when no rule fits or there are none.
    pub text: String,
    /// The rules in `text`, in order.
    pub included: Vec<PinnedRule>,
    /// The rules that did not fit the budget, in order. Every one is named in the DM's warning.
    pub left_out: Vec<PinnedRule>,
    /// The estimated tokens of `text`.
    pub tokens: usize,
    /// The budget the text was built to.
    pub budget_tokens: usize,
    /// The Nodes `text` names as knowing a rule or its secret, lowest id first, each once. An answer may cite them. Not sent to the UI.
    #[serde(skip)]
    pub knowers: Vec<AudienceNode>,
}

impl PinnedContext {
    /// The ids of the rules in the text. A retrieved Node with one of these ids is not sent a second time.
    pub fn ids(&self) -> Vec<i64> {
        self.included.iter().map(|r| r.id).collect()
    }

    /// How many rules the text holds.
    pub fn rules_included(&self) -> usize {
        self.included.len()
    }
}

/// The knowers that `known_by_words` names: the first KNOWERS_NAMED, none for a Public or Unknown fact.
pub fn knowers_named(known_by: &KnownBy) -> &[AudienceNode] {
    match known_by.level {
        KnownByLevel::LittleKnown | KnownByLevel::Secret => {
            &known_by.knowers[..known_by.knowers.len().min(KNOWERS_NAMED)]
        }
        KnownByLevel::Public | KnownByLevel::Unknown => &[],
    }
}

/// Who knows a fact, in the words a prompt gives it: ` (known only to A [1], B [2])`, ` (secret, hidden by A [1])` or
/// ` (known to nobody in the World)`, each with its leading space. Empty for a Public fact. Past KNOWERS_NAMED
/// knowers, the rest are counted: ` and 3 more)`. The one place that writes these words.
pub fn known_by_words(known_by: &KnownBy) -> String {
    let named = knowers_named(known_by);
    if named.is_empty() {
        return match known_by.level {
            KnownByLevel::Public => String::new(),
            _ => KNOWN_TO_NOBODY.to_string(),
        };
    }
    let listed: Vec<String> = named
        .iter()
        .map(|k| format!("{} [{}]", k.title, k.id))
        .collect();
    let more = known_by.knowers.len() - named.len();
    let mut names = listed.join(", ");
    if more > 0 {
        names.push_str(&format!(" and {more} more"));
    }
    match known_by.level {
        KnownByLevel::Secret => format!(" (secret, hidden by {names})"),
        _ => format!(" (known only to {names})"),
    }
}

/// The estimated token count of `text`: one token per `ASCII_CHARS_PER_TOKEN` ASCII characters, rounded up, and
/// `NON_ASCII_TOKENS` for each other character.
pub fn estimate_tokens(text: &str) -> usize {
    let ascii = text.chars().filter(char::is_ascii).count();
    let other = text.chars().count() - ascii;
    ascii.div_ceil(ASCII_CHARS_PER_TOKEN) + other * NON_ASCII_TOKENS
}

/// The pinned text for the World's World Rules Nodes, within `budget_tokens`, with each rule's secrets (ADR 0034).
///
/// Rules are taken in a stable order: the order the DM created them (Node id; the World has no other
/// ordering for Nodes). Each rule is one line of its public hook and traits, and its secrets, each with who knows it
/// in words (`known_by_words`). Once a rule's
/// line would go over the budget, it and every later rule are left out and named in `left_out`. A rule is pinned like
/// any other whoever knows it, and is named in `left_out` when it does not fit.
pub fn pinned_context(path: &Path, budget_tokens: usize) -> Result<PinnedContext, EngineError> {
    pinned_context_on(path, budget_tokens, true)
}

/// `pinned_context` without the text of any secret, for a prompt with little space or one that must not carry
/// secret text (ADR 0034, the Session Log). It hides nothing: a rule's title, hook and traits are all in it, and a
/// rule is pinned like any other. The same rules, order and budget as `pinned_context`, but with no words of who
/// knows a rule or a secret, and `knowers` is empty.
pub fn pinned_context_without_secret_texts(
    path: &Path,
    budget_tokens: usize,
) -> Result<PinnedContext, EngineError> {
    pinned_context_on(path, budget_tokens, false)
}

fn pinned_context_on(
    path: &Path,
    budget_tokens: usize,
    with_secret_texts: bool,
) -> Result<PinnedContext, EngineError> {
    let conn = connect(path)?;
    let ids: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT n.id FROM nodes n
                 JOIN node_labels nl ON nl.node_id = n.id
                 JOIN labels l ON l.id = nl.label_id
                 WHERE l.name = ?1 COLLATE NOCASE
                 ORDER BY n.id",
            )
            .map_err(|e| crate::classify(path, e))?;
        let rows = stmt
            .query_map([WORLD_RULES_LABEL], |row| row.get(0))
            .map_err(|e| crate::classify(path, e))?;
        rows.collect::<rusqlite::Result<Vec<i64>>>()
            .map_err(|e| crate::classify(path, e))?
    };

    let mut text = String::new();
    let mut included = Vec::new();
    let mut left_out = Vec::new();
    let mut knowers: BTreeMap<i64, AudienceNode> = BTreeMap::new();
    let mut cut = false;
    for id in ids {
        let node = load_node(&conn, path, id)?;
        let rule = PinnedRule {
            id: node.id,
            title: node.title.clone(),
        };
        if cut {
            left_out.push(rule);
            continue;
        }
        let (known_by, secrets): (Option<&KnownBy>, &[Secret]) = if with_secret_texts {
            (node.known_by.as_ref(), &node.secrets)
        } else {
            (None, &[])
        };
        let (line, named) = rule_line(&node, known_by, secrets);
        let candidate = if text.is_empty() {
            format!("{PINNED_HEADER}\n{line}")
        } else {
            format!("{text}\n{line}")
        };
        if estimate_tokens(&candidate) <= budget_tokens {
            text = candidate;
            included.push(rule);
            for knower in named {
                knowers.entry(knower.id).or_insert(knower);
            }
        } else {
            cut = true;
            left_out.push(rule);
        }
    }
    Ok(PinnedContext {
        tokens: estimate_tokens(&text),
        text,
        included,
        left_out,
        budget_tokens,
        knowers: knowers.into_values().collect(),
    })
}

/// One rule as a line: `- [id] Title (provisional) (secret, hidden by A [3]): hook Traits: a; b. DM Secrets (known only
/// to B [4]): s. DM Secrets: t`, one per secret in the DM's order. The hook and traits are the public text, with mentions
/// shown as their titles. `known_by` and `secrets` are `None` and empty when the prompt carries no secret text, so the
/// line has no words of who knows it. Also returns the knowers the line names (`knowers_named`), for the rule and each
/// secret it prints.
fn rule_line(
    node: &Node,
    known_by: Option<&KnownBy>,
    secrets: &[Secret],
) -> (String, Vec<AudienceNode>) {
    let mut named: Vec<AudienceNode> = known_by
        .map(|k| knowers_named(k).to_vec())
        .unwrap_or_default();
    let mut body = Vec::new();
    let hook = visible_text(&node.hook);
    if !hook.trim().is_empty() {
        body.push(hook.trim().to_string());
    }
    let traits: Vec<String> = node
        .traits
        .iter()
        .map(|t| visible_text(t).trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    if !traits.is_empty() {
        body.push(format!("Traits: {}.", traits.join("; ")));
    }
    for secret in secrets {
        let text = visible_text(&secret.text);
        if text.trim().is_empty() {
            continue;
        }
        let words = secret
            .known_by
            .as_ref()
            .map(known_by_words)
            .unwrap_or_default();
        if let Some(k) = &secret.known_by {
            named.extend(knowers_named(k).iter().cloned());
        }
        body.push(format!("DM Secrets{words}: {}", text.trim()));
    }
    let marker = if is_provisional(&node.labels) {
        " (provisional)"
    } else {
        ""
    };
    let words = known_by.map(known_by_words).unwrap_or_default();
    let mut line = format!("- [{}] {}{marker}{words}", node.id, node.title);
    if !body.is_empty() {
        line.push_str(": ");
        line.push_str(&body.join(" "));
    }
    (line, named)
}

/// Whether the rule is marked provisional in the pinned text: it carries the `Needs detail` Label (ADR 0030, ADR
/// 0027). The match ignores case, as the write path does.
fn is_provisional(labels: &[Label]) -> bool {
    labels
        .iter()
        .any(|l| l.name.eq_ignore_ascii_case(NEEDS_DETAIL_LABEL))
}
