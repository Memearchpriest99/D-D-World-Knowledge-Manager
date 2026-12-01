//! Onboarding summaries (ADR 0023, onboarding section): when an onboarding conversation ends, the summary
//! the DM approved is kept in the World file as a conversation of its own kind, in place of the transcript.
//! It is listed apart from the assistant's chats, outside undo and the revision, scrubbed from every
//! Checkpoint when deleted, and follows the same restore choice as the chats.
mod support;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use tempfile::{tempdir, TempDir};
use world_engine::{
    checkpoint_on_open, create_node, create_world, delete_conversation, history_labels,
    list_checkpoints, list_conversations, load_conversation, restore_checkpoint, save_conversation,
    set_checkpoint_dir, world_revision, ConversationKind, ConversationRecord, EngineError,
    RestoreChats,
};

static LOCK: Mutex<()> = Mutex::new(());

fn setup() -> MutexGuard<'static, ()> {
    let guard = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    set_checkpoint_dir(&root());
    guard
}

fn root() -> PathBuf {
    static ROOT: OnceLock<TempDir> = OnceLock::new();
    ROOT.get_or_init(|| tempdir().unwrap())
        .path()
        .join("checkpoints")
}

struct World {
    _dir: TempDir,
    path: PathBuf,
}

fn new_world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    World { _dir: dir, path }
}

fn summary(body: &str) -> ConversationRecord {
    ConversationRecord {
        kind: ConversationKind::OnboardingSummary,
        title: "Conversational onboarding".into(),
        turns: 2,
        read_secrets: false,
        body: body.into(),
    }
}

fn chat(body: &str) -> ConversationRecord {
    ConversationRecord {
        kind: ConversationKind::Assistant,
        title: "Who rules Harasia?".into(),
        turns: 1,
        read_secrets: false,
        body: body.into(),
    }
}

fn bytes_contain(path: &Path, text: &str) -> bool {
    let bytes = std::fs::read(path).unwrap();
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

fn ids(path: &Path, kind: ConversationKind) -> Vec<String> {
    let mut ids: Vec<String> = list_conversations(path, kind)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    ids.sort();
    ids
}

#[test]
fn a_saved_summary_is_listed_apart_from_the_assistants_chats_and_reopens_with_its_body() {
    let _guard = setup();
    let w = new_world();
    let chat = save_conversation(&w.path, None, &chat("chat")).unwrap();

    let saved = save_conversation(&w.path, None, &summary("Harasia was founded.")).unwrap();

    assert_eq!(saved.kind, ConversationKind::OnboardingSummary);
    assert_eq!(chat.kind, ConversationKind::Assistant);
    assert_eq!(
        list_conversations(&w.path, ConversationKind::OnboardingSummary).unwrap(),
        vec![saved.clone()]
    );
    assert_eq!(
        list_conversations(&w.path, ConversationKind::Assistant).unwrap(),
        vec![chat]
    );
    let loaded = load_conversation(&w.path, &saved.id).unwrap();
    assert_eq!(loaded.summary, saved);
    assert_eq!(loaded.body, "Harasia was founded.");
}

#[test]
fn saving_with_the_id_of_another_kind_is_refused() {
    let _guard = setup();
    let w = new_world();
    let chat = save_conversation(&w.path, None, &chat("chat")).unwrap();

    let result = save_conversation(&w.path, Some(&chat.id), &summary("overwrite"));

    assert!(matches!(result, Err(EngineError::ConversationNotFound(_))));
    assert_eq!(load_conversation(&w.path, &chat.id).unwrap().body, "chat");
}

#[test]
fn saving_and_deleting_a_summary_neither_moves_the_revision_nor_records_undo() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    let revision = world_revision(&w.path).unwrap();
    let labels = history_labels(&w.path).unwrap();

    let saved = save_conversation(&w.path, None, &summary("Harasia")).unwrap();
    delete_conversation(&w.path, &saved.id).unwrap();

    assert_eq!(world_revision(&w.path).unwrap(), revision);
    assert_eq!(history_labels(&w.path).unwrap(), labels);
    assert!(
        list_conversations(&w.path, ConversationKind::OnboardingSummary)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn deleting_a_summary_scrubs_it_from_the_world_file_and_every_checkpoint() {
    let _guard = setup();
    let w = new_world();
    let saved = save_conversation(&w.path, None, &summary("Stonemere-OB1 was founded.")).unwrap();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let checkpoint = root()
        .read_dir()
        .unwrap()
        .flat_map(|d| d.unwrap().path().read_dir().unwrap())
        .map(|e| e.unwrap().path())
        .find(|p| bytes_contain(p, "Stonemere-OB1"))
        .expect("the Checkpoint holds the summary");

    delete_conversation(&w.path, &saved.id).unwrap();

    assert!(!bytes_contain(&w.path, "Stonemere-OB1"));
    assert!(!bytes_contain(&checkpoint, "Stonemere-OB1"));
}

#[test]
fn a_restore_keeps_the_current_summaries_or_takes_the_checkpoints_as_the_dm_chooses() {
    let _guard = setup();
    let w = new_world();
    let old = save_conversation(&w.path, None, &summary("old")).unwrap();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let target = list_checkpoints(&w.path).unwrap().remove(0).id;
    create_node(&w.path, "Khazan").unwrap();
    let newer = save_conversation(&w.path, None, &summary("newer")).unwrap();

    restore_checkpoint(&w.path, &target, RestoreChats::KeepCurrent).unwrap();
    let mut both = vec![old.id.clone(), newer.id.clone()];
    both.sort();
    assert_eq!(ids(&w.path, ConversationKind::OnboardingSummary), both);
    assert_eq!(
        load_conversation(&w.path, &newer.id).unwrap().summary.kind,
        ConversationKind::OnboardingSummary,
        "the kind is carried across a restore"
    );

    create_node(&w.path, "Varn").unwrap();
    restore_checkpoint(&w.path, &target, RestoreChats::AsTheyWere).unwrap();
    assert_eq!(
        ids(&w.path, ConversationKind::OnboardingSummary),
        vec![old.id]
    );
}
