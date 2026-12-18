//! Budget and tier selection from synthetic numbers (ADR 0010).
mod support;

use inference::{budget_bytes, tiers_that_fit};
use support::{tiers, GIB, MIB};

#[test]
fn the_budget_is_half_the_free_memory() {
    assert_eq!(budget_bytes(&tiers(), 6 * GIB, None), 3 * GIB);
}

#[test]
fn the_budget_never_exceeds_the_hard_cap() {
    assert_eq!(budget_bytes(&tiers(), 16 * GIB, None), 4 * GIB);
}

#[test]
fn the_developer_override_only_ever_lowers_the_budget() {
    assert_eq!(budget_bytes(&tiers(), 7 * GIB, Some(2 * GIB)), 2 * GIB);
    assert_eq!(budget_bytes(&tiers(), 2 * GIB, Some(3 * GIB)), GIB);
}

#[test]
fn the_largest_tier_that_fits_comes_first() {
    let t = tiers();
    let ids = |free: u64| -> Vec<String> {
        tiers_that_fit(t.backend("vulkan").unwrap(), budget_bytes(&t, free, None))
            .iter()
            .map(|tier| tier.id.clone())
            .collect()
    };
    // The DM's RTX 5060 with 7131 MiB free: a 3565 MiB budget holds the large tier (3454 MiB).
    assert_eq!(ids(7131 * MIB), ["large", "small"]);
    assert_eq!(ids(5000 * MIB), ["small"]);
    // An Intel UHD with 1.8 GB free gets about 900 MiB: nothing fits.
    assert!(ids(1800 * MIB).is_empty());
}

#[test]
fn a_tier_fits_exactly_at_its_minimum_free_memory() {
    let t = tiers();
    let small = &t.backend("vulkan").unwrap().tiers[0];
    let fit = tiers_that_fit(
        t.backend("vulkan").unwrap(),
        budget_bytes(&t, small.min_free_vram_bytes, None),
    );
    assert_eq!(fit.len(), 1);
    let none = tiers_that_fit(
        t.backend("vulkan").unwrap(),
        budget_bytes(&t, small.min_free_vram_bytes - 2, None),
    );
    assert!(none.is_empty());
}
