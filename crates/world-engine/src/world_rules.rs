//! World Rules as pinned context (ADR 0027). A World Rules Node is a short statement of how the setting works
//! ("there is no spellcasting"). Its public hook and traits are sent to the model on every AI turn that uses
//! pinned context, at the start of the prompt, so retrieval cannot miss them. This module builds that text
//! once, for every caller: the lore assistant and session proposals (ADR 0009, 0014). The budget is in
//! tokens, estimated (ADR 0027 leaves the tokenizer to implementation; see `estimate_tokens`).
//! Reads only; nothing here writes the World.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::mentions::visible_text;
use crate::{connect, load_node, secrets, EngineError, Label, Node, NEEDS_DETAIL_LABEL};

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

/// The estimated token count of `text`: one token per `ASCII_CHARS_PER_TOKEN` ASCII characters, rounded up, and
/// `NON_ASCII_TOKENS` for each other character.
pub fn estimate_tokens(text: &str) -> usize {
    let ascii = text.chars().filter(char::is_ascii).count();
    let other = text.chars().count() - ascii;
    ascii.div_ceil(ASCII_CHARS_PER_TOKEN) + other * NON_ASCII_TOKENS
}

/// The pinned text for the World's World Rules Nodes, within `budget_tokens`.
///
/// Rules are taken in a stable order: the order the DM created them (Node id; the World has no other
/// ordering for Nodes). Each rule is one line of its public hook and traits, plus DM Secrets only when
/// `include_secrets` (the Secrets tickbox, ADR 0012). Once a rule's line would go over the budget, it and
/// every later rule are left out and named in `left_out`.
pub fn pinned_context(
    path: &Path,
    include_secrets: bool,
    budget_tokens: usize,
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

    // With secrets off a secret rule is not a rule at all here: it takes no budget and is not named as left out.
    let ids = if include_secrets {
        ids
    } else {
        let secret = secrets::secret_ids_of(&conn, path, &ids)?;
        ids.into_iter().filter(|id| !secret.contains(id)).collect()
    };
    let secret_texts = secrets::texts_of_many(&conn, path, &ids)?;
    let mut text = String::new();
    let mut included = Vec::new();
    let mut left_out = Vec::new();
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
        let line = rule_line(
            &node,
            secret_texts.get(&id).map_or(&[][..], Vec::as_slice),
            include_secrets,
        );
        let candidate = if text.is_empty() {
            format!("{PINNED_HEADER}\n{line}")
        } else {
            format!("{text}\n{line}")
        };
        if estimate_tokens(&candidate) <= budget_tokens {
            text = candidate;
            included.push(rule);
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
    })
}

/// One rule as a line: `- [id] Title (provisional): hook Traits: a; b. DM Secrets: s. DM Secrets: t`, one per secret
/// in the DM's order. The hook and traits are the public text, with mentions shown as their titles.
fn rule_line(node: &Node, secrets: &[String], include_secrets: bool) -> String {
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
    if include_secrets {
        for secret in secrets {
            let secret = visible_text(secret);
            if !secret.trim().is_empty() {
                body.push(format!("DM Secrets: {}", secret.trim()));
            }
        }
    }
    let marker = if is_provisional(&node.labels) {
        " (provisional)"
    } else {
        ""
    };
    let mut line = format!("- [{}] {}{marker}", node.id, node.title);
    if !body.is_empty() {
        line.push_str(": ");
        line.push_str(&body.join(" "));
    }
    line
}

/// Whether the rule is marked provisional in the pinned text: it carries the `Needs detail` Label (ADR 0030, ADR
/// 0027). The match ignores case, as the write path does.
fn is_provisional(labels: &[Label]) -> bool {
    labels
        .iter()
        .any(|l| l.name.eq_ignore_ascii_case(NEEDS_DETAIL_LABEL))
}
