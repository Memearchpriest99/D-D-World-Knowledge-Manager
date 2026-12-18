//! What a download leaves in the log (ADR 0021): the plan, retries and resumes, each installed file, and a
//! failure with its reason, so a diagnostic bundle explains a download that stopped.
mod support;

use std::time::Duration;

use diagnostics::{install_global, LogConfig, Logger};
use inference::{Cancel, ModelFolder};
use model_delivery::{plan_delivery, Downloader};
use serde_json::Value;
use support::{Fault, Fixture};

fn lines(logger: &Logger) -> Vec<Value> {
    std::fs::read_to_string(logger.current_path())
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

// One test: the log is process-wide.
#[test]
fn downloads_log_their_steps_and_failures() {
    let logs = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(logs.path())).unwrap();
    install_global(logger.clone());

    let f = Fixture::new();
    let server = f.server();
    let dir = tempfile::tempdir().unwrap();
    let folder = ModelFolder::new(dir.path().join("ai"));
    let cache = dir.path().join("c.json");
    let tiers = f.tiers();
    let manifest = f.manifest(&server.base_url);
    let downloader = Downloader::new(server.base_url.clone(), folder.clone(), cache.clone())
        .retry_wait(Duration::from_millis(5));

    server.fault("gen-small.gguf.part2", Fault::DropAfter(10_000));
    server.fault("embed.gguf.part1", Fault::Status(404));
    let plan = plan_delivery(
        &manifest,
        &tiers.backend("vulkan").unwrap().tiers[0],
        "vulkan",
        &folder,
        &cache,
    );
    downloader
        .fetch(&plan, &mut |_| {}, &Cancel::new())
        .unwrap_err();

    let all = lines(&logger);
    let event = |name: &str| -> Vec<&Value> { all.iter().filter(|l| l["event"] == name).collect() };
    let start = event("model_download_start");
    assert_eq!(start.len(), 1);
    assert_eq!(start[0]["tier"], "small");
    assert_eq!(start[0]["total_bytes"], plan.total_bytes);
    assert!(!event("model_part_retry").is_empty());
    assert_eq!(event("model_part_resume")[0]["from_bytes"], 10_000);
    assert!(event("model_file_installed")
        .iter()
        .any(|l| l["path"] == "models/gen-small.gguf"));
    let failed = event("model_download_failed");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["error"], "Http");
    assert_eq!(failed[0]["level"], "error");
}
