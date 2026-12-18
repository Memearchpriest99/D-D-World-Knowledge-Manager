//! Schema version 12 (onboarding summaries, ADR 0023): conversations gain a kind, so an onboarding summary
//! is stored beside the assistant's chats; the upgrade into version 12 and a frozen fixture matching a new
//! World.
mod support;

use support::{columns, frozen_world, meta, open, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{
    create_world, list_conversations, open_world, ConversationKind, CURRENT_SCHEMA_VERSION,
};

#[test]
fn a_new_world_is_written_at_the_current_schema_with_a_conversation_kind() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    // Version 12 added the kind; later versions (13: World Rules, ADR 0027) build on it.
    assert!(CURRENT_SCHEMA_VERSION >= 12);
    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert!(columns(&path)
        .iter()
        .any(|c| c.starts_with("conversations.kind TEXT")));
}

#[test]
fn a_version_eleven_world_is_upgraded_and_its_saved_chats_are_assistant_chats() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 11);
    open(&path)
        .execute(
            "INSERT INTO conversations (id, created_ms, updated_ms, title, turns, read_secrets, body)
             VALUES ('c1', 1, 1, 'Who rules?', 1, 0, '{}')",
            [],
        )
        .unwrap();

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    let chats = list_conversations(&path, ConversationKind::Assistant).unwrap();
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].kind, ConversationKind::Assistant);
    assert!(
        list_conversations(&path, ConversationKind::OnboardingSummary)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_frozen_version_twelve_world_has_the_same_tables_and_columns_as_a_new_world() {
    let dir = tempdir().unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 12);

    assert_eq!(
        columns(&frozen),
        columns(&new_path),
        "the frozen fixture drifted from what the engine creates"
    );
}
