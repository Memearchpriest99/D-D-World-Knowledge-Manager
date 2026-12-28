//! The default content rule (ADR 0021) for secrets saved as a list (ADR 0034): neither a secret's text nor who knows it
//! reaches the log, when the save works and when it fails.
use std::fs;
use std::time::Duration;

use diagnostics::{log_command, log_ui, CommandFailure, LogConfig, Logger, UiEntry};
use serde_json::json;
use tempfile::tempdir;
use world_engine::{
    create_node, create_world, delete_node, update_node, EngineError, NodeContent, SecretContent,
};

const SECRET: &str = "She poisoned the river at Dunmere";
const KNOWER: &str = "Silas Quint";
const MISSING: i64 = 987_654;

#[test]
fn secret_text_and_knowers_never_reach_the_log() {
    let dir = tempdir().unwrap();
    let world = dir.path().join("lore.world");
    create_world(&world, "Lore").unwrap();
    let queen = create_node(&world, "Velmora").unwrap().id;
    let silas = create_node(&world, KNOWER).unwrap().id;
    let save = |id: Option<i64>, knower_ids: Vec<i64>| {
        let secret = SecretContent {
            id,
            text: SECRET.into(),
            knower_ids,
        };
        let content = NodeContent {
            title: "Velmora".into(),
            secret_list: Some(vec![secret]),
            ..Default::default()
        };
        update_node(&world, queen, content, None)
    };
    let logger = Logger::open(LogConfig::new(dir.path().join("logs"))).unwrap();
    let log = |command: &str, error: Option<&EngineError>| {
        let failure = error.map(|e| CommandFailure {
            kind: e.kind().to_string(),
            detail: e.diagnostic_detail(),
        });
        let elapsed = Duration::from_millis(4);
        log_command(&logger, command, elapsed, failure.as_ref());
        // The UI logs a rejection with the engine's own message.
        if let Some(error) = error {
            let entry: UiEntry = serde_json::from_value(json!({
                "level": "error", "event": "ui.unhandled-rejection", "error": { "thrown": error.to_string() }
            }))
            .unwrap();
            log_ui(&logger, entry);
        }
    };

    let unknown_secret = save(Some(MISSING), vec![silas]).unwrap_err();
    let unknown_knower = save(None, vec![silas, MISSING]).unwrap_err();
    for error in [&unknown_secret, &unknown_knower] {
        let message = error.to_string();
        assert!(!message.contains("Dunmere"), "{message}");
        assert!(!message.contains(KNOWER), "{message}");
        log("update_node", Some(error));
    }
    save(None, vec![silas]).unwrap();
    log("update_node", None);
    delete_node(&world, silas).unwrap();
    log("node_known_by_count", None);

    let text = fs::read_to_string(logger.current_path()).unwrap();
    assert_eq!(text.lines().count(), 6, "every event left a line:\n{text}");
    for leak in [SECRET, "Dunmere", KNOWER, "Silas", "Velmora", "987654"] {
        assert!(!text.contains(leak), "the log contains {leak:?}:\n{text}");
    }
    for kept in ["SecretNotFound", "NodeNotFound", "node_known_by_count"] {
        assert!(text.contains(kept), "the log names {kept}:\n{text}");
    }
}
