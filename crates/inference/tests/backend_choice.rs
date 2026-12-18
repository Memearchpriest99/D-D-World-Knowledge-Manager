//! Backend choice (ticket 08): for the GPU the DM picked, the supervisor orders the usable backends (CUDA,
//! then Vulkan) and runs the first. Tests use the fake backends; the CUDA fake stands for the real CUDA
//! probe, so no GPU is needed.
mod support;

use std::sync::Arc;

use inference::{Ai, AiState, FakeBackend, Unusable};
use support::rtx;
use tempfile::TempDir;

/// The real tier file plus a `cuda` backend that copies the Vulkan footprints. Only tests use it: the
/// shipped data has no CUDA backend yet (ticket 09).
fn tiers_with_cuda() -> world_engine::ModelTiers {
    let mut json: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let backends = json["backends"].as_array_mut().unwrap();
    let mut cuda = backends
        .iter()
        .find(|b| b["id"] == "vulkan")
        .unwrap()
        .clone();
    cuda["id"] = "cuda".into();
    cuda["label"] = "CUDA (test)".into();
    cuda["cudaVersion"] = "12.4".into();
    backends.insert(0, cuda);
    world_engine::parse_model_tiers(&json.to_string()).expect("tier file with a cuda test backend")
}

fn cuda_fake(devices: Vec<inference::Gpu>) -> Arc<FakeBackend> {
    Arc::new(FakeBackend::with_id("cuda", devices))
}

fn vulkan_fake(devices: Vec<inference::Gpu>) -> Arc<FakeBackend> {
    Arc::new(FakeBackend::new(devices))
}

#[test]
fn an_nvidia_gpu_with_a_usable_cuda_picks_cuda() {
    let dir = TempDir::new().unwrap();
    let devices = vec![rtx(7131)];
    let ai = Ai::with_backends(
        vec![cuda_fake(devices.clone()), vulkan_fake(devices)],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert_eq!(status.device.unwrap().key, rtx(0).key);
}

#[test]
fn an_nvidia_gpu_without_the_cuda_driver_library_picks_vulkan_and_says_why() {
    let dir = TempDir::new().unwrap();
    let devices = vec![rtx(7131)];
    let cuda = cuda_fake(devices.clone());
    cuda.set_unusable(&rtx(0).key, Unusable::LibraryMissing);
    let ai = Ai::with_backends(
        vec![cuda, vulkan_fake(devices)],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    let cuda_choice = status.backends.iter().find(|b| b.id == "cuda").unwrap();
    assert!(!cuda_choice.chosen);
    assert_eq!(cuda_choice.unusable, Some(Unusable::LibraryMissing));
}
