//! The supervisor over the fake backend: GPU picker, budget and tiers, notices, the unavailable state,
//! crash-loop protection and the first-run self-test.
mod support;

use inference::{AiState, FakeLoad, Notice, Scripted, Unavailable};
use support::{intel, rtx, Rig, MIB};

#[test]
fn the_picker_lists_every_device_and_preselects_a_discrete_gpu_that_fits() {
    let rig = Rig::new(vec![intel(8283), rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    let picker = ai.picker();
    assert_eq!(picker.len(), 2);
    let names: Vec<&str> = picker.iter().map(|d| d.gpu.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Intel(R) Arc(TM) 140T GPU",
            "NVIDIA GeForce RTX 5060 Laptop GPU"
        ]
    );
    assert!(picker[0].gpu.integrated);
    assert!(!picker[1].gpu.integrated);
    assert_eq!(picker[1].gpu.device_local_bytes, 7899 * MIB);
    // The Intel reports more free memory, but it shares system memory: a discrete GPU that fits a tier
    // is preselected first, then the one with most free memory.
    assert!(!picker[0].selected);
    assert!(picker[1].selected);
}

#[test]
fn the_most_free_memory_wins_among_discrete_gpus() {
    let rig = Rig::new(vec![
        support::gpu(0, "Small Discrete", 4096, 3900, false),
        support::gpu(1, "Big Discrete", 16384, 15000, false),
    ]);
    let status = rig.ai().start();
    assert_eq!(status.device.unwrap().name, "Big Discrete");
}

#[test]
fn an_integrated_gpu_is_preselected_when_no_discrete_gpu_fits_a_tier() {
    let rig = Rig::new(vec![intel(8283), rtx(1800)]);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.device.unwrap().key, intel(0).key);
}

#[test]
fn the_choice_is_remembered_on_the_next_launch() {
    let rig = Rig::new(vec![intel(8283), rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    let rtx_key = rtx(0).key;
    let status = ai.choose_gpu(&rtx_key);
    assert_eq!(status.device.as_ref().unwrap().key, rtx_key);
    drop(ai);

    let next = rig.ai();
    let status = next.start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.device.unwrap().key, rtx_key);
    assert!(status.notices.is_empty());
}

#[test]
fn a_saved_device_that_is_gone_falls_back_to_the_default_with_a_notice() {
    let rig = Rig::new(vec![intel(8283), rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    ai.choose_gpu(&rtx(0).key);
    drop(ai);

    rig.fake.set_devices(vec![intel(8283)]);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.device.as_ref().unwrap().key, intel(0).key);
    assert!(status.notices.contains(&Notice::DeviceGone {
        saved: "NVIDIA GeForce RTX 5060 Laptop GPU".into(),
        using: "Intel(R) Arc(TM) 140T GPU".into(),
    }));
}

#[test]
fn a_device_with_room_for_the_largest_tier_loads_it_with_no_notice() {
    let rig = Rig::new(vec![rtx(7131)]);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.tier.unwrap().id, "large");
    assert!(status.notices.is_empty());
    assert_eq!(rig.fake.loaded().as_deref(), Some("large"));
}

#[test]
fn a_smaller_tier_forced_by_the_device_is_named_with_the_device_and_its_free_memory() {
    let rig = Rig::new(vec![rtx(5000)]);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.tier.unwrap().id, "small");
    assert_eq!(
        status.notices,
        vec![Notice::SmallerTier {
            tier: "Small".into(),
            device: "NVIDIA GeForce RTX 5060 Laptop GPU".into(),
            free_bytes: 5000 * MIB,
        }]
    );
}

#[test]
fn when_nothing_fits_ai_is_unavailable_naming_the_device_and_nothing_is_loaded() {
    let rig = Rig::new(vec![intel(1800)]);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Unavailable);
    match status.unavailable.unwrap() {
        Unavailable::NothingFits {
            device,
            free_bytes,
            needed_free_bytes,
        } => {
            assert_eq!(device, "Intel(R) Arc(TM) 140T GPU");
            assert_eq!(free_bytes, 1800 * MIB);
            assert_eq!(
                needed_free_bytes,
                support::tiers().backend("vulkan").unwrap().tiers[0].min_free_vram_bytes
            );
        }
        other => panic!("expected NothingFits, got {other:?}"),
    }
    assert!(rig.fake.loads().is_empty());
}

#[test]
fn with_no_gpu_ai_is_unavailable() {
    let rig = Rig::new(vec![]);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Unavailable);
    assert_eq!(status.unavailable, Some(Unavailable::NoGpu));
}

#[test]
fn a_recheck_loads_once_memory_has_been_freed() {
    let rig = Rig::new(vec![rtx(1800)]);
    let ai = rig.ai();
    assert_eq!(ai.start().state, AiState::Unavailable);
    rig.fake.set_free(&rtx(0).key, 7131 * MIB);
    let status = ai.recheck();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.tier.unwrap().id, "large");
}

#[test]
fn a_running_model_is_not_evicted_when_other_software_takes_memory() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake.set_free(&rtx(0).key, 500 * MIB);
    let status = ai.recheck();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.tier.unwrap().id, "large");
    assert_eq!(rig.fake.loads(), ["large"]);
    assert_eq!(rig.fake.loaded().as_deref(), Some("large"));
}

#[test]
fn a_new_load_is_refused_when_the_memory_is_no_longer_there() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake.set_free(&rtx(0).key, 500 * MIB);
    let status = ai.choose_gpu(&rtx(0).key);
    assert_eq!(status.state, AiState::Unavailable);
    assert!(matches!(
        status.unavailable,
        Some(Unavailable::NothingFits { .. })
    ));
}

#[test]
fn a_load_measured_over_the_budget_steps_down_a_tier() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake.push_load(FakeLoad::UsesBytes(3900 * MIB));
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.tier.as_ref().unwrap().id, "small");
    assert_eq!(rig.fake.loads(), ["large", "small"]);
    assert!(matches!(status.notices[0], Notice::SmallerTier { .. }));
}

#[test]
fn the_developer_budget_override_forces_a_smaller_tier_or_none() {
    let rig = Rig::new(vec![rtx(7131)]);
    std::fs::write(
        rig.settings_file(),
        format!("{{\"budgetOverrideBytes\": {}}}", 2000 * MIB),
    )
    .unwrap();
    assert_eq!(rig.ai().start().tier.unwrap().id, "small");

    std::fs::write(
        rig.settings_file(),
        format!("{{\"budgetOverrideBytes\": {}}}", 1000 * MIB),
    )
    .unwrap();
    assert_eq!(rig.ai().start().state, AiState::Unavailable);
}

#[test]
fn two_consecutive_load_crashes_mark_the_device_failed_until_retried_from_the_picker() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake.push_load(FakeLoad::Crash);
    rig.fake.push_load(FakeLoad::Crash);
    let ai = rig.ai();
    let first = ai.start();
    assert_eq!(first.state, AiState::Unavailable);
    assert!(matches!(
        first.unavailable,
        Some(Unavailable::LoadCrashed { .. })
    ));
    let second = ai.recheck();
    assert_eq!(
        second.unavailable,
        Some(Unavailable::DeviceFailed {
            device: "NVIDIA GeForce RTX 5060 Laptop GPU".into()
        })
    );
    drop(ai);

    // The next launch does not try the device again on its own.
    let next = rig.ai();
    let status = next.start();
    assert!(matches!(
        status.unavailable,
        Some(Unavailable::DeviceFailed { .. })
    ));
    assert_eq!(rig.fake.loads().len(), 2);
    assert!(next.picker()[0].failed);

    // Retrying from the picker clears the mark and loads.
    let retried = next.choose_gpu(&rtx(0).key);
    assert_eq!(retried.state, AiState::Ready);
    assert!(!next.picker()[0].failed);
}

#[test]
fn a_successful_load_resets_the_crash_count() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake.push_load(FakeLoad::Crash);
    rig.fake.push_load(FakeLoad::Ok);
    let ai = rig.ai();
    ai.start();
    assert_eq!(ai.recheck().state, AiState::Ready);
    drop(ai);
    rig.fake.push_load(FakeLoad::Crash);
    let status = rig.ai().start();
    assert!(matches!(
        status.unavailable,
        Some(Unavailable::LoadCrashed { .. })
    ));
}

#[test]
fn the_first_run_self_test_runs_once_per_device_and_tier() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.ai().start();
    rig.ai().start();
    let self_tests = rig
        .fake
        .calls()
        .iter()
        .filter(|c| c.as_str() == "generate:self-test")
        .count();
    assert_eq!(self_tests, 1);
    assert!(rig.fake.calls().iter().any(|c| c == "embed"));
}

#[test]
fn a_failing_self_test_makes_ai_unavailable_with_the_reason_and_frees_the_gpu() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake.push_reply(Scripted::Crash);
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Unavailable);
    assert!(matches!(
        status.unavailable,
        Some(Unavailable::SelfTestFailed { .. })
    ));
    assert_eq!(rig.fake.loaded(), None);
}

#[test]
fn a_tier_whose_files_are_missing_steps_down_to_an_installed_one() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake
        .push_load(FakeLoad::Missing("Qwen_Qwen3.5-4B-Q4_K_M.gguf".into()));
    let status = rig.ai().start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.tier.unwrap().id, "small");
}

#[test]
fn with_no_tier_installed_ai_is_unavailable_naming_a_missing_file() {
    let rig = Rig::new(vec![rtx(7131)]);
    rig.fake
        .push_load(FakeLoad::Missing("Qwen_Qwen3.5-4B-Q4_K_M.gguf".into()));
    rig.fake
        .push_load(FakeLoad::Missing("Qwen_Qwen3.5-2B-Q4_K_M.gguf".into()));
    let status = rig.ai().start();
    assert_eq!(
        status.unavailable,
        Some(Unavailable::ModelMissing {
            file: "Qwen_Qwen3.5-2B-Q4_K_M.gguf".into()
        })
    );
}
