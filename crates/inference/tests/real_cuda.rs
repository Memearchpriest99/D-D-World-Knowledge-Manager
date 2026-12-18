//! Opt-in check against this machine's real NVIDIA driver (`nvcuda.dll` and the CUDA driver API). It needs an
//! NVIDIA GPU and driver, so it is ignored by default and never runs in CI:
//! `cargo test -p inference --test real_cuda -- --ignored --nocapture`.
use inference::{gpu_from_device, Backend, ModelFolder, SidecarBackend};

#[test]
#[ignore = "needs an NVIDIA GPU and driver on this machine"]
fn the_real_driver_can_run_on_each_nvidia_gpu_vulkan_lists() {
    let mut tiers: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let vulkan = tiers["backends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "vulkan")
        .unwrap()
        .clone();
    let mut cuda = vulkan;
    cuda["id"] = "cuda".into();
    tiers["backends"].as_array_mut().unwrap().insert(0, cuda);
    let tiers = world_engine::parse_model_tiers(&tiers.to_string()).unwrap();
    let spec = tiers.backend("cuda").unwrap();

    let dir = tempfile::tempdir().unwrap();
    let backend = SidecarBackend::new(
        ModelFolder::resolve(dir.path(), None),
        dir.path().join("ai-checksums.json"),
        spec,
    )
    .unwrap();

    let nvidia: Vec<_> = diagnostics::vulkan_devices()
        .iter()
        .filter(|d| d.vendor_id == 0x10DE)
        .filter_map(gpu_from_device)
        .collect();
    assert!(!nvidia.is_empty(), "Vulkan lists no NVIDIA GPU");
    for gpu in nvidia {
        match backend.usable(&gpu) {
            Ok(placement) => eprintln!(
                "{}: CUDA usable as ordinal {} (luid {:?}, uuid {:?})",
                gpu.name, placement.device_index, gpu.luid, gpu.uuid
            ),
            Err(reason) => panic!("{} refused by CUDA: {reason:?}", gpu.name),
        }
    }
}
