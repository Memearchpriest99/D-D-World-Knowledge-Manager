//! Other programs' GPU memory (ticket 31): when NVML reports the device's memory in use, the supervisor names the
//! memory other programs hold when it changed the tier or when it is more than a quarter of the device. Fake
//! backends, no GPU. NVML does not report per-process memory on WDDM (ticket 31 finding), so the figure is the
//! device's used memory less this app's own (none before a load).
mod support;

use inference::{AiState, MemoryUse, Notice};
use support::{gpu, Rig, MIB};

/// The RTX with `used_mib` of its memory in use, as NVML reports it.
fn rig_with_use(total_mib: u64, free_mib: u64, used_mib: u64) -> Rig {
    let device = gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        total_mib,
        free_mib,
        false,
    );
    let rig = Rig::new(vec![device.clone()]);
    rig.fake.set_memory_use(
        &device.key,
        MemoryUse {
            total: total_mib * MIB,
            used: used_mib * MIB,
        },
    );
    rig
}

fn other_programs(bytes_mib: u64, changed_tier: bool) -> Notice {
    Notice::OtherPrograms {
        bytes: bytes_mib * MIB,
        changed_tier,
    }
}

#[test]
fn other_programs_that_force_a_smaller_tier_are_named_with_their_bytes() {
    // 2899 MiB in use by others: with it free, the 8 GB card would fit the large tier, so it changed the tier.
    let rig = rig_with_use(7899, 5000, 2899);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.tier.unwrap().id, "small");
    assert!(
        status.notices.contains(&other_programs(2899, true)),
        "notices were {:?}",
        status.notices
    );
}

#[test]
fn a_small_share_that_changes_no_tier_says_nothing() {
    // 899 MiB in use by others is under a quarter, and the large tier still fits: no notice.
    let rig = rig_with_use(7899, 7000, 899);
    let status = rig.ai().start();
    assert_eq!(status.tier.unwrap().id, "large");
    assert!(
        status.notices.is_empty(),
        "notices were {:?}",
        status.notices
    );
}

#[test]
fn more_than_a_quarter_held_by_others_is_named_even_when_no_tier_changes() {
    // 7000 of 16000 MiB (44%) in use by others; the 4 GiB cap keeps the large tier either way.
    let rig = rig_with_use(16000, 9000, 7000);
    let status = rig.ai().start();
    assert_eq!(status.tier.unwrap().id, "large");
    assert_eq!(status.notices, vec![other_programs(7000, false)]);
}

#[test]
fn a_tier_changed_by_others_is_named_even_when_their_share_is_small() {
    // 1399 MiB (18%) in use by others: with it free the large tier would fit, so the tier changed.
    let rig = rig_with_use(7899, 6500, 1399);
    let status = rig.ai().start();
    assert_eq!(status.tier.unwrap().id, "small");
    assert!(
        status.notices.contains(&other_programs(1399, true)),
        "notices were {:?}",
        status.notices
    );
}

#[test]
fn without_nvml_the_smaller_tier_notice_stands_and_no_other_programs_notice_is_made() {
    // No memory use is reported (no NVML): today's behaviour, with no invented figure.
    let rig = Rig::new(vec![gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        7899,
        5000,
        false,
    )]);
    let status = rig.ai().start();
    assert_eq!(status.tier.unwrap().id, "small");
    assert!(
        status
            .notices
            .iter()
            .all(|n| !matches!(n, Notice::OtherPrograms { .. })),
        "notices were {:?}",
        status.notices
    );
}

#[test]
fn the_other_programs_notice_carries_only_a_byte_total_and_a_flag() {
    // Privacy (ADR 0021): the notice reaches the panel, the log and the bundle as these fields only. No name,
    // path or id of any process.
    let json = serde_json::to_value(other_programs(2899, true)).unwrap();
    let object = json.as_object().unwrap();
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["bytes", "changedTier", "kind"]);
    assert_eq!(object["kind"], "otherPrograms");
    assert_eq!(object["bytes"], 2899 * MIB);
    assert_eq!(object["changedTier"], true);
}
