//! Saved onboarding summaries (ADR 0023, ADR 0037): the app makes no new ones, but a summary a World already
//! holds can be listed, opened and deleted, apart from the assistant's chats.
use std::path::Path;

use inference::{delete_onboarding_summary, list_onboarding_summaries, open_onboarding_summary};
use world_engine::{
    checkpoint_on_open, create_node, create_world, list_conversations, load_conversation,
    save_conversation, set_checkpoint_dir, ConversationKind, ConversationRecord, EngineError,
};

// Summaries saved before onboarding was removed (ADR 0037) stay readable and deletable. The bodies below are
// literals in the form the removed save command stored them: `serde_json::to_string` of `OnboardingSummary`,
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

#[test]
fn a_saved_summary_and_the_assistants_chats_are_kept_apart() {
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
    let saved = seed_saved_summary(&path, "Conversational onboarding", SAVED_BODY);

    assert_eq!(
        list_onboarding_summaries(&path).unwrap(),
        vec![saved.clone()]
    );
    assert_eq!(
        list_conversations(&path, ConversationKind::Assistant).unwrap(),
        vec![chat.clone()]
    );

    // An assistant chat is not an onboarding summary: its id is refused, and the chat stays.
    assert!(matches!(
        open_onboarding_summary(&path, &chat.id),
        Err(EngineError::ConversationNotFound(_))
    ));
    assert!(matches!(
        delete_onboarding_summary(&path, &chat.id),
        Err(EngineError::ConversationNotFound(_))
    ));
    assert_eq!(load_conversation(&path, &chat.id).unwrap().body, "{}");

    delete_onboarding_summary(&path, &saved.id).unwrap();
    assert!(list_onboarding_summaries(&path).unwrap().is_empty());
    assert_eq!(
        list_conversations(&path, ConversationKind::Assistant).unwrap(),
        vec![chat]
    );
}
