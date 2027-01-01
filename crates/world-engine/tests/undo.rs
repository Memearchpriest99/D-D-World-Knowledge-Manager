//! Undo and redo through the shared write path (ADR 0020): grouping, the 500-step limit, and history cleared on close.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{types::Value, Connection};
use tempfile::{tempdir, TempDir};
use world_engine::{
    add_hop_button, close_world, create_edge, create_label, create_node, create_world, delete_node,
    edges_of_node, get_node, history_labels, list_hop_buttons, list_nodes, redo, save_card,
    search_nodes, set_node_labels, set_node_text, set_undo_clock, undo, world_revision,
    CardContent, EngineError, KnownByContent, KnownByScope, SecretEntry, TextField,
};

/// The clock the grouping tests control. Nothing else reads it.
static NOW: AtomicU64 = AtomicU64::new(0);
/// The grouping tests share the clock, so they run one at a time.
static CLOCK_TESTS: Mutex<()> = Mutex::new(());
fn clock_test() -> MutexGuard<'static, ()> {
    CLOCK_TESTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
fn fake_now() -> u64 {
    NOW.load(Ordering::SeqCst)
}

struct World {
    _dir: TempDir,
    path: PathBuf,
    a: i64,
    b: i64,
    label: i64,
}

/// Two Nodes, one Edge between them, a Label on the first Node.
fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let label = create_label(&path, "Ruin").unwrap().id;
    create_edge(&path, a, b, "located in", false).unwrap();
    set_node_labels(&path, a, &[label]).unwrap();
    World {
        _dir: dir,
        path,
        a,
        b,
        label,
    }
}

const DATA_TABLES: [&str; 6] = [
    "nodes",
    "labels",
    "node_labels",
    "edges",
    "tiers",
    "tier_labels",
];

/// Every row of every data table, as text. Also checks the full-text index against the Nodes.
fn snapshot(path: &Path) -> Vec<(String, Vec<String>)> {
    let conn = Connection::open(path).unwrap();
    conn.execute(
        "INSERT INTO node_fts (node_fts, rank) VALUES ('integrity-check', 1)",
        [],
    )
    .expect("the full-text index matches the Nodes table");
    DATA_TABLES
        .iter()
        .map(|table| {
            let mut stmt = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let columns = stmt.column_count();
            let mut rows: Vec<String> = stmt
                .query_map([], |row| {
                    let cells: Vec<String> = (0..columns)
                        .map(|i| format!("{:?}", row.get::<_, Value>(i).unwrap()))
                        .collect();
                    Ok(cells.join("|"))
                })
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            rows.sort();
            (table.to_string(), rows)
        })
        .collect()
}

#[test]
fn undoing_a_new_node_removes_it_and_redo_brings_it_back() {
    let w = world();
    let before = snapshot(&w.path);

    let created = create_node(&w.path, "Mordin").unwrap();
    let labels = history_labels(&w.path).unwrap();
    assert_eq!(labels.undo_label.as_deref(), Some("Create Node Mordin"));
    assert_eq!(labels.redo_label, None);

    let after_undo = undo(&w.path).unwrap();
    assert!(matches!(
        get_node(&w.path, created.id),
        Err(EngineError::NodeNotFound(_))
    ));
    assert_eq!(snapshot(&w.path), before);
    assert_eq!(after_undo.redo_label.as_deref(), Some("Create Node Mordin"));

    redo(&w.path).unwrap();
    assert_eq!(get_node(&w.path, created.id).unwrap().title, "Mordin");
}

#[test]
fn deleting_a_node_and_undoing_restores_its_edges_labels_and_search_entry() {
    let w = world();
    let before = snapshot(&w.path);

    delete_node(&w.path, w.a).unwrap();
    assert!(
        edges_of_node(&w.path, w.b).unwrap().is_empty(),
        "the Edge went with the Node"
    );

    undo(&w.path).unwrap();
    assert_eq!(
        snapshot(&w.path),
        before,
        "the cascaded Edge and Label assignment are back"
    );
    assert_eq!(edges_of_node(&w.path, w.b).unwrap().len(), 1);
    assert_eq!(
        search_nodes(&w.path, "Harasia", None)
            .unwrap()
            .first()
            .map(|h| h.id),
        Some(w.a)
    );
}

#[test]
fn a_multi_row_command_is_one_undo_step() {
    let w = world();
    let second = create_label(&w.path, "Holy").unwrap().id;
    let before = snapshot(&w.path);

    set_node_labels(&w.path, w.b, &[w.label, second]).unwrap();
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label.as_deref(),
        Some("Change Labels on The Sapphire Empire")
    );

    undo(&w.path).unwrap();
    assert_eq!(
        snapshot(&w.path),
        before,
        "one undo takes back both Label assignments"
    );
}

#[test]
fn rapid_edits_to_one_field_with_the_same_group_key_are_one_step() {
    let _clock = clock_test();
    let w = world();
    set_undo_clock(fake_now);
    let before = snapshot(&w.path);

    NOW.store(10_000, Ordering::SeqCst);
    set_node_text(&w.path, w.a, TextField::Hook, "H", Some("hook")).unwrap();
    NOW.store(10_400, Ordering::SeqCst);
    set_node_text(&w.path, w.a, TextField::Hook, "He", Some("hook")).unwrap();
    NOW.store(10_900, Ordering::SeqCst);
    set_node_text(&w.path, w.a, TextField::Hook, "Hearth", Some("hook")).unwrap();

    assert_eq!(get_node(&w.path, w.a).unwrap().hook, "Hearth");
    undo(&w.path).unwrap();
    assert_eq!(
        snapshot(&w.path),
        before,
        "the first before-state comes back in one undo"
    );
}

#[test]
fn a_pause_or_a_different_key_starts_a_new_step() {
    let _clock = clock_test();
    let w = world();
    set_undo_clock(fake_now);
    NOW.store(20_000, Ordering::SeqCst);
    set_node_text(&w.path, w.a, TextField::Hook, "one", Some("hook")).unwrap();
    NOW.store(30_000, Ordering::SeqCst);
    set_node_text(&w.path, w.a, TextField::Hook, "two", Some("hook")).unwrap();
    NOW.store(30_100, Ordering::SeqCst);
    let card = get_node(&w.path, w.a).unwrap();
    save_card(
        &w.path,
        w.a,
        CardContent {
            title: card.title,
            hook: card.hook,
            traits: card.traits,
            secrets: vec![SecretEntry {
                id: None,
                text: "three".into(),
                known_by: KnownByContent {
                    scope: KnownByScope::Nobody,
                    being_hidden: false,
                    knower_ids: vec![],
                },
            }],
        },
        Some("secrets"),
    )
    .unwrap();

    undo(&w.path).unwrap();
    assert_eq!(
        get_node(&w.path, w.a).unwrap().hook,
        "two",
        "only the secrets edit was undone"
    );
    undo(&w.path).unwrap();
    assert_eq!(
        get_node(&w.path, w.a).unwrap().hook,
        "one",
        "the pause split the hook edits"
    );
}

#[test]
fn a_new_edit_after_undo_discards_the_redo_steps() {
    let w = world();
    create_node(&w.path, "Fenwick").unwrap();
    undo(&w.path).unwrap();
    assert_eq!(
        history_labels(&w.path).unwrap().redo_label.as_deref(),
        Some("Create Node Fenwick")
    );

    create_node(&w.path, "Gilda").unwrap();
    assert_eq!(history_labels(&w.path).unwrap().redo_label, None);
}

#[test]
fn undo_and_redo_bump_the_revision_and_are_not_recorded_as_steps() {
    let w = world();
    let r0 = world_revision(&w.path).unwrap();
    create_node(&w.path, "Ilsa").unwrap();
    let r1 = world_revision(&w.path).unwrap();
    assert_eq!(r1, r0 + 1);

    let after_undo = undo(&w.path).unwrap();
    assert_eq!(world_revision(&w.path).unwrap(), r1 + 1);
    assert_ne!(after_undo.undo_label.as_deref(), Some("Create Node Ilsa"));

    redo(&w.path).unwrap();
    assert_eq!(world_revision(&w.path).unwrap(), r1 + 2);
    let labels = history_labels(&w.path).unwrap();
    assert_eq!(
        labels.undo_label.as_deref(),
        Some("Create Node Ilsa"),
        "redo is not itself an undoable step"
    );
    assert_eq!(labels.redo_label, None);
}

#[test]
fn closing_the_world_clears_its_history() {
    let w = world();
    create_node(&w.path, "Jorund").unwrap();
    close_world(&w.path);

    let labels = history_labels(&w.path).unwrap();
    assert_eq!((labels.undo_label, labels.redo_label), (None, None));
    let before = world_revision(&w.path).unwrap();
    undo(&w.path).unwrap();
    assert_eq!(
        world_revision(&w.path).unwrap(),
        before,
        "nothing to undo after close"
    );
}

#[test]
fn the_history_keeps_at_most_five_hundred_steps() {
    let w = world();
    for i in 0..505 {
        create_node(&w.path, &format!("Node {i}")).unwrap();
    }
    for _ in 0..500 {
        undo(&w.path).unwrap();
    }
    assert_eq!(
        list_nodes(&w.path).unwrap().len(),
        7,
        "the oldest five creations can no longer be undone"
    );
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

#[test]
fn a_refused_write_records_no_step() {
    let w = world();
    let before = history_labels(&w.path).unwrap();
    assert!(create_edge(&w.path, w.a, w.a, "is itself", false).is_err());
    assert_eq!(history_labels(&w.path).unwrap(), before);
}

#[test]
fn hop_buttons_are_view_preferences_and_are_not_undone() {
    let w = world();
    create_node(&w.path, "Kessa").unwrap();
    add_hop_button(&w.path, 3).unwrap();

    undo(&w.path).unwrap();
    assert_eq!(
        list_hop_buttons(&w.path).unwrap(),
        vec![3],
        "undo takes back the Node, not the hop button"
    );
    assert_eq!(list_nodes(&w.path).unwrap().len(), 2);
}
