//! The whole delivery as the app runs it, against a local fake release server: the supervisor picks the GPU
//! and the tier by the 50% budget rule, only that tier's files are fetched, and the next plan is empty.
mod support;

use std::sync::Arc;
use std::time::Duration;

use inference::{Ai, Cancel, FakeBackend, ModelFolder};
use model_delivery::{plan_delivery, Downloader};
use support::{Fixture, MIB};

fn run(free_mib: u64) -> (Vec<String>, Vec<String>) {
    let f = Fixture::new();
    let server = f.server();
    let dir = tempfile::tempdir().unwrap();
    let devices = vec![
        FakeBackend::gpu(0, "Intel UHD", 2048 * MIB, 3000 * MIB, true),
        FakeBackend::gpu(1, "Discrete GPU", 8192 * MIB, free_mib * MIB, false),
    ];
    let ai = Ai::new(
        Arc::new(FakeBackend::new(devices)),
        f.tiers(),
        dir.path().join("ai-settings.json"),
    );
    let (gpu, tier) = ai.tier_to_install().expect("a tier fits");
    assert_eq!(
        gpu.name, "Discrete GPU",
        "a discrete GPU that fits comes first"
    );

    let folder = ModelFolder::new(dir.path().join("ai"));
    let cache = dir.path().join("ai-checksums.json");
    let manifest = f.manifest(&server.base_url);
    let plan = plan_delivery(&manifest, &tier, "vulkan", &folder, &cache);
    Downloader::new(server.base_url.clone(), folder.clone(), cache.clone())
        .retry_wait(Duration::from_millis(5))
        .fetch(&plan, &mut |_| {}, &Cancel::new())
        .unwrap();
    assert!(plan_delivery(&manifest, &tier, "vulkan", &folder, &cache).is_empty());

    let mut installed: Vec<String> = std::fs::read_dir(folder.root().join("models"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    installed.sort();
    let mut fetched: Vec<String> = server
        .requests()
        .into_iter()
        .map(|r| r.path.trim_start_matches("/releases/").to_string())
        .collect();
    fetched.sort();
    fetched.dedup();
    (installed, fetched)
}

#[test]
fn a_gpu_with_room_for_the_large_tier_downloads_only_the_large_tier() {
    // 1400 MiB free: a 700 MiB budget holds large (600 MiB).
    let (installed, fetched) = run(1400);
    assert_eq!(installed, ["embed.gguf", "gen-large.gguf"]);
    assert!(fetched.iter().all(|name| !name.starts_with("gen-small")));
}

#[test]
fn a_gpu_with_less_free_memory_downloads_only_the_small_tier() {
    // 1000 MiB free: a 500 MiB budget holds small (400 MiB) but not large.
    let (installed, fetched) = run(1000);
    assert_eq!(installed, ["embed.gguf", "gen-small.gguf"]);
    assert!(fetched.iter().all(|name| !name.starts_with("gen-large")));
}
