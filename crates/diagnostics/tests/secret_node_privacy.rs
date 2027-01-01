//! The default content rule (ADR 0021) for a Node that not everyone knows (ADR 0034): neither its title nor who knows it
//! reaches the log, when the save works and when it is refused.
use std::fs;
use std::time::Duration;

use diagnostics::{log_command, log_ui, CommandFailure, LogConfig, Logger, UiEntry};
use serde_json::json;
use tempfile::tempdir;
use world_engine::{
    create_node, create_world, set_node_known_by, EngineError, KnownByContent, KnownByScope,
};

const CULT: &str = "Cult of the Drowned Bell";
const KNOWER: &str = "Silas Quint";
const MISSING: i64 = 987_654;

#[test]
fn a_secret_nodes_title_and_knowers_never_reach_the_log() {
    let dir = tempdir().unwrap();
    let world = dir.path().join("lore.world");
    create_world(&world, "Lore").unwrap();
    let cult = create_node(&world, CULT).unwrap().id;
    let silas = create_node(&world, KNOWER).unwrap().id;
    let hidden_by = |knower_ids: &[i64]| KnownByContent {
        scope: KnownByScope::Some,
        being_hidden: true,
        knower_ids: knower_ids.to_vec(),
    };
    let logger = Logger::open(LogConfig::new(dir.path().join("logs"))).unwrap();
    let log = |error: Option<&EngineError>| {
        let failure = error.map(|e| CommandFailure {
            kind: e.kind().to_string(),
            detail: e.diagnostic_detail(),
        });
        let elapsed = Duration::from_millis(4);
        log_command(&logger, "set_node_known_by", elapsed, failure.as_ref());
        // The UI logs a rejection with the engine's own message.
        if let Some(error) = error {
            let entry: UiEntry = serde_json::from_value(json!({
                "level": "error", "event": "ui.unhandled-rejection", "error": { "thrown": error.to_string() }
            }))
            .unwrap();
            log_ui(&logger, entry);
        }
    };

    let no_knower = set_node_known_by(&world, cult, hidden_by(&[])).unwrap_err();
    let unknown_knower = set_node_known_by(&world, cult, hidden_by(&[silas, MISSING])).unwrap_err();
    for error in [&no_knower, &unknown_knower] {
        let message = error.to_string();
        assert!(!message.contains("Drowned"), "{message}");
        assert!(!message.contains("Silas"), "{message}");
        log(Some(error));
    }
    set_node_known_by(&world, cult, hidden_by(&[silas])).unwrap();
    log(None);

    let text = fs::read_to_string(logger.current_path()).unwrap();
    assert_eq!(text.lines().count(), 5, "every event left a line:\n{text}");
    for leak in [CULT, "Drowned", KNOWER, "Silas", "987654"] {
        assert!(!text.contains(leak), "the log contains {leak:?}:\n{text}");
    }
    for kept in ["NoKnowers", "NodeNotFound", "set_node_known_by"] {
        assert!(text.contains(kept), "the log names {kept}:\n{text}");
    }
}
