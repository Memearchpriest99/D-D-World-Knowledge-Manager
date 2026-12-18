//! The default content rule (ADR 0021): a known Node's text never reaches the log.
use std::fs;
use std::time::Duration;

use diagnostics::{ai_text, log_command, log_ui, CommandFailure, LogConfig, Logger, UiEntry};
use serde_json::json;
use tempfile::tempdir;
use world_engine::{create_edge, create_node, create_world, set_node_text, TextField};

const TITLE: &str = "Velmora the Ashen Queen";
const SECRET: &str = "She poisoned the river at Dunmere";

#[test]
fn a_known_nodes_text_never_appears_in_the_default_log() {
    let dir = tempdir().unwrap();
    let world = dir.path().join("lore.world");
    create_world(&world, "Lore").unwrap();
    let queen = create_node(&world, TITLE).unwrap().id;
    let crypt = create_node(&world, "Crypt").unwrap().id;
    set_node_text(&world, queen, TextField::Secrets, SECRET, None).unwrap();
    create_edge(&world, queen, crypt, "located in", true).unwrap();
    // The reverse containment Edge closes a loop: the engine's message names both Nodes.
    let error = create_edge(&world, crypt, queen, "located in", true).unwrap_err();
    assert!(
        error.to_string().contains(TITLE),
        "the engine message quotes the title"
    );

    let logs = dir.path().join("logs");
    let logger = Logger::open(LogConfig::new(&logs)).unwrap();
    let failure = CommandFailure {
        kind: error.kind().to_string(),
        detail: error.diagnostic_detail(),
    };
    log_command(
        &logger,
        "create_edge",
        Duration::from_millis(4),
        Some(&failure),
    );

    // The UI sends lore as field values and as a rejected engine message: both are summarised.
    let action: UiEntry = serde_json::from_value(json!({
        "level": "info", "event": "node.rename", "fields": { "title": TITLE, "nested": [SECRET] }
    }))
    .unwrap();
    log_ui(&logger, action);
    let rejection: UiEntry = serde_json::from_value(json!({
        "level": "error", "event": "ui.unhandled-rejection", "error": { "thrown": error.to_string() }
    }))
    .unwrap();
    log_ui(&logger, rejection);
    // A UI event name that is user text is not kept either.
    let odd: UiEntry = serde_json::from_value(json!({ "event": TITLE })).unwrap();
    log_ui(&logger, odd);
    logger.write(
        diagnostics::Level::Info,
        diagnostics::Origin::Sidecar,
        "reply",
        json!({ "text": ai_text(false, SECRET) }),
    );

    let text = fs::read_to_string(logger.current_path()).unwrap();
    assert_eq!(text.lines().count(), 5, "every event left a line:\n{text}");
    for lore in [TITLE, "Velmora", SECRET, "Dunmere", "Crypt"] {
        assert!(!text.contains(lore), "the log contains {lore:?}:\n{text}");
    }
    assert!(
        text.contains("\"error_kind\":\"ContainmentLoop\""),
        "{text}"
    );
    assert!(
        text.contains(&diagnostics::hash_text(TITLE)),
        "the title is logged as its hash"
    );
}

#[test]
fn verbose_ai_logging_keeps_ai_text_whole() {
    assert_eq!(ai_text(true, SECRET), json!(SECRET));
    assert_eq!(ai_text(false, SECRET)["len"], SECRET.chars().count());
}

#[test]
fn a_vulkan_device_uuid_is_kept_in_memory_and_never_serialised_into_the_log_or_the_bundle() {
    let uuid = "0c1d2e3f-4a5b-6c7d-8e9f-a0b1c2d3e4f5";
    let device = diagnostics::GpuDevice {
        index: 0,
        name: "NVIDIA GeForce RTX 5060 Laptop GPU".into(),
        vendor_id: 0x10DE,
        device_id: 0x2820,
        device_type: "discrete".into(),
        integrated: false,
        api_version: "1.3.0".into(),
        driver_version: "581.42".into(),
        driver_name: None,
        driver_info: None,
        heaps: Vec::new(),
        luid: Some("0x00000000_0x00013676".into()),
        uuid: Some(uuid.into()),
        adapter_usage: None,
    };
    let serialised = serde_json::to_string(&json!({ "devices": [&device] })).unwrap();
    assert!(!serialised.contains("uuid"), "{serialised}");
    assert!(!serialised.contains(uuid), "{serialised}");
    assert_eq!(
        device.uuid.as_deref(),
        Some(uuid),
        "CUDA still matches by it"
    );
}
