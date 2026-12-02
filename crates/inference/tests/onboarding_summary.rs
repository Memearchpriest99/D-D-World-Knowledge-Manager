//! Onboarding summaries (ADR 0023, onboarding section) over the fake backend: when an onboarding
//! conversation ends, the model writes a short summary of what was accepted, from the accepted Nodes alone
//! (never the chat, never DM Secrets). Generating writes nothing; the summary the DM approved is saved in the
//! World as an onboarding summary, listed, reopened and deleted apart from the assistant's chats.
mod support;

use inference::{
    delete_onboarding_summary, list_onboarding_summaries, open_onboarding_summary,
    parse_onboarding, save_onboarding_summary, AiState, CreatedNode, Onboarding, OnboardingError,
    OnboardingSummary, ProposeError, SummaryRequest, SUMMARY_KIND,
};
use support::{rtx, Rig};
use world_engine::{
    create_node, create_world, graph_summary, list_conversations, save_conversation,
    world_revision, ConversationKind, ConversationRecord, EngineError,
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
