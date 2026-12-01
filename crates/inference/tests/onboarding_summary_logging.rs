//! What generating, saving, opening and deleting an onboarding summary leave in the log (ADR 0021, 0023):
//! ids, counts and lengths, never the summary, a title of a Node or the mode's words. One test: the log is
//! process-wide.
mod support;

use diagnostics::{install_global, LogConfig, Logger};
use inference::{
    delete_onboarding_summary, list_onboarding_summaries, open_onboarding_summary,
    parse_onboarding, save_onboarding_summary, CreatedNode, OnboardingSummary, SummaryRequest,
    SUMMARY_KIND,
};
use serde_json::Value;
use support::{rtx, Rig};
use world_engine::{create_node, create_world, graph_summary};

#[test]
fn onboarding_summaries_are_logged_without_their_text() {
    let logs = tempfile::tempdir().unwrap();
    let logger = Logger::open(LogConfig::new(logs.path())).unwrap();
    install_global(logger.clone());
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake
        .set_reply(SUMMARY_KIND, "Velvet Crown lies under Stonemere Abbey.");
    let world = rig.dir.path().join("w.world");
    create_world(&world, "W").unwrap();
    let abbey = create_node(&world, "Stonemere Abbey").unwrap().id;
    let onboarding = parse_onboarding(include_str!("../../../data/onboarding/modes.json")).unwrap();

    let text = onboarding
        .summarize(
            &ai,
            &SummaryRequest {
                mode: "conversational".into(),
                stage: 0,
                summary: graph_summary(&world, Some(&[abbey])).unwrap(),
            },
        )
        .unwrap();
    let saved = save_onboarding_summary(
        &world,
        &OnboardingSummary {
            mode: "conversational".into(),
            mode_name: "Conversational".into(),
            text,
            nodes: vec![CreatedNode {
                id: abbey,
                title: "Stonemere Abbey".into(),
            }],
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
    let generated = event("onboarding_summary_generated");
    assert_eq!(generated["nodes"], 1);
    assert!(generated["chars"].is_u64());
    let saved_line = event("onboarding_summary_saved");
    assert_eq!(saved_line["nodes"], 1);
    assert!(saved_line["chars"].is_u64());
    assert_eq!(saved_line["id"], saved.id.as_str());
    event("onboarding_summary_opened");
    assert_eq!(event("onboarding_summary_deleted")["ok"], true);
    for lore in ["Velvet Crown", "Stonemere", "Abbey"] {
        assert!(!text.contains(lore), "the log holds {lore:?}");
    }
}
