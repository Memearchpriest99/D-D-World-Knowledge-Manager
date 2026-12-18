//! Opt-in: downloads the small tier from the real hosted release into an empty model folder and checks it.
//! Run with DM_REAL_DOWNLOAD=1 (about 2 GB of network). Never runs in CI.
//!
//! The first pass is cancelled part way (the same Cancel the app's Cancel button uses) and the second pass
//! resumes the parts on disk. Both passes are logged to `<work>/logs`.
//!
//! DM_REAL_DOWNLOAD_DIR=<folder> installs into that folder and keeps it, so a later check (the real sidecar,
//! `DM_WORLD_AI_DIR=<folder>`) can start from it. The folder must be absent or empty. Logs and the checksum
//! cache go to `<folder>-work`. Without it, everything lives in a temporary folder that is deleted.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use diagnostics::{install_global, LogConfig, Logger};
use inference::{Cancel, ModelFolder};
use model_delivery::{parse_asset_manifest, plan_delivery, DeliveryError, Downloader};
use world_engine::parse_model_tiers;

const TIER_FILE: &str = include_str!("../../../data/ai/model-tiers.json");
const ASSETS: &str = include_str!("../../../data/ai/model-assets.json");
/// The first pass is cancelled once this many bytes have arrived.
const CANCEL_AFTER_BYTES: u64 = 64 * 1024 * 1024;

fn staged_bytes(folder: &ModelFolder) -> u64 {
    fs::read_dir(folder.root().join("downloads"))
        .map(|entries| {
            entries
                .filter_map(|e| e.ok()?.metadata().ok().map(|m| m.len()))
                .sum()
        })
        .unwrap_or(0)
}

fn log_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn the_hosted_release_installs_the_small_tier() {
    if std::env::var("DM_REAL_DOWNLOAD").as_deref() != Ok("1") {
        eprintln!("skipped: set DM_REAL_DOWNLOAD=1 to download from the hosted release");
        return;
    }
    let tiers = parse_model_tiers(TIER_FILE).unwrap();
    let manifest = parse_asset_manifest(ASSETS, &tiers).unwrap();
    assert!(
        manifest.base_url.starts_with("https://"),
        "baseUrl is not set"
    );
    let tier = tiers.backend("vulkan").unwrap().tiers.first().unwrap();

    // Keep the temporary folder alive for the whole test when it is used.
    let _temp;
    let (root, work) = match std::env::var_os("DM_REAL_DOWNLOAD_DIR") {
        Some(dir) => {
            let root = PathBuf::from(dir);
            assert!(
                !root.exists() || fs::read_dir(&root).unwrap().next().is_none(),
                "DM_REAL_DOWNLOAD_DIR must be absent or empty: {}",
                root.display()
            );
            let work = PathBuf::from(format!("{}-work", root.display()));
            fs::create_dir_all(&work).unwrap();
            _temp = None;
            (root, work)
        }
        None => {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("ai");
            let work = temp.path().to_path_buf();
            _temp = Some(temp);
            (root, work)
        }
    };
    let logger = Logger::open(LogConfig::new(work.join("logs"))).unwrap();
    install_global(logger.clone());
    let folder = ModelFolder::new(root.clone());
    let cache = work.join("ai-checksums.json");

    let plan = plan_delivery(&manifest, tier, "vulkan", &folder, &cache);
    assert!(!plan.is_empty());
    assert!(
        plan.files.iter().any(|f| f.path.starts_with("bin/")),
        "an empty folder must plan the engine too"
    );
    eprintln!(
        "folder {} ({}): {} files, {} bytes planned",
        root.display(),
        tier.id,
        plan.files.len(),
        plan.total_bytes
    );
    for file in &plan.files {
        eprintln!("  {} {} bytes", file.path, file.size_bytes);
    }
    let downloader = Downloader::new(manifest.base_url.clone(), folder.clone(), cache.clone());

    // Pass 1: cancelled part way, as the app's Cancel button does.
    let cancel = Cancel::new();
    let stop = cancel.clone();
    let reached = std::cell::Cell::new(0u64);
    let started = Instant::now();
    let first = downloader.fetch(
        &plan,
        &mut |p| {
            reached.set(p.done_bytes);
            if p.done_bytes >= CANCEL_AFTER_BYTES {
                stop.cancel();
            }
        },
        &cancel,
    );
    eprintln!(
        "pass 1 stopped after {:?} at {} bytes: {first:?}",
        started.elapsed(),
        reached.get()
    );
    assert_eq!(first, Err(DeliveryError::Cancelled));
    // Finished files are already installed; the part being fetched stays in downloads/ for pass 2.
    let kept = staged_bytes(&folder);
    eprintln!("pass 1 kept {kept} bytes in downloads/");
    assert!(reached.get() >= CANCEL_AFTER_BYTES && reached.get() < plan.total_bytes);
    assert!(kept > 0 && kept < plan.total_bytes);

    // Pass 2: plans again, as the app does on a second Download press, resumes the parts on disk and finishes.
    let log_before = log_text(&logger.current_path()).len();
    let plan_again = plan_delivery(&manifest, tier, "vulkan", &folder, &cache);
    eprintln!(
        "pass 2 plans {} files, {} bytes",
        plan_again.files.len(),
        plan_again.total_bytes
    );
    let started = Instant::now();
    downloader
        .fetch(&plan_again, &mut |_| {}, &Cancel::new())
        .unwrap();
    eprintln!("pass 2 finished in {:?}", started.elapsed());
    assert!(plan_delivery(&manifest, tier, "vulkan", &folder, &cache).is_empty());
    assert!(folder.llama_server().is_some());

    let full_log = log_text(&logger.current_path());
    let log = &full_log[log_before..];
    assert!(
        log.contains("\"model_part_resume\""),
        "pass 2 must resume, not restart"
    );
    let installed = log.matches("\"model_file_installed\"").count();
    assert_eq!(installed, plan_again.files.len());
    eprintln!("log: {}", logger.current_path().display());
    if std::env::var_os("DM_REAL_DOWNLOAD_DIR").is_some() {
        eprintln!("kept the installed folder at {}", root.display());
    }
}
