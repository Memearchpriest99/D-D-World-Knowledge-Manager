//! Memory other programs hold on a GPU (ticket 31). NVML reports the device's memory in use but no per-process
//! memory on WDDM, so the figure is the device's used memory less this app's own. Before a load this app holds
//! no model memory, so the caller passes the whole used figure; the notice names only a byte total and a flag.

use world_engine::{BackendTiers, ModelTiers};

use crate::backend::MemoryUse;
use crate::budget::other_programs_changed_tier;
use crate::status::Notice;

/// The notice when other programs changed the tier, or hold more than a quarter of the device; None otherwise.
pub(crate) fn notice(
    tiers: &ModelTiers,
    backend: &BackendTiers,
    memory: MemoryUse,
    free_bytes: u64,
    override_bytes: Option<u64>,
) -> Option<Notice> {
    let bytes = memory.used;
    if bytes == 0 {
        return None;
    }
    let changed_tier =
        other_programs_changed_tier(tiers, backend, free_bytes, bytes, override_bytes);
    let more_than_a_quarter = u128::from(bytes) * 4 > u128::from(memory.total);
    (changed_tier || more_than_a_quarter).then_some(Notice::OtherPrograms {
        bytes,
        changed_tier,
    })
}
