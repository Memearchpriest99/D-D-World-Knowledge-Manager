//! Backend choice (ticket 08): for the GPU the DM picked, the supervisor orders the usable backends (CUDA,
//! then Vulkan) and runs the first. Tests use the fake backends; the CUDA fake stands for the real CUDA
//! probe, so no GPU is needed.
mod support;

use std::path::PathBuf;
use std::sync::Arc;

use inference::{
    Ai, AiState, Backend, CudaDevice, CudaProbe, CudaVersion, DeviceMemory, FakeBackend,
    FakeCudaDriver, FakeLoad, FakeNvml, Gpu, MemorySource, MemoryUse, ModelFolder, Nvml, Scripted,
    SidecarBackend, Unusable,
};
use support::{rtx, MIB};
use tempfile::TempDir;

const NVIDIA: u32 = 0x10DE;
const INTEL: u32 = 0x8086;
const RTX_LUID: &str = "0x00000000_0x00013676";
const OTHER_LUID: &str = "0x00000000_0x0000abcd";
const SECOND_LUID: &str = "0x00000000_0x0000ef01";

/// A GPU as Vulkan lists it: its index, LUID and vendor. Free memory is the RTX's.
fn vulkan_gpu(index: u32, name: &str, vendor: u32, luid: &str) -> Gpu {
    let mut gpu = rtx(7131);
    gpu.index = index;
    gpu.name = name.to_string();
    gpu.vendor_id = vendor;
    gpu.luid = Some(luid.to_string());
    gpu.driver_version = "581.42".to_string();
    gpu
}

/// The same GPU after a driver update.
fn updated_driver(mut gpu: Gpu) -> Gpu {
    gpu.driver_version = "582.00".to_string();
    gpu
}

fn cuda_device(ordinal: u32, name: &str, luid: &str) -> CudaDevice {
    CudaDevice {
        ordinal,
        name: name.to_string(),
        luid: Some(luid.to_string()),
        uuid: None,
    }
}

/// The CUDA backend as the app builds it: the real sidecar with a CUDA probe over a fake driver library.
/// `library` is the driver's CUDA version, or None when the library does not load.
fn cuda_sidecar(
    dir: &TempDir,
    library: Option<&str>,
    devices: Vec<CudaDevice>,
) -> Arc<dyn Backend> {
    let spec = tiers_with_cuda().backend("cuda").unwrap().clone();
    let driver = FakeCudaDriver::new(library, devices);
    Arc::new(
        SidecarBackend::with_cuda_driver(
            ModelFolder::resolve(dir.path(), None),
            dir.path().join("ai-checksums.json"),
            &spec,
            Box::new(driver),
        )
        .unwrap(),
    )
}

fn choice<'a>(status: &'a inference::AiStatus, id: &str) -> &'a inference::BackendChoice {
    status.backends.iter().find(|b| b.id == id).unwrap()
}

/// The shipped tier file, which lists the CUDA backend (ticket 09).
fn tiers_with_cuda() -> world_engine::ModelTiers {
    support::tiers()
}

#[test]
fn the_required_cuda_version_is_the_tier_files_not_a_constant() {
    let mut json: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let cuda = json["backends"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|b| b["id"] == "cuda")
        .unwrap();
    cuda["cudaVersion"] = "12.2".into();
    let tiers = world_engine::parse_model_tiers(&json.to_string()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let backend = SidecarBackend::with_cuda_driver(
        ModelFolder::resolve(dir.path(), None),
        dir.path().join("ai-checksums.json"),
        tiers.backend("cuda").unwrap(),
        Box::new(FakeCudaDriver::new(
            Some("12.3"),
            vec![cuda_device(0, "RTX", RTX_LUID)],
        )),
    )
    .unwrap();
    let gpu = vulkan_gpu(1, "NVIDIA GeForce RTX 5060 Laptop GPU", NVIDIA, RTX_LUID);
    assert!(
        backend.usable(&gpu).is_ok(),
        "CUDA 12.3 covers a build made for 12.2"
    );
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

#[test]
fn cuda_matches_the_gpu_by_luid_not_by_index() {
    let dir = TempDir::new().unwrap();
    // CUDA lists another GPU first; the RTX is its ordinal 1 and shares the LUID of the Vulkan entry.
    let cuda = cuda_sidecar(
        &dir,
        Some("13.6"),
        vec![
            cuda_device(0, "Other", OTHER_LUID),
            cuda_device(1, "RTX", RTX_LUID),
        ],
    );
    let ai = Ai::with_backends(
        vec![
            cuda,
            vulkan_fake(vec![vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID)]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert!(choice(&status, "cuda").chosen);
    assert_eq!(choice(&status, "cuda").unusable, None);
    // The RTX is CUDA's ordinal 1, not the index 0 Vulkan gives it.
    assert_eq!(choice(&status, "cuda").device_index, Some(1));
}

#[test]
fn an_nvidia_gpu_that_cuda_does_not_list_by_luid_is_refused_even_when_an_index_exists() {
    let dir = TempDir::new().unwrap();
    // CUDA has two devices, so ordinal 0 and 1 both exist, but neither is this GPU.
    let cuda = cuda_sidecar(
        &dir,
        Some("13.6"),
        vec![
            cuda_device(0, "Other", OTHER_LUID),
            cuda_device(1, "Second", SECOND_LUID),
        ],
    );
    let ai = Ai::with_backends(
        vec![
            cuda,
            vulkan_fake(vec![vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID)]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert!(!choice(&status, "cuda").chosen);
    assert_eq!(
        choice(&status, "cuda").unusable,
        Some(Unusable::NoMatchingDevice)
    );
    assert!(choice(&status, "vulkan").chosen);
}

#[test]
fn an_old_driver_library_is_refused_with_both_versions() {
    let dir = TempDir::new().unwrap();
    let cuda = cuda_sidecar(&dir, Some("11.8"), vec![cuda_device(0, "RTX", RTX_LUID)]);
    let ai = Ai::with_backends(
        vec![
            cuda,
            vulkan_fake(vec![vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID)]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert!(choice(&status, "vulkan").chosen);
    assert_eq!(
        choice(&status, "cuda").unusable,
        Some(Unusable::DriverTooOld {
            driver_cuda: "11.8".into(),
            required: "13.5".into(),
        })
    );
}

#[test]
fn a_cuda_13_0_driver_is_too_old_for_the_13_5_build_and_vulkan_takes_over() {
    // Ticket 20: the driver branch R580 reports CUDA 13.0, which the CUDA 13.5 build does not run on.
    let dir = TempDir::new().unwrap();
    let cuda = cuda_sidecar(&dir, Some("13.0"), vec![cuda_device(0, "RTX", RTX_LUID)]);
    let ai = Ai::with_backends(
        vec![
            cuda,
            vulkan_fake(vec![vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID)]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert!(choice(&status, "vulkan").chosen);
    assert!(!choice(&status, "cuda").chosen);
    assert_eq!(
        choice(&status, "cuda").unusable,
        Some(Unusable::DriverTooOld {
            driver_cuda: "13.0".into(),
            required: "13.5".into(),
        })
    );
}

#[test]
fn the_shipped_cuda_build_requires_cuda_13_5() {
    assert_eq!(
        tiers_with_cuda()
            .backend("cuda")
            .unwrap()
            .cuda_version
            .as_deref(),
        Some("13.5")
    );
}

#[test]
fn a_missing_driver_library_is_refused() {
    let dir = TempDir::new().unwrap();
    let cuda = cuda_sidecar(&dir, None, vec![cuda_device(0, "RTX", RTX_LUID)]);
    let ai = Ai::with_backends(
        vec![
            cuda,
            vulkan_fake(vec![vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID)]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(
        choice(&status, "cuda").unusable,
        Some(Unusable::LibraryMissing)
    );
    assert!(choice(&status, "vulkan").chosen);
}

#[test]
fn an_intel_or_amd_gpu_never_uses_cuda() {
    let dir = TempDir::new().unwrap();
    // Even a CUDA device with the same LUID does not make a non-NVIDIA GPU CUDA-usable.
    let cuda = cuda_sidecar(&dir, Some("13.6"), vec![cuda_device(0, "Intel", RTX_LUID)]);
    let ai = Ai::with_backends(
        vec![
            cuda,
            vulkan_fake(vec![vulkan_gpu(
                0,
                "Intel(R) Arc(TM) 140T GPU",
                INTEL,
                RTX_LUID,
            )]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(choice(&status, "cuda").unusable, Some(Unusable::NotNvidia));
    assert!(choice(&status, "vulkan").chosen);
}

#[test]
fn a_failed_first_load_self_test_falls_back_to_vulkan_and_is_remembered_for_the_driver() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    // The CUDA self-test's generation is empty, so the self-test fails.
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.push_reply(Scripted::Reply(String::new()));
    let ai = Ai::with_backends(
        vec![cuda, vulkan_fake(vec![rtx_gpu.clone()])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready);
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    assert!(matches!(
        choice(&status, "cuda").unusable,
        Some(Unusable::SelfTestFailed { .. })
    ));
    drop(ai);

    // The next launch, same driver: CUDA is skipped without a load, even though it would now pass.
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    let status = Ai::with_backends(
        vec![cuda.clone(), vulkan_fake(vec![rtx_gpu])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    )
    .start();
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    assert!(cuda.loads().is_empty());
}

#[test]
fn a_remembered_self_test_failure_is_forgotten_when_the_driver_changes() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.push_reply(Scripted::Reply(String::new()));
    let _ = Ai::with_backends(
        vec![cuda, vulkan_fake(vec![rtx_gpu.clone()])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    )
    .start();

    // A new driver: CUDA is tried again, its self-test passes, and it is chosen.
    let newer = updated_driver(rtx_gpu);
    let status = Ai::with_backends(
        vec![cuda_fake(vec![newer.clone()]), vulkan_fake(vec![newer])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    )
    .start();
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert_eq!(choice(&status, "cuda").unusable, None);
    // The remembered failure itself is gone from the settings file, not merely ignored.
    let saved: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join("ai-settings.json")).unwrap(),
    )
    .unwrap();
    assert!(saved.get("selfTestFailures").is_none(), "{saved}");
}

#[test]
fn the_budget_uses_the_free_memory_the_chosen_backend_measures() {
    let dir = TempDir::new().unwrap();
    // Vulkan sees 7131 MiB free; CUDA measures 6000 MiB free on the same GPU. The budget is half of CUDA's.
    let mut cuda_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    cuda_gpu.free_bytes = 6000 * MIB;
    let ai = Ai::with_backends(
        vec![
            cuda_fake(vec![cuda_gpu]),
            vulkan_fake(vec![vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID)]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(status.backend.as_deref(), Some("cuda"));
    assert_eq!(status.budget_bytes, Some(3000 * MIB));
}

#[test]
fn the_install_names_the_backend_the_gpu_runs_on() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let ai = Ai::with_backends(
        vec![
            cuda_fake(vec![rtx_gpu.clone()]),
            vulkan_fake(vec![rtx_gpu.clone()]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let install = ai.install_choice().unwrap();
    assert_eq!(install.backend, "cuda");
    assert_eq!(install.gpu.key, rtx_gpu.key);
}

#[test]
fn the_hidden_developer_setting_forces_a_backend_even_when_cuda_is_usable() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("ai-settings.json"),
        r#"{"backendOverride": "vulkan"}"#,
    )
    .unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let ai = Ai::with_backends(
        vec![cuda_fake(vec![rtx_gpu.clone()]), vulkan_fake(vec![rtx_gpu])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    assert!(!choice(&status, "cuda").chosen);
    assert_eq!(
        choice(&status, "cuda").unusable,
        Some(Unusable::Overridden {
            backend: "vulkan".into()
        })
    );
}

#[test]
fn a_forced_backend_that_refuses_the_gpu_is_unavailable_and_is_not_replaced() {
    let dir = TempDir::new().unwrap();
    std::fs::write(
        dir.path().join("ai-settings.json"),
        r#"{"backendOverride": "cuda"}"#,
    )
    .unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.set_unusable(&rtx_gpu.key, Unusable::LibraryMissing);
    let ai = Ai::with_backends(
        vec![cuda, vulkan_fake(vec![rtx_gpu])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Unavailable);
    assert_eq!(status.backend, None);
    assert_eq!(
        choice(&status, "cuda").unusable,
        Some(Unusable::LibraryMissing)
    );
    assert!(!choice(&status, "vulkan").chosen);
}

#[test]
fn cuda_matches_the_gpu_by_uuid_when_there_is_no_luid() {
    let dir = TempDir::new().unwrap();
    let uuid = "0c1d2e3f-4a5b-6c7d-8e9f-a0b1c2d3e4f5";
    let mut rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    rtx_gpu.luid = None;
    rtx_gpu.uuid = Some(uuid.to_string());
    let cuda = cuda_sidecar(
        &dir,
        Some("13.6"),
        vec![
            CudaDevice {
                ordinal: 0,
                name: "Other".into(),
                luid: None,
                uuid: Some("ffffffff-0000-0000-0000-000000000000".into()),
            },
            CudaDevice {
                ordinal: 1,
                name: "RTX".into(),
                luid: None,
                uuid: Some(uuid.into()),
            },
        ],
    );
    let ai = Ai::with_backends(
        vec![cuda, vulkan_fake(vec![rtx_gpu])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert!(choice(&status, "cuda").chosen);
    assert_eq!(choice(&status, "cuda").device_index, Some(1));
}

#[test]
fn when_every_backend_refuses_the_gpu_ai_is_unavailable_with_each_reason() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.set_unusable(&rtx_gpu.key, Unusable::LibraryMissing);
    let vulkan = vulkan_fake(vec![rtx_gpu.clone()]);
    vulkan.set_unusable(&rtx_gpu.key, Unusable::NotListed);
    let ai = Ai::with_backends(
        vec![cuda, vulkan],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Unavailable);
    assert_eq!(
        status.unavailable,
        Some(inference::Unavailable::NoUsableBackend {
            device: rtx_gpu.name.clone()
        })
    );
    assert_eq!(
        choice(&status, "cuda").unusable,
        Some(Unusable::LibraryMissing)
    );
    assert_eq!(
        choice(&status, "vulkan").unusable,
        Some(Unusable::NotListed)
    );
}

#[test]
fn the_cuda_probe_reads_the_free_memory_of_the_device_by_its_cuda_ordinal() {
    let driver = FakeCudaDriver::new(
        Some("13.6"),
        vec![
            cuda_device(0, "Other", OTHER_LUID),
            cuda_device(1, "RTX", RTX_LUID),
        ],
    )
    .with_free_memory(vec![(0, 2 * 1024 * MIB), (1, 7 * 1024 * MIB)]);
    let probe = CudaProbe::new(Box::new(driver), CudaVersion::parse("13.5").unwrap());
    assert_eq!(probe.free_memory(1), Some(7 * 1024 * MIB));
    assert_eq!(probe.free_memory(0), Some(2 * 1024 * MIB));
    assert_eq!(probe.free_memory(5), None);
}

/// Settings in the app's file with the backend benchmark off, so only the scripted loads run (the benchmark has
/// its own tests). `extra` is more JSON members, each starting with a comma.
fn settings_with(dir: &TempDir, extra: &str) -> PathBuf {
    let path = dir.path().join("ai-settings.json");
    std::fs::write(&path, format!(r#"{{"benchmark": "off"{extra}}}"#)).unwrap();
    path
}

#[test]
fn a_load_crash_on_cuda_falls_back_to_vulkan_and_is_remembered_for_the_driver() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.push_load(FakeLoad::Crash);
    let ai = Ai::with_backends(
        vec![cuda.clone(), vulkan_fake(vec![rtx_gpu.clone()])],
        tiers_with_cuda(),
        settings_with(&dir, ""),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready, "{status:?}");
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    assert!(
        matches!(
            &choice(&status, "cuda").unusable,
            Some(Unusable::LoadFailed { detail }) if detail.contains("stopped")
        ),
        "the panel says why CUDA was skipped: {:?}",
        choice(&status, "cuda").unusable
    );
    drop(ai);

    // The next launch, same driver: CUDA is skipped without a load.
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    let status = Ai::with_backends(
        vec![cuda.clone(), vulkan_fake(vec![rtx_gpu])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    )
    .start();
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    assert!(cuda.loads().is_empty());
    assert!(
        matches!(
            &choice(&status, "cuda").unusable,
            Some(Unusable::LoadFailed { .. })
        ),
        "a crash while loading is not a self-test failure: {:?}",
        choice(&status, "cuda").unusable
    );
}

#[test]
fn a_failed_load_on_cuda_without_a_crash_falls_back_to_vulkan() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.push_load(FakeLoad::Fail("the engine refused the model".into()));
    let ai = Ai::with_backends(
        vec![cuda, vulkan_fake(vec![rtx_gpu])],
        tiers_with_cuda(),
        settings_with(&dir, ""),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready, "{status:?}");
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    assert!(
        matches!(
            &choice(&status, "cuda").unusable,
            Some(Unusable::LoadFailed { detail }) if detail.contains("refused the model")
        ),
        "a failed load is not a self-test failure: {:?}",
        choice(&status, "cuda").unusable
    );
}

#[test]
fn a_crash_fallback_is_forgotten_when_the_driver_changes() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.push_load(FakeLoad::Crash);
    let first = Ai::with_backends(
        vec![cuda, vulkan_fake(vec![rtx_gpu.clone()])],
        tiers_with_cuda(),
        settings_with(&dir, ""),
    )
    .start();
    assert_eq!(first.state, AiState::Ready, "{first:?}");
    assert_eq!(first.backend.as_deref(), Some("vulkan"));

    let newer = updated_driver(rtx_gpu);
    let status = Ai::with_backends(
        vec![cuda_fake(vec![newer.clone()]), vulkan_fake(vec![newer])],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    )
    .start();
    assert_eq!(status.backend.as_deref(), Some("cuda"));
}

#[test]
fn a_forced_backend_that_crashes_on_load_is_not_replaced() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    cuda.push_load(FakeLoad::Crash);
    let vulkan = vulkan_fake(vec![rtx_gpu]);
    let ai = Ai::with_backends(
        vec![cuda, vulkan.clone()],
        tiers_with_cuda(),
        settings_with(&dir, r#", "backendOverride": "cuda""#),
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Unavailable);
    assert_eq!(status.backend, None);
    assert!(
        vulkan.loads().is_empty(),
        "a forced backend never falls back"
    );
}

#[test]
fn cuda_crashes_do_not_mark_the_gpu_failed_for_vulkan() {
    let dir = TempDir::new().unwrap();
    let rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    // CUDA has crashed twice on this GPU; its count is kept by backend and GPU.
    let settings = settings_with(
        &dir,
        &format!(r#", "loadAttempts": {{"cuda/{}": 2}}"#, rtx_gpu.key),
    );
    let cuda = cuda_fake(vec![rtx_gpu.clone()]);
    let ai = Ai::with_backends(
        vec![cuda.clone(), vulkan_fake(vec![rtx_gpu])],
        tiers_with_cuda(),
        settings,
    );
    let status = ai.start();
    assert_eq!(status.state, AiState::Ready, "{status:?}");
    assert_eq!(status.backend.as_deref(), Some("vulkan"));
    assert!(cuda.loads().is_empty(), "CUDA is not tried again");
    assert!(!ai.picker()[0].failed, "the GPU is not marked failed");
}

#[test]
fn a_vulkan_uuid_is_kept_in_memory_and_never_serialised() {
    let uuid = "0c1d2e3f-4a5b-6c7d-8e9f-a0b1c2d3e4f5";
    let mut rtx_gpu = vulkan_gpu(0, "RTX", NVIDIA, RTX_LUID);
    rtx_gpu.uuid = Some(uuid.to_string());
    let logged = serde_json::to_string(&serde_json::json!({ "devices": [&rtx_gpu] })).unwrap();
    assert!(!logged.contains("uuid"), "{logged}");
    assert!(!logged.contains(uuid), "{logged}");
    assert_eq!(
        rtx_gpu.uuid.as_deref(),
        Some(uuid),
        "CUDA still matches by it"
    );
}

// Ticket 25: CUDA's free memory and load measurement come from NVML, matched by UUID.

const UUID_RTX: &str = "830a5e29-9c69-61f9-9b66-9e25ded113da";
const UUID_OTHER: &str = "11111111-2222-3333-4444-555555555555";

/// An NVML reading of the 8151 MiB RTX with this much free.
fn nvml_memory(free_mib: u64) -> DeviceMemory {
    let total = 8151 * MIB;
    let free = free_mib * MIB;
    DeviceMemory {
        total,
        free,
        used: total - free,
    }
}

fn cuda_device_with_uuid(ordinal: u32, name: &str, luid: &str, uuid: &str) -> CudaDevice {
    CudaDevice {
        ordinal,
        name: name.to_string(),
        luid: Some(luid.to_string()),
        uuid: Some(uuid.to_string()),
    }
}

/// The RTX as Vulkan lists it, with its UUID. Vulkan's free memory is 7131 MiB.
fn vulkan_rtx(index: u32, uuid: &str) -> Gpu {
    let mut gpu = vulkan_gpu(index, "RTX", NVIDIA, RTX_LUID);
    gpu.uuid = Some(uuid.to_string());
    gpu
}

/// The CUDA sidecar over a fake driver library, with NVML when `nvml` is given (ticket 25).
fn cuda_sidecar_with_nvml(
    dir: &TempDir,
    devices: Vec<CudaDevice>,
    nvml: Option<FakeNvml>,
) -> Arc<dyn Backend> {
    let spec = tiers_with_cuda().backend("cuda").unwrap().clone();
    let driver = FakeCudaDriver::new(Some("13.6"), devices);
    Arc::new(
        SidecarBackend::with_cuda_memory(
            ModelFolder::resolve(dir.path(), None),
            dir.path().join("ai-checksums.json"),
            &spec,
            Box::new(driver),
            nvml.map(|n| Box::new(n) as Box<dyn Nvml>),
        )
        .unwrap(),
    )
}

#[test]
fn the_cuda_budget_takes_its_free_memory_from_nvml_matched_by_uuid() {
    let dir = TempDir::new().unwrap();
    // The RTX is CUDA ordinal 1. NVML's figures are keyed by UUID, so the other device's figure must not be read.
    let nvml = FakeNvml::new(vec![
        (UUID_OTHER, nvml_memory(1000)),
        (UUID_RTX, nvml_memory(5000)),
    ]);
    let backend = cuda_sidecar_with_nvml(
        &dir,
        vec![
            cuda_device_with_uuid(0, "Other", OTHER_LUID, UUID_OTHER),
            cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX),
        ],
        Some(nvml),
    );
    let gpu = vulkan_rtx(1, UUID_RTX);
    let placement = backend.usable(&gpu).unwrap();
    assert_eq!(placement.device_index, 1);
    assert_eq!(placement.gpu.free_bytes, 5000 * MIB);
    assert!(placement.gpu.free_measured);
    assert_eq!(backend.memory_source(&gpu), Some(MemorySource::Nvml));
}

#[test]
fn without_nvml_the_cuda_budget_keeps_vulkans_free_memory_and_says_so() {
    let dir = TempDir::new().unwrap();
    let backend = cuda_sidecar_with_nvml(
        &dir,
        vec![cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX)],
        None,
    );
    let gpu = vulkan_rtx(1, UUID_RTX);
    let placement = backend.usable(&gpu).unwrap();
    assert_eq!(placement.gpu.free_bytes, 7131 * MIB);
    assert_eq!(backend.memory_source(&gpu), Some(MemorySource::Unavailable));
}

#[test]
fn nvml_that_does_not_list_the_cuda_device_leaves_vulkans_figure_and_says_so() {
    let dir = TempDir::new().unwrap();
    let nvml = FakeNvml::new(vec![(UUID_OTHER, nvml_memory(1000))]);
    let backend = cuda_sidecar_with_nvml(
        &dir,
        vec![cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX)],
        Some(nvml),
    );
    let gpu = vulkan_rtx(1, UUID_RTX);
    let placement = backend.usable(&gpu).unwrap();
    assert_eq!(placement.gpu.free_bytes, 7131 * MIB);
    assert_eq!(backend.memory_source(&gpu), Some(MemorySource::Unavailable));
}

#[test]
fn a_cuda_load_is_measured_as_the_drop_in_nvml_free_memory() {
    let nvml = FakeNvml::new(vec![(UUID_RTX, nvml_memory(7000))]);
    // cuMemGetInfo's figure stays at 7000 MiB around the load, as the ticket 10 measurement showed.
    let driver = FakeCudaDriver::new(
        Some("13.6"),
        vec![cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX)],
    )
    .with_free_memory(vec![(1, 7000 * MIB)]);
    let probe = CudaProbe::with_nvml(
        Box::new(driver),
        CudaVersion::parse("13.5").unwrap(),
        Some(Box::new(nvml.clone())),
    );
    let before = probe.free_memory(1).unwrap();
    // The load takes 3000 MiB; NVML sees it.
    nvml.set_free(UUID_RTX, 4000 * MIB);
    let after = probe.free_memory(1).unwrap();
    assert_eq!(before.saturating_sub(after), 3000 * MIB);
}

#[test]
fn without_nvml_the_cuda_probe_reads_the_driver_as_before() {
    let driver = FakeCudaDriver::new(
        Some("13.6"),
        vec![cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX)],
    )
    .with_free_memory(vec![(1, 2000 * MIB)]);
    let probe = CudaProbe::with_nvml(Box::new(driver), CudaVersion::parse("13.5").unwrap(), None);
    assert_eq!(probe.free_memory(1), Some(2000 * MIB));
}

#[test]
fn the_ai_status_names_when_cuda_memory_is_not_from_nvml() {
    let dir = TempDir::new().unwrap();
    let ai = Ai::with_backends(
        vec![
            cuda_sidecar_with_nvml(
                &dir,
                vec![cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX)],
                None,
            ),
            vulkan_fake(vec![vulkan_rtx(1, UUID_RTX)]),
        ],
        tiers_with_cuda(),
        dir.path().join("ai-settings.json"),
    );
    let status = ai.start();
    assert_eq!(
        choice(&status, "cuda").memory_source,
        Some(MemorySource::Unavailable)
    );
    assert_eq!(choice(&status, "vulkan").memory_source, None);
}

// Ticket 31: the device's memory in use, from NVML, matched to the CUDA device by UUID.

#[test]
fn the_cuda_memory_in_use_is_nvmls_for_the_device_matched_by_uuid() {
    let dir = TempDir::new().unwrap();
    let nvml = FakeNvml::new(vec![
        (UUID_OTHER, nvml_memory(1000)),
        (UUID_RTX, nvml_memory(5000)),
    ]);
    let backend = cuda_sidecar_with_nvml(
        &dir,
        vec![
            cuda_device_with_uuid(0, "Other", OTHER_LUID, UUID_OTHER),
            cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX),
        ],
        Some(nvml),
    );
    let gpu = vulkan_rtx(1, UUID_RTX);
    // 8151 MiB in all, 5000 MiB free, so 3151 MiB in use (the RTX's figures, not the other device's).
    assert_eq!(
        backend.memory_use(&gpu),
        Some(MemoryUse {
            total: 8151 * MIB,
            used: 3151 * MIB,
        })
    );
}

#[test]
fn without_nvml_there_is_no_memory_in_use_to_report() {
    let dir = TempDir::new().unwrap();
    let backend = cuda_sidecar_with_nvml(
        &dir,
        vec![cuda_device_with_uuid(1, "RTX", RTX_LUID, UUID_RTX)],
        None,
    );
    assert_eq!(backend.memory_use(&vulkan_rtx(1, UUID_RTX)), None);
}
