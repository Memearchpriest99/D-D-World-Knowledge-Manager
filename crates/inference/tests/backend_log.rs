//! The log names the backend that runs (ticket 09). The supervisor used to log the first backend in
//! preference order before it chose one, so a forced Vulkan run logged CUDA. Its own process, because the
//! logger is process-wide.
mod support;

use std::sync::Arc;

use diagnostics::{install_global, LogConfig, Logger};
use inference::{Ai, Backend, FakeBackend};
use serde_json::Value;
use support::{rtx, tiers};

#[test]
fn the_backend_event_names_the_backend_that_runs_not_the_first_in_preference_order() {
    let logs = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(logs.path())).unwrap();
    install_global(logger.clone());

    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("ai-settings.json");
    std::fs::write(&settings, r#"{"backendOverride":"vulkan"}"#).unwrap();
    let devices = vec![rtx(7131)];
    let backends: Vec<Arc<dyn Backend>> = vec![
        Arc::new(FakeBackend::with_id("cuda", devices.clone())),
        Arc::new(FakeBackend::new(devices)),
    ];
    let ai = Ai::with_backends(backends, tiers(), settings);
    let status = ai.start();
    assert_eq!(status.backend.as_deref(), Some("vulkan"));

    let events: Vec<Value> = std::fs::read_to_string(logger.current_path())
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let named: Vec<&str> = events
        .iter()
        .filter(|l| l["event"] == "ai_backend")
        .filter_map(|l| l["backend"].as_str())
        .collect();
    assert_eq!(named, ["vulkan"]);
}
