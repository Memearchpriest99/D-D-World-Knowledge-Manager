//! Onboarding summaries (ADR 0023, onboarding section) over the fake backend: when an onboarding
//! conversation ends, the model writes a short summary of what was accepted, from the accepted Nodes alone
//! (never the chat, never DM Secrets). Generating writes nothing; the summary the DM approved is saved in the
//! World as an onboarding summary, listed, reopened and deleted apart from the assistant's chats.
mod support;

use std::path::Path;

use inference::{
    delete_onboarding_summary, list_onboarding_summaries, open_onboarding_summary,
    parse_onboarding, save_onboarding_summary, AiState, CreatedNode, Onboarding, OnboardingError,
    OnboardingSummary, ProposeError, SummaryRequest, SUMMARY_KIND,
};
use support::{rtx, Rig};
use world_engine::{
    checkpoint_on_open, create_node, create_world, graph_summary, list_conversations,
    save_conversation, set_checkpoint_dir, world_revision, ConversationKind, ConversationRecord,
    EngineError,
};

fn data() -> Onboarding {
    parse_onboarding(include_str!("../../../data/onboarding/modes.json"))
        .expect("onboarding data file")
}

fn record() -> OnboardingSummary {
    OnboardingSummary {
        mode: "conversational".into(),
        mode_name: "Conversational".into(),
        text: "Harasia is a port city ruled by Lady Veyl.".into(),
        nodes: vec![CreatedNode {
            id: 1,
            title: "Harasia".into(),
        }],
    }
}

#[test]
fn the_data_file_has_a_summary_prompt() {
    assert!(!data().summary_prompt.trim().is_empty());
}

#[test]
fn the_model_summarises_only_the_accepted_nodes_and_nothing_is_written() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake.set_reply(
        SUMMARY_KIND,
        "  We set up Harasia, a port city of glass towers.  ",
    );
    let path = rig.dir.path().join("New.world");
    create_world(&path, "New").unwrap();
    let harasia = create_node(&path, "Harasia").unwrap().id;
    create_node(&path, "Not from onboarding").unwrap();
    let revision = world_revision(&path).unwrap();

    let text = data()
        .summarize(
            &ai,
            &SummaryRequest {
                mode: "conversational".into(),
                stage: 0,
                summary: graph_summary(&path, Some(&[harasia])).unwrap(),
            },
        )
        .unwrap();

    assert_eq!(text, "We set up Harasia, a port city of glass towers.");
    assert_eq!(world_revision(&path).unwrap(), revision);
    let request = rig.fake.requests().pop().unwrap();
    assert_eq!(request.kind, SUMMARY_KIND);
    assert!(request.json_schema.is_none(), "a summary is plain text");
    let prompt: String = request.messages.iter().map(|m| m.content.clone()).collect();
    assert!(prompt.contains("Harasia"));
    assert!(prompt.contains("Conversational"));
    assert!(
        !prompt.contains("Not from onboarding"),
        "only the Nodes onboarding created are summarised"
    );
}

#[test]
fn a_staged_mode_names_the_stages_it_covered() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake.set_reply(SUMMARY_KIND, "Done.");
    let onboarding = data();
    let mode = onboarding.mode("top-down").unwrap().clone();

    onboarding
        .summarize(
            &ai,
            &SummaryRequest {
                mode: mode.id.clone(),
                stage: 1,
                summary: Default::default(),
            },
        )
        .unwrap();

    let prompt: String = rig
        .fake
        .requests()
        .pop()
        .unwrap()
        .messages
        .iter()
        .map(|m| m.content.clone())
        .collect();
    assert!(prompt.contains(&mode.stages[0].name));
    assert!(prompt.contains(&mode.stages[1].name));
    if let Some(later) = mode.stages.get(2) {
        assert!(
            !prompt.contains(&later.name),
            "a stage the DM never reached is not named"
        );
    }
}

#[test]
fn an_empty_reply_is_no_summary() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake.set_reply(SUMMARY_KIND, "   ");

    let err = data()
        .summarize(
            &ai,
            &SummaryRequest {
                mode: "conversational".into(),
                stage: 0,
                summary: Default::default(),
            },
        )
        .unwrap_err();

    assert_eq!(err, OnboardingError::NoSummary);
}

#[test]
fn without_ai_summarising_reports_ai_unavailable() {
    let rig = Rig::new(vec![]);
    let ai = rig.ai();
    ai.start();
    assert_eq!(ai.status().state, AiState::Unavailable);

    let err = data()
        .summarize(
            &ai,
            &SummaryRequest {
                mode: "conversational".into(),
                stage: 0,
                summary: Default::default(),
            },
        )
        .unwrap_err();

    assert!(matches!(
        err,
        OnboardingError::Propose(ProposeError::Unavailable(_))
    ));
}

#[test]
fn an_unknown_mode_is_refused_before_the_model_is_asked() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();

    let err = data()
        .summarize(
            &ai,
            &SummaryRequest {
                mode: "nope".into(),
                stage: 0,
                summary: Default::default(),
            },
        )
        .unwrap_err();

    assert!(matches!(err, OnboardingError::UnknownMode(_)));
    assert!(rig.fake.requests().iter().all(|r| r.kind != SUMMARY_KIND));
}

#[test]
fn an_approved_summary_is_saved_listed_reopened_and_deleted_apart_from_the_chats() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.world");
    create_world(&path, "W").unwrap();
    let chat = save_conversation(
        &path,
        None,
        &ConversationRecord {
            kind: ConversationKind::Assistant,
            title: "Q".into(),
            turns: 1,
            read_secrets: false,
            body: "{}".into(),
        },
    )
    .unwrap();

    let saved = save_onboarding_summary(&path, &record()).unwrap();

    assert_eq!(saved.kind, ConversationKind::OnboardingSummary);
    assert_eq!(saved.title, "Conversational onboarding");
    assert!(!saved.read_secrets);
    assert_eq!(
        list_onboarding_summaries(&path).unwrap(),
        vec![saved.clone()]
    );
    assert_eq!(
        list_conversations(&path, ConversationKind::Assistant).unwrap(),
        vec![chat.clone()]
    );
    let opened = open_onboarding_summary(&path, &saved.id).unwrap();
    assert_eq!(opened.summary, saved);
    assert_eq!(opened.record, record());
    assert!(
        matches!(
            open_onboarding_summary(&path, &chat.id),
            Err(EngineError::ConversationNotFound(_))
        ),
        "an assistant chat is not an onboarding summary"
    );
    assert!(matches!(
        delete_onboarding_summary(&path, &chat.id),
        Err(EngineError::ConversationNotFound(_))
    ));

    delete_onboarding_summary(&path, &saved.id).unwrap();
    let by_hand = save_onboarding_summary(
        &path,
        &OnboardingSummary {
            mode: String::new(),
            mode_name: String::new(),
            text: "Written by hand without AI.".into(),
            nodes: vec![],
        },
    )
    .unwrap();
    assert_eq!(
        by_hand.title, "Onboarding",
        "a summary written without a mode"
    );
    delete_onboarding_summary(&path, &by_hand.id).unwrap();

    assert!(list_onboarding_summaries(&path).unwrap().is_empty());
    assert_eq!(
        list_conversations(&path, ConversationKind::Assistant).unwrap(),
        vec![chat]
    );
}

// Summaries saved before onboarding was removed (ADR 0037) stay readable and deletable. The bodies below are
// literals in the form `save_onboarding_summary` stored them: `serde_json::to_string` of `OnboardingSummary`,
// so compact, camelCase names, and fields in the order the struct declares them. The first test checks that
// form by serialising what was opened. The rows are seeded through the engine, never through onboarding code.

/// A summary saved after a chat that created two Nodes.
const SAVED_BODY: &str = r#"{"mode":"conversational","modeName":"Conversational","text":"Stonemere-OB7 was founded by \"Lady Veyl\".\nIts harbour is called Élan.","nodes":[{"id":1,"title":"Harasia"},{"id":2,"title":"Lady Veyl"}]}"#;
/// A summary the DM wrote by hand from the checklist, with AI off: no mode and no Nodes.
const SAVED_BY_HAND_BODY: &str =
    r#"{"mode":"","modeName":"","text":"A quiet valley; nothing settled yet.","nodes":[]}"#;

/// Stores a summary row as the save command did: its title, no turns, no secrets read.
fn seed_saved_summary(path: &Path, title: &str, body: &str) -> world_engine::ConversationSummary {
    save_conversation(
        path,
        None,
        &ConversationRecord {
            kind: ConversationKind::OnboardingSummary,
            title: title.into(),
            turns: 0,
            read_secrets: false,
            body: body.into(),
        },
    )
    .unwrap()
}

fn holds(bytes: &[u8], text: &str) -> bool {
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

fn file_holds(path: &Path, text: &str) -> bool {
    holds(&std::fs::read(path).unwrap(), text)
}

#[test]
fn a_summary_body_saved_before_the_removal_is_listed_and_opens_to_its_text_and_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.world");
    create_world(&path, "W").unwrap();
    let saved = seed_saved_summary(&path, "Conversational onboarding", SAVED_BODY);
    let by_hand = seed_saved_summary(&path, "Onboarding", SAVED_BY_HAND_BODY);

    let listed = list_onboarding_summaries(&path).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&saved));
    assert!(listed.contains(&by_hand));

    let opened = open_onboarding_summary(&path, &saved.id).unwrap();
    assert_eq!(opened.summary, saved);
    assert_eq!(opened.summary.title, "Conversational onboarding");
    assert_eq!(opened.record.mode, "conversational");
    assert_eq!(opened.record.mode_name, "Conversational");
    assert_eq!(
        opened.record.text,
        "Stonemere-OB7 was founded by \"Lady Veyl\".\nIts harbour is called Élan."
    );
    let nodes: Vec<(i64, &str)> = opened
        .record
        .nodes
        .iter()
        .map(|n| (n.id, n.title.as_str()))
        .collect();
    assert_eq!(nodes, vec![(1, "Harasia"), (2, "Lady Veyl")]);

    let opened_by_hand = open_onboarding_summary(&path, &by_hand.id).unwrap();
    assert_eq!(
        opened_by_hand.record.text,
        "A quiet valley; nothing settled yet."
    );
    assert!(opened_by_hand.record.nodes.is_empty());

    // The literals are byte for byte what serialising the record gives, which is what the save stored.
    assert_eq!(serde_json::to_string(&opened.record).unwrap(), SAVED_BODY);
    assert_eq!(
        serde_json::to_string(&opened_by_hand.record).unwrap(),
        SAVED_BY_HAND_BODY
    );
}

#[test]
fn deleting_a_summary_saved_before_the_removal_scrubs_the_world_file_and_its_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoints = dir.path().join("checkpoints");
    set_checkpoint_dir(&checkpoints);
    let path = dir.path().join("w.world");
    create_world(&path, "W").unwrap();
    let saved = seed_saved_summary(&path, "Conversational onboarding", SAVED_BODY);
    // Saving a summary does not move the revision, so a write makes the World due a Checkpoint.
    create_node(&path, "Harasia").unwrap();
    checkpoint_on_open(&path);
    let checkpoint = checkpoints
        .read_dir()
        .unwrap()
        .flat_map(|d| d.unwrap().path().read_dir().unwrap())
        .map(|e| e.unwrap().path())
        // The folder is process-wide: another test's World may be mid-copy here, so an unreadable file is skipped.
        .find(|p| std::fs::read(p).is_ok_and(|bytes| holds(&bytes, "Stonemere-OB7")))
        .expect("the Checkpoint holds the summary");
    assert!(file_holds(&path, "Stonemere-OB7"));

    delete_onboarding_summary(&path, &saved.id).unwrap();

    assert!(list_onboarding_summaries(&path).unwrap().is_empty());
    assert!(matches!(
        open_onboarding_summary(&path, &saved.id),
        Err(EngineError::ConversationNotFound(_))
    ));
    assert!(!file_holds(&path, "Stonemere-OB7"));
    assert!(!file_holds(&checkpoint, "Stonemere-OB7"));
}
