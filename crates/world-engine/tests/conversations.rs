//! Persisted assistant conversations (Phase 3 ticket 10, ADR 0023): kept per World in the World file,
//! outside undo and the revision, kept or taken from the Checkpoint on a restore as the DM chooses, and deleted for real from the World file and
//! every Checkpoint.
mod support;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use tempfile::{tempdir, TempDir};
use world_engine::{
    checkpoint_on_open, create_node, create_world, delete_conversation, history_labels,
    list_checkpoints, list_conversations, list_nodes, load_conversation, restore_checkpoint,
    save_conversation, set_checkpoint_dir, undo, world_revision, ConversationKind,
    ConversationRecord, EngineError, RestoreChats,
};

static LOCK: Mutex<()> = Mutex::new(());

/// The Checkpoint folder is process-wide: every test in this binary shares one and runs alone.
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

fn record(title: &str, turns: u32, read_secrets: bool, body: &str) -> ConversationRecord {
    ConversationRecord {
        kind: ConversationKind::Assistant,
        title: title.to_string(),
        turns,
        read_secrets,
        body: body.to_string(),
    }
}

/// True when the file's raw bytes hold this text anywhere, freed pages included.
fn bytes_contain(path: &Path, text: &str) -> bool {
    let bytes = std::fs::read(path).unwrap();
    bytes.windows(text.len()).any(|w| w == text.as_bytes())
}

fn checkpoint_paths(world: &Path) -> Vec<PathBuf> {
    let id: String = support::open(world)
        .query_row("SELECT value FROM meta WHERE key = 'world_id'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let folder = root().join(id);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "world"))
        .collect();
    paths.sort();
    paths
}

#[test]
fn a_saved_conversation_is_listed_and_reopens_with_its_body() {
    let _guard = setup();
    let w = new_world();

    let saved = save_conversation(
        &w.path,
        None,
        &record("Who rules Eldermarch?", 1, false, r#"{"turns":[1]}"#),
    )
    .unwrap();

    assert!(!saved.id.is_empty());
    assert_eq!(saved.title, "Who rules Eldermarch?");
    assert_eq!(saved.turns, 1);
    assert!(!saved.read_secrets);
    assert_eq!(
        list_conversations(&w.path, ConversationKind::Assistant).unwrap(),
        vec![saved.clone()]
    );
    let loaded = load_conversation(&w.path, &saved.id).unwrap();
    assert_eq!(loaded.summary, saved);
    assert_eq!(loaded.body, r#"{"turns":[1]}"#);
}

#[test]
fn saving_again_with_the_id_updates_that_conversation_and_lists_it_first() {
    let _guard = setup();
    let w = new_world();
    let first = save_conversation(&w.path, None, &record("First", 1, false, "a")).unwrap();
    let second = save_conversation(&w.path, None, &record("Second", 1, false, "b")).unwrap();
    assert_ne!(first.id, second.id);

    let updated =
        save_conversation(&w.path, Some(&first.id), &record("First", 2, false, "a2")).unwrap();

    assert_eq!(updated.id, first.id);
    assert_eq!(updated.turns, 2);
    assert_eq!(updated.created_ms, first.created_ms);
    let listed: Vec<String> = list_conversations(&w.path, ConversationKind::Assistant)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(listed, vec![first.id.clone(), second.id.clone()]);
    assert_eq!(load_conversation(&w.path, &first.id).unwrap().body, "a2");
}

#[test]
fn the_secrets_mark_stays_once_any_answer_read_secrets() {
    let _guard = setup();
    let w = new_world();
    let saved = save_conversation(&w.path, None, &record("Q", 1, true, "a")).unwrap();
    assert!(saved.read_secrets);

    let later = save_conversation(&w.path, Some(&saved.id), &record("Q", 2, false, "b")).unwrap();

    assert!(
        later.read_secrets,
        "a conversation that read secrets stays marked"
    );
}

#[test]
fn saving_and_deleting_a_conversation_neither_moves_the_revision_nor_records_undo() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    let revision = world_revision(&w.path).unwrap();
    let labels = history_labels(&w.path).unwrap();

    let saved = save_conversation(&w.path, None, &record("Q", 1, false, "a")).unwrap();
    save_conversation(&w.path, Some(&saved.id), &record("Q", 2, false, "b")).unwrap();
    delete_conversation(&w.path, &saved.id).unwrap();

    assert_eq!(world_revision(&w.path).unwrap(), revision);
    assert_eq!(history_labels(&w.path).unwrap(), labels);
}

#[test]
fn undoing_a_lore_edit_leaves_conversations_alone() {
    let _guard = setup();
    let w = new_world();
    let saved = save_conversation(&w.path, None, &record("Q", 1, false, "a")).unwrap();
    create_node(&w.path, "Harasia").unwrap();

    undo(&w.path).unwrap();

    assert_eq!(
        list_conversations(&w.path, ConversationKind::Assistant).unwrap(),
        vec![saved]
    );
}

#[test]
fn a_deleted_conversation_is_gone_and_a_second_delete_says_so() {
    let _guard = setup();
    let w = new_world();
    let saved = save_conversation(&w.path, None, &record("Q", 1, false, "a")).unwrap();

    delete_conversation(&w.path, &saved.id).unwrap();

    assert!(list_conversations(&w.path, ConversationKind::Assistant)
        .unwrap()
        .is_empty());
    assert!(matches!(
        load_conversation(&w.path, &saved.id),
        Err(EngineError::ConversationNotFound(_))
    ));
    assert!(matches!(
        delete_conversation(&w.path, &saved.id),
        Err(EngineError::ConversationNotFound(_))
    ));
    assert!(matches!(
        save_conversation(&w.path, Some(&saved.id), &record("Q", 2, false, "b")),
        Err(EngineError::ConversationNotFound(_))
    ));
}

#[test]
fn deleting_overwrites_the_text_in_the_world_file() {
    let _guard = setup();
    let w = new_world();
    // Long enough to spill onto overflow pages, so those are checked too.
    let body = "The crown lies under Stonemere-QX7. ".repeat(400);
    let keep = save_conversation(&w.path, None, &record("Other", 1, false, "kept")).unwrap();
    let saved =
        save_conversation(&w.path, None, &record("Stonemere-QX7?", 1, true, &body)).unwrap();
    assert!(bytes_contain(&w.path, "Stonemere-QX7"));

    delete_conversation(&w.path, &saved.id).unwrap();

    assert!(
        !bytes_contain(&w.path, "Stonemere-QX7"),
        "the deleted conversation's text is still in the World file's bytes"
    );
    assert_eq!(
        list_conversations(&w.path, ConversationKind::Assistant).unwrap(),
        vec![keep]
    );
}

#[test]
fn deleting_also_scrubs_the_conversation_from_every_checkpoint() {
    let _guard = setup();
    let w = new_world();
    let saved = save_conversation(
        &w.path,
        None,
        &record("Where is Stonemere-QX8?", 1, true, "Stonemere-QX8"),
    )
    .unwrap();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    create_node(&w.path, "Khazan").unwrap();
    checkpoint_on_open(&w.path);
    let checkpoints = checkpoint_paths(&w.path);
    assert_eq!(checkpoints.len(), 2);
    assert!(checkpoints
        .iter()
        .all(|c| bytes_contain(c, "Stonemere-QX8")));
    let listed = list_checkpoints(&w.path).unwrap();

    delete_conversation(&w.path, &saved.id).unwrap();

    for checkpoint in &checkpoints {
        assert!(
            !bytes_contain(checkpoint, "Stonemere-QX8"),
            "{} still holds the deleted conversation",
            checkpoint.display()
        );
    }
    assert_eq!(
        list_checkpoints(&w.path).unwrap(),
        listed,
        "the Checkpoints themselves are kept"
    );
}

#[test]
fn keeping_the_current_chats_is_the_default_restore_choice() {
    assert_eq!(RestoreChats::default(), RestoreChats::KeepCurrent);
}

#[test]
fn restoring_keeps_the_conversations_the_world_has_now() {
    let _guard = setup();
    let w = new_world();
    let old = save_conversation(&w.path, None, &record("Old", 1, false, "old")).unwrap();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let target = list_checkpoints(&w.path).unwrap().remove(0).id;
    create_node(&w.path, "Khazan").unwrap();
    let newer = save_conversation(&w.path, None, &record("Newer", 1, false, "new")).unwrap();
    let old_updated =
        save_conversation(&w.path, Some(&old.id), &record("Old", 2, false, "old2")).unwrap();

    restore_checkpoint(&w.path, &target, RestoreChats::KeepCurrent).unwrap();

    let mut ids: Vec<String> = list_conversations(&w.path, ConversationKind::Assistant)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    ids.sort();
    let mut expected = vec![old.id.clone(), newer.id.clone()];
    expected.sort();
    assert_eq!(ids, expected);
    assert_eq!(
        load_conversation(&w.path, &old.id).unwrap().summary,
        old_updated
    );
    assert_eq!(load_conversation(&w.path, &old.id).unwrap().body, "old2");
}

#[test]
fn restoring_does_not_bring_back_a_deleted_conversation() {
    let _guard = setup();
    let w = new_world();
    let gone = save_conversation(&w.path, None, &record("Gone", 1, false, "gone")).unwrap();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let target = list_checkpoints(&w.path).unwrap().remove(0).id;

    delete_conversation(&w.path, &gone.id).unwrap();
    restore_checkpoint(&w.path, &target, RestoreChats::KeepCurrent).unwrap();

    assert!(list_conversations(&w.path, ConversationKind::Assistant)
        .unwrap()
        .is_empty());
}

#[test]
fn restoring_chats_as_they_were_brings_back_that_versions_conversations_and_removes_newer_ones() {
    let _guard = setup();
    let w = new_world();
    let old = save_conversation(&w.path, None, &record("Old", 1, false, "old")).unwrap();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let target = list_checkpoints(&w.path).unwrap().remove(0).id;
    create_node(&w.path, "Khazan").unwrap();
    save_conversation(&w.path, None, &record("Newer", 1, false, "new")).unwrap();
    save_conversation(&w.path, Some(&old.id), &record("Old", 2, true, "old2")).unwrap();

    restore_checkpoint(&w.path, &target, RestoreChats::AsTheyWere).unwrap();

    let listed = list_conversations(&w.path, ConversationKind::Assistant).unwrap();
    assert_eq!(
        listed,
        vec![old.clone()],
        "only the chat the version had, as it was then"
    );
    assert_eq!(load_conversation(&w.path, &old.id).unwrap().body, "old");
    assert_eq!(
        list_nodes(&w.path).unwrap().len(),
        1,
        "the World's content is restored too"
    );
}

#[test]
fn restoring_chats_as_they_were_does_not_bring_back_a_chat_deleted_for_good() {
    let _guard = setup();
    let w = new_world();
    let gone = save_conversation(&w.path, None, &record("Gone", 1, false, "gone")).unwrap();
    let kept = save_conversation(&w.path, None, &record("Kept", 1, false, "kept")).unwrap();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let target = list_checkpoints(&w.path).unwrap().remove(0).id;

    // Deleting scrubs the chat from every Checkpoint, so no restore can bring it back.
    delete_conversation(&w.path, &gone.id).unwrap();
    restore_checkpoint(&w.path, &target, RestoreChats::AsTheyWere).unwrap();

    let ids: Vec<String> = list_conversations(&w.path, ConversationKind::Assistant)
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, vec![kept.id]);
}
