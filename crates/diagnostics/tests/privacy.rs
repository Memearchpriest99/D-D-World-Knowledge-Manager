//! The default content rule (ADR 0021): a known Node's text never reaches the log.
use std::fs;
use std::time::Duration;

use diagnostics::{
    ai_text, log_command, log_engine_event, log_ui, CommandFailure, LogConfig, Logger, UiEntry,
};
use serde_json::json;
use tempfile::tempdir;
use world_engine::{
    checkpoint_on_open, clear_checkpoint_dir, clear_event_sink, create_edge, create_node,
    create_world, save_card, set_checkpoint_dir, set_event_sink, CardContent, KnownByContent,
    KnownByScope, SecretEntry,
};

const TITLE: &str = "Velmora the Ashen Queen";
const SECRET: &str = "She poisoned the river at Dunmere";

#[test]
fn a_known_nodes_text_never_appears_in_the_default_log() {
    let dir = tempdir().unwrap();
    let world = dir.path().join("lore.world");
    create_world(&world, "Lore").unwrap();
    let queen = create_node(&world, TITLE).unwrap().id;
    let crypt = create_node(&world, "Crypt").unwrap().id;
    save_card(
        &world,
        queen,
        CardContent {
            title: TITLE.into(),
            secrets: vec![SecretEntry {
                id: None,
                text: SECRET.into(),
                known_by: KnownByContent {
                    scope: KnownByScope::Nobody,
                    being_hidden: false,
                    knower_ids: vec![],
                },
            }],
            ..Default::default()
        },
        None,
    )
    .unwrap();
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

#[test]
fn engine_events_keep_short_ids_and_summarise_their_text_and_paths() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path().join("logs"))).unwrap();
    let path = "C:/Worlds/Ashen/Velmora the Ashen Queen.world";
    log_engine_event(
        &logger,
        "checkpoint.before_write_failed",
        &["0c1d2e3f-4a5b".to_string()],
        &format!("checkpoint before write failed for {path}: {TITLE}"),
        true,
        Some("read_only"),
    );
    let text = fs::read_to_string(logger.current_path()).unwrap();
    for leak in [path, "Velmora", "Ashen", TITLE, "C:/Worlds"] {
        assert!(!text.contains(leak), "the log contains {leak:?}:\n{text}");
    }
    assert!(text.contains("\"level\":\"warn\""), "{text}");
    assert!(
        text.contains("\"0c1d2e3f\""),
        "the id is cut to 8 characters: {text}"
    );
    assert!(text.contains(&diagnostics::hash_text(&format!(
        "checkpoint before write failed for {path}: {TITLE}"
    ))));
}

#[test]
fn failure_events_log_a_reason_code_and_no_os_text_or_path() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path().join("logs"))).unwrap();
    let path = "C:/Worlds/Ashen/Velmora the Ashen Queen.world";
    let os_text = "Access is denied. (os error 5)";
    log_engine_event(
        &logger,
        "checkpoint.owner_not_recorded",
        &[],
        &format!("checkpoint: could not record the World's owner: {os_text} ({path})"),
        true,
        Some("read_only"),
    );
    // A reason that is not a code identifier is text, so it is not kept.
    log_engine_event(
        &logger,
        "checkpoint.prune_failed",
        &[],
        "checkpoint: could not prune",
        true,
        Some(path),
    );
    let text = fs::read_to_string(logger.current_path()).unwrap();
    assert!(
        text.contains("\"reason\":\"read_only\""),
        "the code is logged: {text}"
    );
    for leak in [path, "Velmora", "Access is denied", "os error", "C:/Worlds"] {
        assert!(!text.contains(leak), "the log contains {leak:?}:\n{text}");
    }
    assert_eq!(text.lines().count(), 2, "{text}");
}

#[test]
fn a_copied_worlds_identity_change_reaches_the_log_with_8_character_ids_and_no_paths() {
    let root = tempdir().unwrap();
    set_checkpoint_dir(&root.path().join("checkpoints"));
    let logger = Logger::open(LogConfig::new(root.path().join("logs"))).unwrap();
    let sink_logger = logger.clone();
    set_event_sink(Box::new(move |e| {
        log_engine_event(
            &sink_logger,
            e.event,
            &e.ids,
            &e.text,
            e.failure,
            e.reason.map(|r| r.as_str()),
        )
    }));

    let original = root.path().join("Velmora the Ashen Queen.world");
    create_world(&original, TITLE).unwrap();
    create_node(&original, "Crypt").unwrap();
    checkpoint_on_open(&original);
    let copy = root.path().join("Velmora copy.world");
    fs::copy(&original, &copy).unwrap();
    checkpoint_on_open(&copy);

    clear_event_sink();
    clear_checkpoint_dir();
    let text = fs::read_to_string(logger.current_path()).unwrap();
    let identity: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .filter(|v| v["event"] == "checkpoint.identity_copy")
        .collect();
    assert_eq!(identity.len(), 1, "{text}");
    let ids = identity[0]["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 2, "{text}");
    for id in ids {
        assert_eq!(id.as_str().unwrap().chars().count(), 8, "{text}");
    }
    for leak in [
        "Velmora",
        TITLE,
        "Crypt",
        root.path().file_name().unwrap().to_str().unwrap(),
    ] {
        assert!(!text.contains(leak), "the log contains {leak:?}:\n{text}");
    }
}
