//! The VRAM budget and tier choice (ADR 0010). Pure functions over the tier file.

use world_engine::{BackendTiers, ModelTier, ModelTiers};

/// The bytes AI may use on a device: `min(hard cap, budgetPercent of free device-local memory)`, lowered
/// further by the developer override when one is set. The override never raises the budget.
pub fn budget_bytes(tiers: &ModelTiers, free_bytes: u64, override_bytes: Option<u64>) -> u64 {
    let share = u128::from(free_bytes) * u128::from(tiers.budget_percent) / 100;
    let share = u64::try_from(share).unwrap_or(u64::MAX);
    share
        .min(tiers.hard_cap_bytes)
        .min(override_bytes.unwrap_or(u64::MAX))
}

/// The tiers of a backend whose footprint fits the budget, largest first.
pub fn tiers_that_fit(backend: &BackendTiers, budget_bytes: u64) -> Vec<&ModelTier> {
    let mut fit: Vec<&ModelTier> = backend
        .tiers
        .iter()
        .filter(|t| t.footprint_bytes <= budget_bytes)
        .collect();
    fit.sort_by_key(|t| std::cmp::Reverse(t.footprint_bytes));
    fit
}

/// Whether memory other programs hold changed the tier (ticket 31): the largest tier that fits the budget now is not
/// the one that fits once `held` bytes are free as well.
pub(crate) fn other_programs_changed_tier(
    tiers: &ModelTiers,
    backend: &BackendTiers,
    free_bytes: u64,
    held: u64,
    override_bytes: Option<u64>,
) -> bool {
    let now = tiers_that_fit(backend, budget_bytes(tiers, free_bytes, override_bytes))
        .first()
        .map(|t| t.id.as_str());
    let without = tiers_that_fit(
        backend,
        budget_bytes(tiers, free_bytes.saturating_add(held), override_bytes),
    )
    .first()
    .map(|t| t.id.as_str());
    now != without
}

/// The tier with the largest footprint: anything else is a "smaller tier".
pub(crate) fn largest_tier(backend: &BackendTiers) -> Option<&ModelTier> {
    backend.tiers.iter().max_by_key(|t| t.footprint_bytes)
}

/// The free memory the smallest tier needs.
pub(crate) fn smallest_need(backend: &BackendTiers) -> u64 {
    backend
        .tiers
        .iter()
        .map(|t| t.min_free_vram_bytes)
        .min()
        .unwrap_or(0)
}
