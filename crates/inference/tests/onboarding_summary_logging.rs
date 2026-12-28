//! What listing, opening and deleting a saved onboarding summary leave in the log (ADR 0021, 0023): ids, counts
//! and lengths, never the summary, a title of a Node or the mode's words. One test: the log is process-wide.
use diagnostics::{install_global, LogConfig, Logger};
use inference::{delete_onboarding_summary, list_onboarding_summaries, open_onboarding_summary};
use serde_json::{json, Value};
use world_engine::{
    create_node, create_world, save_conversation, ConversationKind, ConversationRecord,
};

const SUMMARY: &str = "Velvet Crown lies under Stonemere Abbey.";

#[test]
fn onboarding_summaries_are_logged_without_their_text() {
    let logs = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(logs.path())).unwrap();
    install_global(logger.clone());
    let dir = tempfile::tempdir().unwrap();
    let world = dir.path().join("w.world");
    create_world(&world, "W").unwrap();
    let abbey = create_node(&world, "Stonemere Abbey").unwrap().id;
    let saved = save_conversation(
        &world,
        None,
        &ConversationRecord {
            kind: ConversationKind::OnboardingSummary,
            title: "Gloamwise onboarding".into(),
            turns: 0,
            read_secrets: false,
            body: json!({
                "mode": "gloamwise",
                "modeName": "Gloamwise",
                "text": SUMMARY,
                "nodes": [{ "id": abbey, "title": "Stonemere Abbey" }],
            })
            .to_string(),
        },
    )
    .unwrap();

    list_onboarding_summaries(&world).unwrap();
    open_onboarding_summary(&world, &saved.id).unwrap();
    delete_onboarding_summary(&world, &saved.id).unwrap();

    let text = std::fs::read_to_string(logger.current_path()).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    let event = |name: &str| {
        lines
            .iter()
            .find(|l| l["event"] == name)
            .unwrap_or_else(|| panic!("no {name} line"))
    };
    let opened = event("onboarding_summary_opened");
    assert_eq!(opened["id"], saved.id.as_str());
    assert_eq!(opened["nodes"], 1);
    assert_eq!(opened["chars"], SUMMARY.chars().count());
    let deleted = event("onboarding_summary_deleted");
    assert_eq!(deleted["id"], saved.id.as_str());
    assert_eq!(deleted["ok"], true);
    for lore in ["Velvet Crown", "Stonemere", "Abbey", "loamwise"] {
        assert!(!text.contains(lore), "the log holds {lore:?}");
    }
}
