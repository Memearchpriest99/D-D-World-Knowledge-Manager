//! Opt-in check against this machine's real NVIDIA driver (`nvcuda.dll` and the CUDA driver API). It needs an
//! NVIDIA GPU and driver, so it is ignored by default and never runs in CI:
//! `cargo test -p inference --test real_cuda -- --ignored --nocapture`.
use inference::{gpu_from_device, Backend, MemorySource, ModelFolder, SidecarBackend};

/// The free memory nvidia-smi reports for the GPU with this UUID, in MiB, or None when it does not list it.
fn nvidia_smi_free_mib(uuid: &str) -> Option<u64> {
    let out = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=uuid,memory.free",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| {
            let (listed, free) = line.split_once(',')?;
            (listed.trim().trim_start_matches("GPU-") == uuid.trim_start_matches("GPU-"))
                .then(|| free.trim().parse().ok())
                .flatten()
        })
}

#[test]
#[ignore = "needs an NVIDIA GPU and driver on this machine"]
fn the_real_driver_can_run_on_each_nvidia_gpu_vulkan_lists() {
    // The tier file lists the CUDA backend with its pinned CUDA version (ticket 20).
    let tiers =
        world_engine::parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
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
        // NVML's free memory is the budget's figure, and it reads what nvidia-smi reads (ticket 25).
        assert_eq!(
            backend.memory_source(&gpu),
            Some(MemorySource::Nvml),
            "{}",
            gpu.name
        );
        let placement = backend.usable(&gpu).unwrap();
        let uuid = gpu.uuid.clone().expect("Vulkan lists the GPU's UUID");
        let smi = nvidia_smi_free_mib(&uuid).expect("nvidia-smi lists the GPU");
        let nvml = placement.gpu.free_bytes >> 20;
        eprintln!("{}: free MiB nvml {nvml}, nvidia-smi {smi}", gpu.name);
        assert!(
            nvml.abs_diff(smi) <= 128,
            "NVML {nvml} MiB, nvidia-smi {smi} MiB"
        );
    }
}
