//! The log: one JSON line per event, origin-tagged, level-filtered and rotated.
use std::fs;
use std::time::Duration;

use diagnostics::{log_command, log_ui, CommandFailure, Level, LogConfig, Logger, Origin, UiEntry};
use serde_json::{json, Value};
use tempfile::tempdir;

fn lines(logger: &Logger) -> Vec<Value> {
    let text = fs::read_to_string(logger.current_path()).unwrap_or_default();
    text.lines()
        .map(|l| serde_json::from_str(l).expect("each line is JSON"))
        .collect()
}

#[test]
fn each_event_is_one_json_line_with_time_level_origin_and_event() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
    logger.write(
        Level::Info,
        Origin::Engine,
        "launch",
        json!({ "app_version": "0.1.0" }),
    );
    let lines = lines(&logger);
    assert_eq!(lines.len(), 1);
    let line = &lines[0];
    assert_eq!(line["level"], "info");
    assert_eq!(line["origin"], "engine");
    assert_eq!(line["event"], "launch");
    assert_eq!(line["app_version"], "0.1.0");
    assert!(line["ts"].as_str().unwrap().ends_with('Z'));
}

#[test]
fn debug_lines_are_kept_only_with_the_debug_switch_on() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
    logger.write(Level::Debug, Origin::Ui, "hidden", json!({}));
    logger.set_debug(true);
    logger.write(Level::Debug, Origin::Ui, "shown", json!({}));
    let events: Vec<_> = lines(&logger).iter().map(|l| l["event"].clone()).collect();
    assert_eq!(events, vec![json!("shown")]);
}

#[test]
fn rotation_keeps_at_most_the_configured_number_of_files() {
    let dir = tempdir().unwrap();
    let mut config = LogConfig::new(dir.path());
    config.max_bytes = 400;
    config.files = 5;
    let logger = Logger::open(config).unwrap();
    for i in 0..200 {
        logger.write(Level::Info, Origin::Engine, "tick", json!({ "i": i }));
    }
    let files = logger.log_files();
    assert_eq!(files.len(), 5, "{files:?}");
    for f in &files {
        assert!(
            fs::metadata(f).unwrap().len() <= 400,
            "{f:?} is over the limit"
        );
    }
    // The newest line is in the current file; the oldest kept file holds older lines.
    let last = lines(&logger).last().unwrap().clone();
    assert_eq!(last["i"], 199);
    assert_eq!(files.last().unwrap(), &logger.current_path());
}

#[test]
fn a_command_logs_its_name_duration_and_outcome_tagged_engine() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
    log_command(&logger, "create_node", Duration::from_millis(12), None);
    let failure = CommandFailure {
        kind: "NodeNotFound".into(),
        detail: None,
    };
    log_command(
        &logger,
        "update_node",
        Duration::from_millis(3),
        Some(&failure),
    );
    let lines = lines(&logger);
    assert_eq!(lines[0]["origin"], "engine");
    assert_eq!(lines[0]["event"], "command");
    assert_eq!(lines[0]["command"], "create_node");
    assert_eq!(lines[0]["ok"], true);
    assert!(lines[0]["ms"].as_f64().unwrap() >= 12.0);
    assert_eq!(lines[1]["ok"], false);
    assert_eq!(lines[1]["level"], "warn");
    assert_eq!(lines[1]["error_kind"], "NodeNotFound");
}

#[test]
fn a_ui_entry_is_tagged_ui_and_keeps_numbers_and_flags() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
    let entry: UiEntry = serde_json::from_value(json!({
        "level": "info",
        "event": "node.select",
        "fields": { "id": 7, "tree": false }
    }))
    .unwrap();
    log_ui(&logger, entry);
    let line = &lines(&logger)[0];
    assert_eq!(line["origin"], "ui");
    assert_eq!(line["event"], "node.select");
    assert_eq!(line["id"], 7);
    assert_eq!(line["tree"], false);
}

#[test]
fn a_ui_code_error_keeps_its_message_and_stack() {
    let dir = tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
    let entry: UiEntry = serde_json::from_value(json!({
        "level": "error",
        "event": "ui.uncaught",
        "error": { "name": "TypeError", "message": "x is undefined", "stack": "at f (main.js:1:2)" }
    }))
    .unwrap();
    log_ui(&logger, entry);
    let line = &lines(&logger)[0];
    assert_eq!(line["level"], "error");
    assert_eq!(line["error"]["name"], "TypeError");
    assert_eq!(line["error"]["message"], "x is undefined");
    assert_eq!(line["error"]["stack"], "at f (main.js:1:2)");
}
