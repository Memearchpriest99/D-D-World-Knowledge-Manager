//! Automatic Checkpoints (ADR 0019): taken on open, on the 30-minute write rule, on close and before upgrades; kept to 20; restorable.

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::{Mutex, MutexGuard, OnceLock};
use world_engine::CURRENT_SCHEMA_VERSION;

use rusqlite::Connection;
use tempfile::{tempdir, TempDir};
use world_engine::{
    checkpoint_on_open, clear_event_sink, close_world, create_edge, create_node, create_world,
    event_sink_is_set, history_labels, list_checkpoints, list_nodes, open_world,
    restore_checkpoint, set_checkpoint_clock, set_checkpoint_dir, set_event_sink, undo,
    world_revision, CheckpointOutcome, EngineError, EngineEvent, FailureReason, RestoreChats,
};

/// 2027-01-15T08:00:00Z in milliseconds.
const BASE_MS: u64 = 1_800_000_000_000;
static NOW_MS: AtomicU64 = AtomicU64::new(BASE_MS);
static CLOCK_LOCK: Mutex<()> = Mutex::new(());
const MINUTE: u64 = 60_000;
const INTERVAL: u64 = 31 * MINUTE;

fn fake_now() -> u64 {
    NOW_MS.load(Ordering::SeqCst)
}

/// Takes the clock for one test and points the Checkpoint folder at a shared temp root.
fn setup() -> MutexGuard<'static, ()> {
    let guard = CLOCK_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    NOW_MS.store(BASE_MS, Ordering::SeqCst);
    set_checkpoint_clock(fake_now);
    set_checkpoint_dir(&root());
    guard
}

fn root() -> PathBuf {
    static ROOT: OnceLock<TempDir> = OnceLock::new();
    ROOT.get_or_init(|| tempdir().unwrap())
        .path()
        .join("checkpoints")
}

fn advance(ms: u64) {
    NOW_MS.fetch_add(ms, Ordering::SeqCst);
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

/// Files in the Checkpoint folder of a World: the folder is named by the World identity in the file.
fn checkpoint_files(path: &Path) -> Vec<String> {
    let conn = Connection::open(path).unwrap();
    let id: String = conn
        .query_row("SELECT value FROM meta WHERE key = 'world_id'", [], |r| {
            r.get(0)
        })
        .expect("a World with checkpoints has an identity");
    let folder = root().join(id);
    let mut names: Vec<String> = match std::fs::read_dir(&folder) {
        Ok(entries) => entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.retain(|n| n.ends_with(".world"));
    names.sort();
    names
}

fn taken(outcome: &CheckpointOutcome) -> bool {
    matches!(outcome, CheckpointOutcome::Taken(_))
}

#[test]
fn opening_a_changed_world_takes_a_checkpoint() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // revision 1, changed since no Checkpoint

    let outcome = checkpoint_on_open(&w.path);

    assert!(taken(&outcome), "got {outcome:?}");
    assert_eq!(checkpoint_files(&w.path).len(), 1);
}

#[test]
fn opening_an_unchanged_world_takes_no_checkpoint() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let before = checkpoint_files(&w.path).len();

    let outcome = checkpoint_on_open(&w.path);

    assert_eq!(outcome, CheckpointOutcome::NotNeeded);
    assert_eq!(checkpoint_files(&w.path).len(), before);
}

#[test]
fn opening_a_brand_new_world_with_no_changes_takes_no_checkpoint() {
    let _guard = setup();
    let w = new_world();

    assert_eq!(checkpoint_on_open(&w.path), CheckpointOutcome::NotNeeded);
    assert_eq!(world_revision(&w.path).unwrap(), 0);
}

#[test]
fn plain_open_world_never_takes_a_checkpoint() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();

    open_world(&w.path).unwrap();

    assert!(list_checkpoints(&w.path).unwrap().is_empty());
}

#[test]
fn checkpoint_on_open_with_no_folder_configured_is_disabled_and_harmless() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    set_checkpoint_dir_none();

    assert_eq!(checkpoint_on_open(&w.path), CheckpointOutcome::Disabled);
    assert_eq!(world_revision(&w.path).unwrap(), 1);
    set_checkpoint_dir(&root());
}

fn set_checkpoint_dir_none() {
    world_engine::clear_checkpoint_dir();
}

/// The Checkpoint file of a World named `id`, found through the identity in the World file.
fn checkpoint_file(path: &Path, id: &str) -> PathBuf {
    let conn = Connection::open(path).unwrap();
    let world_id: String = conn
        .query_row("SELECT value FROM meta WHERE key = 'world_id'", [], |r| {
            r.get(0)
        })
        .unwrap();
    root().join(world_id).join(format!("{id}.world"))
}

fn titles(path: &Path) -> Vec<String> {
    let mut titles: Vec<String> = list_nodes(path)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();
    titles.sort();
    titles
}

fn newest_id(path: &Path) -> String {
    list_checkpoints(path)
        .unwrap()
        .first()
        .expect("a checkpoint")
        .id
        .clone()
}

// ---- the 30-minute write trigger ---------------------------------------------------------------

#[test]
fn the_first_write_after_thirty_minutes_checkpoints_the_state_before_it() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // rev 1
    assert!(taken(&checkpoint_on_open(&w.path))); // newest: rev 1, at T0
    create_node(&w.path, "Within the window").unwrap(); // rev 2, no Checkpoint
    advance(INTERVAL);

    create_node(&w.path, "After the window").unwrap(); // rev 3: pre-write state is rev 2

    let list = list_checkpoints(&w.path).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].revision, 2);
    assert_eq!(
        titles(&checkpoint_file(&w.path, &list[0].id)),
        vec!["Harasia".to_string(), "Within the window".to_string()],
        "the Checkpoint holds the state before the write, not the write"
    );
}

#[test]
fn writes_inside_the_thirty_minute_window_take_no_checkpoint() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    advance(10 * MINUTE);

    create_node(&w.path, "Soon").unwrap();
    create_node(&w.path, "Sooner").unwrap();

    assert_eq!(list_checkpoints(&w.path).unwrap().len(), 1);
}

#[test]
fn a_write_after_the_window_takes_no_checkpoint_when_nothing_changed_since() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    advance(INTERVAL);

    // Nothing has changed since the newest Checkpoint (revision 1), so the write after the window takes none.
    let refused = create_edge(&w.path, 1, 1, "is itself", false);
    assert!(refused.is_err());
    create_node(&w.path, "Harasia two").unwrap();

    let list = list_checkpoints(&w.path).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].revision, 1);
}

#[test]
fn the_first_write_into_a_world_that_has_changes_and_no_checkpoint_takes_one() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // rev 1, no Checkpoint yet
    create_node(&w.path, "Second").unwrap(); // pre-write state is rev 1, changed, no Checkpoint

    let list = list_checkpoints(&w.path).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].revision, 1);
}

#[test]
fn the_interval_is_thirty_minutes_and_a_write_one_millisecond_early_takes_no_checkpoint() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // rev 1
    assert!(taken(&checkpoint_on_open(&w.path))); // newest: rev 1, at T0
    create_node(&w.path, "Before the boundary").unwrap(); // rev 2, changed, no Checkpoint
                                                          // ADR 0019: thirty minutes. The literal keeps this test honest if the constant changes.
    advance(30 * MINUTE - 1);

    create_node(&w.path, "One millisecond early").unwrap(); // rev 3

    assert_eq!(
        list_checkpoints(&w.path).unwrap().len(),
        1,
        "no Checkpoint before the thirty minutes are up"
    );
    advance(1);
    create_node(&w.path, "Exactly at the boundary").unwrap(); // rev 4: pre-write state is rev 3
    let list = list_checkpoints(&w.path).unwrap();
    assert_eq!(
        list.len(),
        2,
        "the write at exactly thirty minutes takes one"
    );
    assert_eq!(list[0].revision, 3);
}

// ---- close ---------------------------------------------------------------------------------------

#[test]
fn closing_a_changed_world_takes_a_checkpoint_then_closing_it_again_does_not() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();

    assert!(taken(&close_world(&w.path)));
    assert_eq!(close_world(&w.path), CheckpointOutcome::NotNeeded);
    assert_eq!(list_checkpoints(&w.path).unwrap().len(), 1);
}

#[test]
fn checkpoints_do_not_change_the_schema_or_the_revision() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);

    let conn = Connection::open(&w.path).unwrap();
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, world_engine::CURRENT_SCHEMA_VERSION.to_string());
    assert_eq!(world_revision(&w.path).unwrap(), 1);
}

// ---- list and retention --------------------------------------------------------------------------

#[test]
fn only_the_newest_twenty_checkpoints_are_kept() {
    let _guard = setup();
    let w = new_world();
    for i in 0..21 {
        create_node(&w.path, &format!("Node {i}")).unwrap();
        assert!(taken(&checkpoint_on_open(&w.path)), "checkpoint {i}");
        advance(INTERVAL);
    }

    let list = list_checkpoints(&w.path).unwrap();
    assert_eq!(list.len(), 20);
    assert_eq!(
        checkpoint_files(&w.path).len(),
        20,
        "pruned files are deleted, not just hidden"
    );
    assert_eq!(list[0].revision, 21, "the newest is kept");
    assert_eq!(list[19].revision, 2, "the oldest (revision 1) was pruned");
}

#[test]
fn the_list_gives_utc_times_and_change_counts_from_the_revision_differences() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // rev 1
    checkpoint_on_open(&w.path); // 08:00, rev 1
    for i in 0..3 {
        create_node(&w.path, &format!("Three {i}")).unwrap(); // rev 2-4, inside the window
    }
    advance(INTERVAL);
    checkpoint_on_open(&w.path); // 08:31, rev 4
    for i in 0..5 {
        create_node(&w.path, &format!("Five {i}")).unwrap(); // rev 5-9, inside the window
    }
    advance(INTERVAL);
    checkpoint_on_open(&w.path); // 09:02, rev 9

    let list = list_checkpoints(&w.path).unwrap();
    let revisions: Vec<u64> = list.iter().map(|c| c.revision).collect();
    let changes: Vec<u64> = list.iter().map(|c| c.changes).collect();
    assert_eq!(revisions, vec![9, 4, 1], "newest first");
    assert_eq!(
        changes,
        vec![5, 3, 1],
        "each counts back to the next older; the oldest counts from zero"
    );
    assert_eq!(list[2].taken_at, "2027-01-15T08:00:00Z");
    assert_eq!(list[1].taken_at, "2027-01-15T08:31:00Z");
    assert_eq!(list[0].taken_at, "2027-01-15T09:02:00Z");
    assert!(
        list[0].id.starts_with("20270115-090200-r9"),
        "id {}",
        list[0].id
    );
}

#[test]
fn a_world_with_no_checkpoints_lists_none() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();

    assert!(list_checkpoints(&w.path).unwrap().is_empty());
}

#[test]
fn checkpoints_are_found_again_after_the_world_file_is_renamed_and_moved() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let moved_dir = w._dir.path().join("moved");
    std::fs::create_dir_all(&moved_dir).unwrap();
    let moved = moved_dir.join("renamed campaign.world");
    std::fs::rename(&w.path, &moved).unwrap();

    let list = list_checkpoints(&moved).unwrap();

    assert_eq!(list.len(), 1);
    assert_eq!(list[0].revision, 1);
}

// ---- restore ------------------------------------------------------------------------------------

#[test]
fn restoring_brings_back_the_checkpointed_content_after_checkpointing_the_current_state_first() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // rev 1
    checkpoint_on_open(&w.path);
    let kept = newest_id(&w.path);
    create_node(&w.path, "Lost after the checkpoint").unwrap(); // rev 2
    assert!(history_labels(&w.path).unwrap().undo_label.is_some());

    let info = restore_checkpoint(&w.path, &kept, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(info.path, w.path);
    assert_eq!(titles(&w.path), vec!["Harasia".to_string()]);
    let list = list_checkpoints(&w.path).unwrap();
    assert_eq!(
        list.len(),
        2,
        "the current state (rev 2) was checkpointed first"
    );
    assert_eq!(list[0].revision, 2);
    assert_eq!(
        titles(&checkpoint_file(&w.path, &list[0].id)),
        vec![
            "Harasia".to_string(),
            "Lost after the checkpoint".to_string()
        ]
    );
}

#[test]
fn restoring_numbers_the_restored_world_one_above_the_revision_it_replaced() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // rev 1
    checkpoint_on_open(&w.path);
    let kept = newest_id(&w.path);
    create_node(&w.path, "Later").unwrap(); // rev 2
    create_node(&w.path, "Later still").unwrap(); // rev 3

    restore_checkpoint(&w.path, &kept, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(
        world_revision(&w.path).unwrap(),
        4,
        "replaced revision 3, so the restored World is 4"
    );
    // Changes after the restore are measured from the pre-restore Checkpoint at revision 3.
    create_node(&w.path, "After restore").unwrap(); // rev 5
    advance(INTERVAL);
    create_node(&w.path, "Another").unwrap(); // rev 6: pre-write state is rev 5, changed since rev 3
    assert_eq!(list_checkpoints(&w.path).unwrap()[0].revision, 5);
}

#[test]
fn restoring_clears_the_undo_history() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let kept = newest_id(&w.path);
    create_node(&w.path, "Later").unwrap();
    assert!(history_labels(&w.path).unwrap().undo_label.is_some());

    restore_checkpoint(&w.path, &kept, RestoreChats::KeepCurrent).unwrap();

    assert!(history_labels(&w.path).unwrap().undo_label.is_none());
    assert!(undo(&w.path).is_ok());
}

#[test]
fn a_missing_checkpoint_is_reported_and_the_world_is_untouched() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let before = std::fs::read(&w.path).unwrap();

    let err =
        restore_checkpoint(&w.path, "20000101-000000-r1", RestoreChats::KeepCurrent).unwrap_err();

    assert!(
        matches!(err, EngineError::CheckpointNotFound(_)),
        "got {err:?}"
    );
    assert_eq!(std::fs::read(&w.path).unwrap(), before);
    assert_eq!(
        list_checkpoints(&w.path).unwrap().len(),
        1,
        "nothing was checkpointed either"
    );
}

#[test]
fn a_corrupt_checkpoint_is_reported_and_never_overwrites_the_world() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let id = newest_id(&w.path);
    create_node(&w.path, "Newer").unwrap();
    let damaged = checkpoint_file(&w.path, &id);
    std::fs::write(&damaged, b"this is not a World file at all").unwrap();
    let before = std::fs::read(&w.path).unwrap();

    let err = restore_checkpoint(&w.path, &id, RestoreChats::KeepCurrent).unwrap_err();

    assert!(
        matches!(err, EngineError::CheckpointDamaged { .. }),
        "got {err:?}"
    );
    assert!(
        err.to_string().contains(&id),
        "the message names the Checkpoint: {err}"
    );
    assert_eq!(
        std::fs::read(&w.path).unwrap(),
        before,
        "the World file is byte-for-byte unchanged"
    );
    assert_eq!(
        list_checkpoints(&w.path).unwrap().len(),
        1,
        "no current-state Checkpoint was taken for a refused restore"
    );
}

#[test]
fn restore_refuses_when_the_current_state_cannot_be_checkpointed() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    checkpoint_on_open(&w.path);
    let kept = newest_id(&w.path);
    create_node(&w.path, "Newer").unwrap();
    // A folder where the copy's temp file must go makes the copy fail; the chosen copy still reads.
    let world_id = {
        let conn = Connection::open(&w.path).unwrap();
        let id: String = conn
            .query_row("SELECT value FROM meta WHERE key = 'world_id'", [], |r| {
                r.get(0)
            })
            .unwrap();
        id
    };
    let blocker = root().join(&world_id).join(".partial.tmp");
    std::fs::create_dir_all(&blocker).unwrap();
    let before = std::fs::read(&w.path).unwrap();

    let err = restore_checkpoint(&w.path, &kept, RestoreChats::KeepCurrent).unwrap_err();
    std::fs::remove_dir(&blocker).unwrap();

    assert!(
        matches!(err, EngineError::RestoreRefused { .. }),
        "got {err:?}"
    );
    assert_eq!(std::fs::read(&w.path).unwrap(), before);
    assert_eq!(titles(&w.path).len(), 2, "nothing was restored");
}

// ---- upgrade hook -------------------------------------------------------------------------------

/// A World at schema version 2, from the frozen fixture: an upgrade takes a Checkpoint of it first.
fn old_world() -> World {
    let dir = tempdir().unwrap();
    let path = support::frozen_world(dir.path(), "old", 2);
    World { _dir: dir, path }
}

#[test]
fn an_upgrade_takes_a_checkpoint_of_the_old_file_first() {
    let _guard = setup();
    let w = old_world();

    let info = open_world(&w.path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    let list = list_checkpoints(&w.path).unwrap();
    assert_eq!(list.len(), 1);
    let copy = checkpoint_file(&w.path, &list[0].id);
    let conn = Connection::open(&copy).unwrap();
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        version, "2",
        "the Checkpoint is of the file before the upgrade"
    );
}

#[test]
fn an_upgrade_is_refused_when_the_checkpoint_cannot_be_taken() {
    let _guard = setup();
    let w = old_world();
    let blocker = w._dir.path().join("not-a-folder");
    std::fs::write(&blocker, b"file").unwrap();
    set_checkpoint_dir(&blocker);
    let before = std::fs::read(&w.path).unwrap();
    let err = open_world(&w.path).unwrap_err();
    set_checkpoint_dir(&root());

    assert!(
        matches!(err, EngineError::UpgradeRefused { .. }),
        "got {err:?}"
    );
    assert_eq!(
        std::fs::read(&w.path).unwrap(),
        before,
        "not upgraded, and the World file is untouched"
    );
    assert!(!w._dir.path().join("old.world.pre-v7.bak").exists());
}

#[test]
fn a_checkpoint_folder_that_is_a_file_fails_without_touching_the_world() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    let blocker = w._dir.path().join("not-a-folder");
    std::fs::write(&blocker, b"a file, not a folder").unwrap();
    set_checkpoint_dir(&blocker);

    let outcome = checkpoint_on_open(&w.path);

    assert!(
        matches!(outcome, CheckpointOutcome::Failed(_)),
        "got {outcome:?}"
    );
    assert_eq!(world_revision(&w.path).unwrap(), 1);
    set_checkpoint_dir(&root());
}

// ---- budget -------------------------------------------------------------------------------------

/// Checkpoint time on a 5,000-Node World (ADR 0008's upper target): the copy plus its check and
/// pruning. Measured on the Windows dev machine: 52 ms release, 79 ms debug. Budgets are wall-clock
/// limits with headroom: 250 ms release, 1,000 ms debug (plain cargo test).
const CHECKPOINT_BUDGET: (u64, u64) = (250, 1_000);

fn budget((release_ms, debug_ms): (u64, u64)) -> std::time::Duration {
    std::time::Duration::from_millis(if cfg!(debug_assertions) {
        debug_ms
    } else {
        release_ms
    })
}

#[test]
fn a_checkpoint_of_a_five_thousand_node_world_is_within_budget() {
    let _guard = setup();
    let w = new_world();
    {
        let mut conn = Connection::open(&w.path).unwrap();
        let tx = conn.transaction().unwrap();
        {
            let mut node = tx
                .prepare("INSERT INTO nodes (title, hook) VALUES (?1, 'A filler Node.')")
                .unwrap();
            for i in 0..5_000 {
                node.execute([format!("Filler {i}")]).unwrap();
            }
            let mut edge = tx
                .prepare(
                    "INSERT INTO edges (source, target, predicate) VALUES (?1, ?2, 'links to')",
                )
                .unwrap();
            for i in 1..=15_000i64 {
                edge.execute(rusqlite::params![(i % 5_000) + 1, ((i * 7) % 5_000) + 1])
                    .unwrap_or(0);
            }
        }
        tx.commit().unwrap();
    }
    create_node(&w.path, "Bumps the revision to one").unwrap();
    assert_eq!(list_nodes(&w.path).unwrap().len(), 5_001);

    let started = std::time::Instant::now();
    let outcome = checkpoint_on_open(&w.path);
    let elapsed = started.elapsed();

    assert!(taken(&outcome), "got {outcome:?}");
    println!(
        "checkpoint of a 5,000-Node World took {} ms (debug={})",
        elapsed.as_millis(),
        cfg!(debug_assertions)
    );
    assert!(
        elapsed < budget(CHECKPOINT_BUDGET),
        "took {elapsed:?}, budget {:?}",
        budget(CHECKPOINT_BUDGET)
    );
}

// ---- world identity on copy (ADR 0019) ----------------------------------------------------------

/// The identity stored in a World file: the name of its Checkpoint folder.
fn identity_of(path: &Path) -> String {
    let conn = Connection::open(path).unwrap();
    conn.query_row("SELECT value FROM meta WHERE key = 'world_id'", [], |r| {
        r.get(0)
    })
    .expect("the World has an identity")
}

/// A copy of the World file, made the way a person copies it on disk.
fn copy_of(w: &World, name: &str) -> PathBuf {
    let copy = w._dir.path().join(name);
    std::fs::copy(&w.path, &copy).unwrap();
    copy
}

/// A World with one Checkpoint, then a copy of it opened after the original. The copy takes its own
/// identity and checkpoints, so the two no longer share a Checkpoint folder.
fn copied_world() -> (World, PathBuf, String) {
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap(); // rev 1
    assert!(taken(&checkpoint_on_open(&w.path)));
    let original_id = identity_of(&w.path);
    let copy = copy_of(&w, "campaign copy.world");
    assert!(
        taken(&checkpoint_on_open(&copy)),
        "the copy is checkpointed under its own identity"
    );
    (w, copy, original_id)
}

#[test]
fn a_copy_opened_after_the_original_gets_its_own_identity_and_checkpoint_list() {
    let _guard = setup();
    let (w, copy, original_id) = copied_world();

    assert_eq!(
        identity_of(&w.path),
        original_id,
        "the original keeps its identity"
    );
    assert_ne!(identity_of(&copy), original_id, "the copy takes a new one");
    assert_eq!(list_checkpoints(&w.path).unwrap().len(), 1);
    assert_eq!(list_checkpoints(&copy).unwrap().len(), 1);
    let original_file = checkpoint_file(&w.path, &list_checkpoints(&w.path).unwrap()[0].id);
    let copy_file = checkpoint_file(&copy, &list_checkpoints(&copy).unwrap()[0].id);
    assert!(original_file.exists() && copy_file.exists());
    assert_ne!(
        original_file, copy_file,
        "each World's Checkpoint lives in its own folder"
    );
}

#[test]
fn a_copy_opened_before_the_original_still_leaves_the_original_identity_alone() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&w.path)));
    let original_id = identity_of(&w.path);
    let copy = copy_of(&w, "campaign copy.world");

    assert!(taken(&checkpoint_on_open(&copy)));
    assert_eq!(identity_of(&w.path), original_id);
    assert_ne!(identity_of(&copy), original_id);
    assert_eq!(
        list_checkpoints(&w.path).unwrap().len(),
        1,
        "the original's list is untouched"
    );
}

#[test]
fn opening_the_original_again_after_the_split_keeps_its_identity_and_checkpoints() {
    let _guard = setup();
    let (w, _copy, original_id) = copied_world();
    let before = list_checkpoints(&w.path).unwrap();
    create_node(&w.path, "Written after the copy").unwrap(); // rev 2

    assert!(
        taken(&checkpoint_on_open(&w.path)),
        "the original is checkpointed as before"
    );

    assert_eq!(identity_of(&w.path), original_id);
    let after = list_checkpoints(&w.path).unwrap();
    assert_eq!(after.len(), 2);
    assert_eq!(
        after[1], before[0],
        "the older Checkpoint is still there, unchanged"
    );
}

#[test]
fn writes_to_the_copy_after_the_split_checkpoint_the_copy_alone() {
    let _guard = setup();
    let (w, copy, _original_id) = copied_world();
    create_node(&copy, "Only in the copy").unwrap(); // copy rev 2
    advance(INTERVAL);

    create_node(&copy, "After the window").unwrap(); // copy rev 3: pre-write state is copy rev 2

    let copy_list = list_checkpoints(&copy).unwrap();
    assert_eq!(copy_list.len(), 2);
    assert_eq!(copy_list[0].revision, 2);
    assert_eq!(
        list_checkpoints(&w.path).unwrap().len(),
        1,
        "the original's Checkpoints are not pruned or added to"
    );
}

#[test]
fn a_moved_original_is_not_a_duplicate_so_the_moved_file_keeps_its_identity() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&w.path)));
    let original_id = identity_of(&w.path);
    let moved = w._dir.path().join("moved.world");
    std::fs::rename(&w.path, &moved).unwrap();

    assert_eq!(checkpoint_on_open(&moved), CheckpointOutcome::NotNeeded);
    assert_eq!(identity_of(&moved), original_id);
    assert_eq!(list_checkpoints(&moved).unwrap().len(), 1);
}

#[test]
fn a_copy_whose_new_identity_cannot_be_written_takes_no_checkpoint_and_mixes_nothing() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&w.path)));
    let original_id = identity_of(&w.path);
    let copy = copy_of(&w, "campaign copy.world");
    // A trigger refuses any change to the copy's identity. It goes in before the copy is first written,
    // because that first write already gives the copy its new identity (the shared write path checks it).
    let refuse = Connection::open(&copy).unwrap();
    refuse
        .execute_batch(
            "CREATE TRIGGER refuse_identity BEFORE UPDATE ON meta WHEN NEW.key = 'world_id'
             BEGIN SELECT RAISE(ABORT, 'identity is locked'); END;",
        )
        .unwrap();
    create_node(&copy, "Changed in the copy").unwrap();

    let outcome = checkpoint_on_open(&copy);

    refuse
        .execute_batch("DROP TRIGGER refuse_identity;")
        .unwrap();
    drop(refuse);
    assert!(
        matches!(outcome, CheckpointOutcome::Failed(_)),
        "got {outcome:?}"
    );
    assert_eq!(
        identity_of(&copy),
        original_id,
        "the copy keeps the identity it could not change"
    );
    assert_eq!(
        list_checkpoints(&w.path).unwrap().len(),
        1,
        "the original's Checkpoints are neither pruned nor added to"
    );
}

/// The Checkpoint folders whose owner file names this file: a folder per identity claimed by this copy.
fn folders_owned_by(file: &Path) -> Vec<PathBuf> {
    let owner = std::fs::canonicalize(file)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    std::fs::read_dir(root())
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|folder| {
                    std::fs::read_to_string(folder.join("owner"))
                        .ok()
                        .as_deref()
                        == Some(owner.as_str())
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_read_only_copy_still_lists_its_checkpoints() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&w.path)));
    let original_id = identity_of(&w.path);
    let copy = copy_of(&w, "read only copy.world");
    let original = std::fs::metadata(&copy).unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&copy, read_only).unwrap();

    let listed = list_checkpoints(&copy);

    std::fs::set_permissions(&copy, original).unwrap();
    assert_eq!(
        listed
            .expect("a read-only copy lists its Checkpoints")
            .len(),
        1
    );
    assert_eq!(
        identity_of(&copy),
        original_id,
        "a read-only copy cannot take a new identity, so it keeps the one it has"
    );
}

#[test]
fn two_threads_opening_the_same_copy_agree_on_one_identity() {
    let _guard = setup();
    for round in 0..8 {
        let w = new_world();
        create_node(&w.path, "Harasia").unwrap();
        assert!(taken(&checkpoint_on_open(&w.path)));
        let copy = copy_of(&w, &format!("racing copy {round}.world"));
        let start = std::sync::Barrier::new(2);
        let outcomes: Vec<CheckpointOutcome> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..2)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        checkpoint_on_open(&copy)
                    })
                })
                .collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        assert!(
            outcomes
                .iter()
                .all(|o| !matches!(o, CheckpointOutcome::Failed(_))),
            "round {round}: {outcomes:?}"
        );
        let owned = folders_owned_by(&copy);
        assert_eq!(
            owned.len(),
            1,
            "round {round}: the copy claimed {} identities",
            owned.len()
        );
        assert_eq!(
            owned[0].file_name().unwrap().to_string_lossy(),
            identity_of(&copy),
            "round {round}: the copy's identity is the one folder it owns"
        );
        assert_eq!(list_checkpoints(&copy).unwrap().len(), 1);
    }
}

// ---- engine events (ADR 0021) -------------------------------------------------------------------

/// Points the engine's event sink at a list the test can read; the test clears it when done.
fn capture_events() -> Arc<Mutex<Vec<EngineEvent>>> {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    set_event_sink(Box::new(move |e| sink.lock().unwrap().push(e.clone())));
    events
}

#[test]
fn a_copy_opened_after_the_original_reports_its_identity_change_with_short_ids() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&w.path)));
    let original_id = identity_of(&w.path);
    let copy = copy_of(&w, "campaign copy.world");

    let events = capture_events();
    assert!(taken(&checkpoint_on_open(&copy)));
    clear_event_sink();
    assert!(!event_sink_is_set());

    let new_id = identity_of(&copy);
    let events = events.lock().unwrap();
    let identity: Vec<&EngineEvent> = events
        .iter()
        .filter(|e| e.event == "checkpoint.identity_copy")
        .collect();
    assert_eq!(identity.len(), 1, "one identity event: {events:?}");
    assert_eq!(
        identity[0].ids,
        vec![original_id[..8].to_string(), new_id[..8].to_string()],
        "the ids are the 8-character short forms"
    );
    assert!(
        identity[0]
            .text
            .ends_with(&format!("({} -> {})", &original_id[..8], &new_id[..8])),
        "the text keeps the line as it was: {}",
        identity[0].text
    );
    assert!(!identity[0].failure, "an identity change is not a failure");
}

#[test]
fn a_checkpoint_failure_line_reaches_the_sink_with_its_text_unchanged() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&w.path)));
    // Make the owner record unwritable: a folder where the owner file should be.
    let owner = root().join(identity_of(&w.path)).join("owner");
    std::fs::remove_file(&owner).unwrap();
    std::fs::create_dir(&owner).unwrap();
    create_node(&w.path, "Written after").unwrap();

    let events = capture_events();
    checkpoint_on_open(&w.path);
    clear_event_sink();

    let events = events.lock().unwrap();
    let failure = events
        .iter()
        .find(|e| e.event == "checkpoint.owner_not_recorded")
        .unwrap_or_else(|| panic!("the owner failure reaches the sink: {events:?}"));
    assert!(failure.failure);
    assert!(failure.ids.is_empty());
    assert!(
        failure
            .text
            .starts_with("checkpoint: could not record the World's owner: "),
        "{}",
        failure.text
    );
    std::fs::remove_dir(&owner).unwrap();
}

#[test]
fn with_no_sink_set_the_engine_still_takes_checkpoints_and_identities() {
    let _guard = setup();
    clear_event_sink();
    assert!(!event_sink_is_set());
    let (w, copy, original_id) = copied_world();
    assert_ne!(identity_of(&copy), original_id);
    assert_eq!(identity_of(&w.path), original_id);
}

#[test]
fn a_checkpoint_refused_by_a_held_world_fails_with_the_locked_code() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    // Another connection holds the World exclusively, so its meta cannot be read.
    let holder = Connection::open(&w.path).unwrap();
    holder.execute_batch("BEGIN EXCLUSIVE;").unwrap();

    let outcome = checkpoint_on_open(&w.path);

    holder.execute_batch("ROLLBACK;").unwrap();
    drop(holder);
    match outcome {
        CheckpointOutcome::Failed(failure) => {
            assert_eq!(failure.code, FailureReason::Locked, "{failure:?}");
            assert!(!failure.reason.is_empty());
        }
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn an_owner_record_that_cannot_be_written_reports_read_only_as_its_reason() {
    let _guard = setup();
    let w = new_world();
    create_node(&w.path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&w.path)));
    let id = identity_of(&w.path);
    // The folder now names another owner, and the owner file is read-only: the claim cannot be recorded.
    let owner = root().join(&id).join("owner");
    let original = std::fs::metadata(&owner).unwrap().permissions();
    std::fs::write(&owner, "somewhere else.world").unwrap();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&owner, read_only).unwrap();
    create_node(&w.path, "Crypt").unwrap();

    let events = capture_events();
    let _ = checkpoint_on_open(&w.path);
    clear_event_sink();

    std::fs::set_permissions(&owner, original).unwrap();
    let events = events.lock().unwrap();
    let not_recorded: Vec<&EngineEvent> = events
        .iter()
        .filter(|e| e.event == "checkpoint.owner_not_recorded")
        .collect();
    assert_eq!(not_recorded.len(), 1, "{events:?}");
    assert!(not_recorded[0].failure);
    assert_eq!(not_recorded[0].reason, Some(FailureReason::ReadOnly));
}
