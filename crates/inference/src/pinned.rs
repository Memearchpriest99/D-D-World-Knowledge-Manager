//! World Rules as pinned context (ADR 0027) for the AI prompts. The engine builds the text (`world_engine::
//! pinned_context`, or `pinned_context_without_secret_texts` for a prompt that must carry no secret text); this
//! gives it the budget of the tier in use and puts it at the start of a prompt's system message, so every prompt
//! that uses it opens with the same words.

use std::path::Path;

use world_engine::{EngineError, PinnedContext};

use crate::ai::Ai;

/// The budget when no tier is loaded: the Small class's figure in the tier file (ADR 0027).
pub(crate) const NO_TIER_BUDGET_TOKENS: usize = 384;

/// The pinned text for a World, with each rule's secrets and who knows each rule and secret, within the budget of the
/// tier in use.
pub fn pinned_rules(ai: &Ai, world: &Path) -> Result<PinnedContext, EngineError> {
    world_engine::pinned_context(world, ai.pinned_rules_budget())
}

/// The pinned text for a World without the text of any secret, within the budget of the tier in use (ADR 0034). The
/// same rules as `pinned_rules`: it hides nothing except the secret texts, and who knows each rule and secret.
pub fn pinned_rules_without_secret_texts(
    ai: &Ai,
    world: &Path,
) -> Result<PinnedContext, EngineError> {
    world_engine::pinned_context_without_secret_texts(world, ai.pinned_rules_budget())
}

/// The system message with the pinned text in front, so every prompt that uses it opens with the same words.
/// With no pinned text the system message is unchanged.
pub fn with_pinned_rules(rules: &str, system: &str) -> String {
    if rules.is_empty() {
        system.to_string()
    } else {
        format!("{rules}\n\n{system}")
    }
}
