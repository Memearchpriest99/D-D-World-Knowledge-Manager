//! The onboarding harness (ADR 0014): one harness around the local model for every Onboarding Mode. Modes
//! differ only in their system prompt and stage guidance, which live in a data file
//! (`data/onboarding/modes.json`), as do the harness's own prompts. The harness owns each mode's fixed
//! stage list; each turn sends the model only the system prompt, the current stage, a compact summary of
//! accepted content and the last few messages. Everything the model proposes comes back as
//! `NodeProposal` values; accepting one is the engine's `accept_node_proposal` (ADR 0009, ADR 0020).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::json;
use world_engine::{visible_hook_length, GraphSummary, NodeProposal, PinnedContext, HOOK_LIMIT};

use crate::ai::{Ai, ProposeError};
use crate::backend::{GenerateRequest, Message};
use crate::pinned::with_pinned_rules;

/// The data file versions this build reads.
const SUPPORTED_SCHEMA_VERSION: u32 = 1;
/// Mention tokens are stored with this text, so a title may not contain it.
const MENTION_TOKEN: &str = "](node:";
const TURN_MAX_TOKENS: u32 = 1536;
const REDO_MAX_TOKENS: u32 = 512;

/// One stage of a mode, as the data file gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingStage {
    pub id: String,
    /// What the DM sees, also in the no-AI checklist.
    pub name: String,
    /// What the model is told to do in this stage.
    pub guidance: String,
    /// The assistant's first message when the stage starts.
    pub opener: String,
}

/// One Onboarding Mode, as the data file gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingMode {
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub stages: Vec<OnboardingStage>,
}

/// The onboarding data file: the harness prompts and every mode's stage list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Onboarding {
    pub schema_version: u32,
    /// How many earlier messages each turn sends.
    pub recent_messages: usize,
    pub harness_prompt: String,
    pub redo_prompt: String,
    /// What the model is told when it summarises a finished onboarding (onboarding_summary.rs).
    pub summary_prompt: String,
    pub modes: Vec<OnboardingMode>,
}

/// Reads and checks the onboarding data file.
pub fn parse_onboarding(json: &str) -> Result<Onboarding, String> {
    let data: Onboarding =
        serde_json::from_str(json).map_err(|e| format!("onboarding data file: {e}"))?;
    if data.schema_version != SUPPORTED_SCHEMA_VERSION {
        return Err(format!(
            "onboarding data file: schema version {} is not {SUPPORTED_SCHEMA_VERSION}",
            data.schema_version
        ));
    }
    if data.modes.is_empty() {
        return Err("onboarding data file: no modes".into());
    }
    if data.harness_prompt.trim().is_empty()
        || data.redo_prompt.trim().is_empty()
        || data.summary_prompt.trim().is_empty()
    {
        return Err("onboarding data file: a harness prompt is empty".into());
    }
    let mut ids = HashSet::new();
    for mode in &data.modes {
        if !ids.insert(mode.id.as_str()) {
            return Err(format!(
                "onboarding data file: mode {} is listed twice",
                mode.id
            ));
        }
        if mode.stages.is_empty() {
            return Err(format!(
                "onboarding data file: mode {} has no stages",
                mode.id
            ));
        }
        if mode.name.trim().is_empty() || mode.system_prompt.trim().is_empty() {
            return Err(format!(
                "onboarding data file: mode {} needs a name and a system prompt",
                mode.id
            ));
        }
        let mut stage_ids = HashSet::new();
        for stage in &mode.stages {
            if !stage_ids.insert(stage.id.as_str()) || stage.name.trim().is_empty() {
                return Err(format!(
                    "onboarding data file: mode {} has a duplicate or unnamed stage",
                    mode.id
                ));
            }
        }
    }
    Ok(data)
}

/// Why a turn produced nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnboardingError {
    UnknownMode(String),
    UnknownStage {
        mode: String,
        stage: usize,
    },
    Propose(ProposeError),
    /// The model's summary of a finished onboarding was empty.
    NoSummary,
    /// The model failed while writing the summary.
    SummaryFailed,
}

impl std::fmt::Display for OnboardingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OnboardingError::UnknownMode(id) => {
                write!(f, "There is no onboarding mode called {id}.")
            }
            OnboardingError::UnknownStage { mode, stage } => {
                write!(f, "Onboarding mode {mode} has no stage {stage}.")
            }
            OnboardingError::Propose(e) => write!(f, "{e}"),
            OnboardingError::NoSummary => write!(
                f,
                "The model wrote no summary. Write one yourself, or skip it."
            ),
            OnboardingError::SummaryFailed => write!(
                f,
                "The model could not write a summary. Try again, write one yourself, or skip it."
            ),
        }
    }
}

/// One turn: what the DM wrote, and what the harness tells the model with it.
#[derive(Clone, Debug, Default)]
pub struct Turn {
    pub mode: String,
    /// The stage's index in the mode's list.
    pub stage: usize,
    /// Accepted content, as `world_engine::graph_summary` gives it.
    pub summary: GraphSummary,
    /// Every Node title in the World: links must name one of these or another proposal in the reply.
    pub known_titles: Vec<String>,
    /// The World's Label catalogue, offered to the model.
    pub labels: Vec<String>,
    /// The conversation so far, oldest first; only the last few are sent.
    pub history: Vec<Message>,
    pub text: String,
    /// The World Rules pinned text (ADR 0027), sent at the start of the system message.
    pub rules: PinnedContext,
}

/// Sending one proposal back with a note.
#[derive(Clone, Debug, Default)]
pub struct Redo {
    pub mode: String,
    pub stage: usize,
    pub summary: GraphSummary,
    pub known_titles: Vec<String>,
    pub labels: Vec<String>,
    pub proposal: NodeProposal,
    pub note: String,
    /// The World Rules pinned text (ADR 0027), sent at the start of the system message.
    pub rules: PinnedContext,
}

/// The model's answer to a turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnReply {
    pub reply: String,
    pub proposals: Vec<NodeProposal>,
}

fn lower(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Rejects a proposal the engine would refuse, or one that links to a Node that does not exist.
fn check_proposal(p: &NodeProposal, titles: &HashSet<String>) -> Result<(), String> {
    if p.title.trim().is_empty() || p.title.contains(MENTION_TOKEN) {
        return Err("bad title".into());
    }
    if visible_hook_length(&p.hook) > HOOK_LIMIT {
        return Err("hook too long".into());
    }
    for link in &p.links {
        if link.predicate.trim().is_empty() {
            return Err("empty predicate".into());
        }
        if !titles.contains(&lower(&link.target)) {
            return Err("unknown link target".into());
        }
    }
    Ok(())
}

impl Onboarding {
    pub fn mode(&self, id: &str) -> Option<&OnboardingMode> {
        self.modes.iter().find(|m| m.id == id)
    }

    /// The stage after this one, or None at the last stage. The harness, not the model, moves stages.
    pub fn stage_after(&self, mode: &str, stage: usize) -> Option<usize> {
        let count = self.mode(mode)?.stages.len();
        (stage + 1 < count).then_some(stage + 1)
    }

    fn stage(
        &self,
        mode: &str,
        stage: usize,
    ) -> Result<(&OnboardingMode, &OnboardingStage), OnboardingError> {
        let m = self
            .mode(mode)
            .ok_or_else(|| OnboardingError::UnknownMode(mode.to_string()))?;
        let s = m.stages.get(stage).ok_or(OnboardingError::UnknownStage {
            mode: mode.to_string(),
            stage,
        })?;
        Ok((m, s))
    }

    /// The system prompt: the harness's instructions, the mode's, the stage, the Labels and the summary.
    fn system(
        &self,
        rules: &PinnedContext,
        mode: &OnboardingMode,
        stage: &OnboardingStage,
        labels: &[String],
        summary: &GraphSummary,
    ) -> Message {
        Message::system(with_pinned_rules(
            &rules.text,
            &format!(
            "{}\n\n{}\n\nCurrent stage ({} of {}): {}. {}\n\nLabels: {}\n\nAccepted so far:\n{}",
            self.harness_prompt.trim(),
            mode.system_prompt.trim(),
            mode.stages
                .iter()
                .position(|s| s.id == stage.id)
                .unwrap_or(0)
                + 1,
            mode.stages.len(),
            stage.name,
            stage.guidance.trim(),
            labels.join(", "),
            summary.to_text(),
            ),
        ))
    }

    /// Asks the model for a reply and proposals. Unreadable output, or a proposal that names a Node that
    /// is not in the World or in the same reply, is retried once (ADR 0022). Writes nothing.
    pub fn turn(&self, ai: &Ai, turn: &Turn) -> Result<TurnReply, OnboardingError> {
        let (mode, stage) = self.stage(&turn.mode, turn.stage)?;
        let mut messages = vec![self.system(&turn.rules, mode, stage, &turn.labels, &turn.summary)];
        let skip = turn.history.len().saturating_sub(self.recent_messages);
        messages.extend(turn.history.iter().skip(skip).cloned());
        messages.push(Message::user(turn.text.clone()));
        let request = GenerateRequest {
            kind: "onboarding.turn".into(),
            messages,
            max_tokens: TURN_MAX_TOKENS,
            json_schema: Some(json!({
                "type": "object",
                "properties": {
                    "reply": { "type": "string" },
                    "proposals": { "type": "array", "items": NodeProposal::json_schema() }
                },
                "required": ["reply", "proposals"]
            })),
            temperature: None,
        };
        let known: HashSet<String> = turn.known_titles.iter().map(|t| lower(t)).collect();
        ai.propose(&request, |reply: &TurnReply| {
            if reply.reply.trim().is_empty() && reply.proposals.is_empty() {
                return Err("empty reply".into());
            }
            let mut titles = known.clone();
            titles.extend(reply.proposals.iter().map(|p| lower(&p.title)));
            reply
                .proposals
                .iter()
                .try_for_each(|p| check_proposal(p, &titles))
        })
        .map_err(OnboardingError::Propose)
    }

    /// Asks the model for one replacement for a proposal the DM sent back with a note. Writes nothing.
    pub fn redo(&self, ai: &Ai, redo: &Redo) -> Result<NodeProposal, OnboardingError> {
        let (mode, stage) = self.stage(&redo.mode, redo.stage)?;
        let previous = serde_json::to_string(&redo.proposal).unwrap_or_default();
        let request = GenerateRequest {
            kind: "onboarding.redo".into(),
            messages: vec![
                self.system(&redo.rules, mode, stage, &redo.labels, &redo.summary),
                Message::user(format!(
                    "{}\n\nProposal: {previous}\n\nNote: {}",
                    self.redo_prompt.trim(),
                    redo.note.trim()
                )),
            ],
            max_tokens: REDO_MAX_TOKENS,
            json_schema: Some(NodeProposal::json_schema()),
            temperature: None,
        };
        let titles: HashSet<String> = redo.known_titles.iter().map(|t| lower(t)).collect();
        ai.propose(&request, |p: &NodeProposal| check_proposal(p, &titles))
            .map_err(OnboardingError::Propose)
    }
}
