//! The tier the installer fetches: the largest that fits the GPU the app would use, by the same budget rule
//! as loading (ADR 0010, ADR 0011).
mod support;

use support::{intel, rtx, Rig};

#[test]
fn the_tier_to_install_is_the_largest_that_fits_the_chosen_gpu() {
    let rig = Rig::new(vec![intel(3000), rtx(7131)]);
    let (gpu, tier) = rig.ai().tier_to_install().unwrap();
    assert_eq!(gpu.name, rtx(0).name);
    assert_eq!(tier.id, "large");
}

#[test]
fn less_free_memory_installs_the_small_tier() {
    let rig = Rig::new(vec![rtx(5000)]);
    let (_, tier) = rig.ai().tier_to_install().unwrap();
    assert_eq!(tier.id, "small");
}

#[test]
fn nothing_is_installed_when_no_tier_fits_or_there_is_no_gpu() {
    assert!(Rig::new(vec![rtx(1800)]).ai().tier_to_install().is_none());
    assert!(Rig::new(vec![]).ai().tier_to_install().is_none());
}

#[test]
fn the_gpu_the_dm_chose_decides_the_tier() {
    let rig = Rig::new(vec![intel(5000), rtx(7131)]);
    let ai = rig.ai();
    let intel_key = intel(0).key;
    ai.choose_gpu(&intel_key);
    let (gpu, tier) = ai.tier_to_install().unwrap();
    assert_eq!(gpu.key, intel_key);
    assert_eq!(tier.id, "small");
}
