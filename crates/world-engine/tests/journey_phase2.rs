//! End-to-end Phase 2 journey (ticket 31) through the World Engine commands the UI calls: a hierarchy,
//! Edges flipped to past and rumor and read through the filters, a Session Log walked through its
//! proposals (accept, end, dismiss, convert), undo and redo through every step with the content compared
//! at each step, Checkpoints on open, on the 30-minute write rule, on close, at retention 20, restore
//! (also after the World file is moved), and the v7 to v8 upgrade. The fake clock and the Checkpoint folder
//! are process-wide, so every test takes LOCK.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{types::Value, Connection};
use tempfile::tempdir;
use world_engine::{
    checkpoint_on_open, clear_checkpoint_dir, close_world, create_edge, create_historical_event,
    create_node, create_world, dismiss_proposal, history_labels, list_checkpoints, list_labels,
    list_nodes, neighbourhood_page, open_world, redo, restore_checkpoint, session_proposals,
    set_checkpoint_clock, set_checkpoint_dir, set_edge_certainty, set_edge_time_state,
    set_edges_time_state, set_node_labels, set_node_text, tree_view, undo, Certainty,
    CheckpointOutcome, EdgeFilter, HopLimit, TextField, TimeState, CHECKPOINT_LIMIT,
};

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 2027-01-15T08:00:00Z in milliseconds.
const BASE_MS: u64 = 1_800_000_000_000;
const MINUTE: u64 = 60_000;
static NOW_MS: AtomicU64 = AtomicU64::new(BASE_MS);

fn fake_now() -> u64 {
    NOW_MS.load(Ordering::SeqCst)
}

fn advance(ms: u64) {
    NOW_MS.fetch_add(ms, Ordering::SeqCst);
}

/// Starts a test on the fake clock with the Checkpoint folder at `root`.
fn start_clock(root: &Path) {
    NOW_MS.store(BASE_MS, Ordering::SeqCst);
    set_checkpoint_clock(fake_now);
    set_checkpoint_dir(root);
}

/// Every data row of the World, as text (the same tables the undo tests compare), plus the
/// full-text index check. Equal snapshots mean equal content.
const DATA_TABLES: [&str; 7] = [
    "nodes",
    "labels",
    "node_labels",
    "edges",
    "tiers",
    "tier_labels",
    "dismissed_proposals",
];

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

fn label_id(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no Label {name}"))
        .id
}

fn titles(path: &Path) -> Vec<String> {
    let mut t: Vec<String> = list_nodes(path)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();
    t.sort();
    t
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

/// Titles within the hop range from a focus, under a filter.
fn hood(path: &Path, focus: i64, hops: HopLimit, f: EdgeFilter) -> Vec<String> {
    let n = neighbourhood_page(path, focus, hops, 0, f).unwrap();
    sorted(n.nodes.into_iter().map(|n| n.node.title).collect())
}

/// Titles in the containment tree below a focus, under a filter.
fn tree(path: &Path, focus: i64, f: EdgeFilter) -> Vec<String> {
    let v = tree_view(path, Some(focus), HopLimit::All, 0, false, f).unwrap();
    sorted(v.nodes.into_iter().map(|n| n.node.title).collect())
}

fn s(items: &[&str]) -> Vec<String> {
    sorted(items.iter().map(|x| x.to_string()).collect())
}

const SHOW_NOTHING: EdgeFilter = EdgeFilter {
    include_past: false,
    include_rumors: false,
};
const SHOW_PAST: EdgeFilter = EdgeFilter {
    include_past: true,
    include_rumors: false,
};
const SHOW_BOTH: EdgeFilter = EdgeFilter {
    include_past: true,
    include_rumors: true,
};

/// The Checkpoint folder of a World: keyed by the World identity stored in the file.
fn checkpoint_file(root: &Path, world: &Path, id: &str) -> PathBuf {
    let conn = Connection::open(world).unwrap();
    let world_id: String = conn
        .query_row("SELECT value FROM meta WHERE key = 'world_id'", [], |r| {
            r.get(0)
        })
        .unwrap();
    root.join(world_id).join(format!("{id}.world"))
}

fn checkpoint_node_titles(file: &Path) -> Vec<String> {
    let conn = Connection::open(file).unwrap();
    let mut stmt = conn
        .prepare("SELECT title FROM nodes ORDER BY title")
        .unwrap();
    stmt.query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

fn taken(outcome: &CheckpointOutcome) -> bool {
    matches!(outcome, CheckpointOutcome::Taken(_))
}

// ---- the journey ---------------------------------------------------------------------------------

#[test]
fn a_dm_flips_filters_walks_a_session_log_and_undoes_and_redoes_every_step() {
    let _lock = lock();
    clear_checkpoint_dir();
    let dir = tempdir().unwrap();
    let path = dir.path().join("eldermarch.world");
    create_world(&path, "Eldermarch").unwrap();
    // states[i] is the content after the i-th command (states[0] is the new World).
    let mut states = vec![snapshot(&path)];

    // A hierarchy: Eldermarch (Planet) > Northmarch (Continent) > Khazan (Kingdom) > Ashford (City).
    let eldermarch = create_node(&path, "Eldermarch").unwrap().id;
    states.push(snapshot(&path));
    let northmarch = create_node(&path, "Northmarch").unwrap().id;
    states.push(snapshot(&path));
    let khazan = create_node(&path, "Khazan").unwrap().id;
    states.push(snapshot(&path));
    let ashford = create_node(&path, "Ashford").unwrap().id;
    states.push(snapshot(&path));
    let king = create_node(&path, "King Aldric").unwrap().id;
    states.push(snapshot(&path));
    let mire = create_node(&path, "Lord Mire").unwrap().id;
    states.push(snapshot(&path));
    let isles = create_node(&path, "The Far Isles").unwrap().id;
    states.push(snapshot(&path));
    set_node_labels(&path, eldermarch, &[label_id(&path, "Planet")]).unwrap();
    states.push(snapshot(&path));
    set_node_labels(&path, northmarch, &[label_id(&path, "Continent")]).unwrap();
    states.push(snapshot(&path));
    set_node_labels(&path, khazan, &[label_id(&path, "Kingdom")]).unwrap();
    states.push(snapshot(&path));
    set_node_labels(&path, ashford, &[label_id(&path, "City")]).unwrap();
    states.push(snapshot(&path));
    set_node_labels(&path, king, &[label_id(&path, "Person")]).unwrap();
    states.push(snapshot(&path));
    set_node_labels(&path, mire, &[label_id(&path, "Person")]).unwrap();
    states.push(snapshot(&path));

    // Containment Edges point child to container (ADR 0018).
    create_edge(&path, northmarch, eldermarch, "is in", true).unwrap();
    states.push(snapshot(&path));
    let khazan_in = create_edge(&path, khazan, northmarch, "is in", true)
        .unwrap()
        .id;
    states.push(snapshot(&path));
    create_edge(&path, ashford, khazan, "is in", true).unwrap();
    states.push(snapshot(&path));
    // Relationship Edges: current canon, then one flipped to past and one to rumor.
    let funds = create_edge(&path, king, mire, "funds", false).unwrap().id;
    states.push(snapshot(&path));
    create_edge(&path, mire, isles, "rules", false).unwrap();
    states.push(snapshot(&path));
    let allied = create_edge(&path, king, isles, "allied with", false)
        .unwrap()
        .id;
    states.push(snapshot(&path));
    let spies = create_edge(&path, king, ashford, "has spies in", false)
        .unwrap()
        .id;
    states.push(snapshot(&path));

    // Flips: the old Kingdom link is past, the alliance is past, the spies are a rumor.
    set_edge_time_state(&path, khazan_in, TimeState::Past).unwrap();
    states.push(snapshot(&path));
    set_edge_time_state(&path, allied, TimeState::Past).unwrap();
    states.push(snapshot(&path));
    set_edge_certainty(&path, spies, Certainty::Rumor).unwrap();
    states.push(snapshot(&path));

    // Neighbourhood of King Aldric, one hop, under each toggle. The default hides past, shows rumors.
    assert_eq!(
        hood(&path, king, HopLimit::Hops(1), EdgeFilter::default()),
        s(&["King Aldric", "Lord Mire", "Ashford"])
    );
    assert_eq!(
        hood(&path, king, HopLimit::Hops(1), SHOW_BOTH),
        s(&["King Aldric", "Lord Mire", "Ashford", "The Far Isles"])
    );
    assert_eq!(
        hood(&path, king, HopLimit::Hops(1), SHOW_NOTHING),
        s(&["King Aldric", "Lord Mire"])
    );
    assert_eq!(
        hood(&path, king, HopLimit::Hops(1), SHOW_PAST),
        s(&["King Aldric", "Lord Mire", "The Far Isles"])
    );
    // Two hops from the King with the default: the Isles are reached through Lord Mire, Khazan is
    // cut off by its past Edge to Northmarch.
    assert_eq!(
        hood(&path, king, HopLimit::Hops(2), EdgeFilter::default()),
        s(&[
            "King Aldric",
            "Lord Mire",
            "Ashford",
            "The Far Isles",
            "Khazan"
        ])
    );
    // The containment tree from Eldermarch: past containment hides everything below Northmarch.
    assert_eq!(
        tree(&path, eldermarch, EdgeFilter::default()),
        s(&["Eldermarch", "Northmarch"])
    );
    assert_eq!(
        tree(&path, eldermarch, SHOW_PAST),
        s(&["Eldermarch", "Northmarch", "Khazan", "Ashford"])
    );
    assert_eq!(
        tree(&path, eldermarch, SHOW_BOTH),
        s(&["Eldermarch", "Northmarch", "Khazan", "Ashford"])
    );

    // A Session Log with bullets that mention Nodes (each bullet is one step).
    let session_log = label_id(&path, "Session Log");
    let session = create_node(&path, "Session 12").unwrap().id;
    states.push(snapshot(&path));
    set_node_labels(&path, session, &[session_log]).unwrap();
    states.push(snapshot(&path));
    set_node_text(
        &path,
        session,
        TextField::Trait(0),
        &format!("@[Ashford](node:{ashford}) rode to @[Northmarch](node:{northmarch})"),
        None,
    )
    .unwrap();
    states.push(snapshot(&path));
    set_node_text(
        &path,
        session,
        TextField::Trait(1),
        &format!("@[Lord Mire](node:{mire}) was ruined"),
        None,
    )
    .unwrap();
    states.push(snapshot(&path));
    set_node_text(
        &path,
        session,
        TextField::Trait(2),
        &format!("@[King Aldric](node:{king}) met @[The Far Isles](node:{isles})"),
        None,
    )
    .unwrap();
    states.push(snapshot(&path));

    let proposals = session_proposals(&path, session).unwrap();
    let bullet = |i: usize| {
        proposals
            .bullets
            .iter()
            .find(|b| b.bullet_index == i)
            .expect("a bullet with proposals")
    };
    // Bullet 0 pairs Ashford and Northmarch, which no Edge links yet; bullet 2 pairs two linked Nodes.
    let pair: Vec<i64> = {
        let mut ids: Vec<i64> = bullet(0)
            .new_edges
            .iter()
            .flat_map(|e| [e.source_id, e.target_id])
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(pair, sorted_ids(&[ashford, northmarch]));
    assert!(
        bullet(2).new_edges.is_empty(),
        "King Aldric and The Far Isles are already linked"
    );
    assert_eq!(
        proposals.convert.as_ref().map(|c| c.mentioned_count),
        Some(5)
    );

    // Accept the new Edge with a typed Predicate and the direction swapped: Northmarch to Ashford.
    create_edge(&path, northmarch, ashford, "garrisons", false).unwrap();
    states.push(snapshot(&path));
    assert!(
        bullet_new_edges(&path, session, 0).is_empty(),
        "the accepted pair is no longer proposed"
    );

    // End an Edge through set_edges_time_state: King Aldric's funding of Lord Mire is over.
    set_edges_time_state(&path, &[funds], TimeState::Past).unwrap();
    states.push(snapshot(&path));
    let end_ids = end_edge_ids(&path, session, 1);
    assert!(
        !end_ids.contains(&funds),
        "an Edge that is past is not proposed to end again"
    );

    // Dismiss one end proposal: King Aldric's rumored spies, in the bullet about the meeting.
    let spies_fingerprint = end_fingerprint(&path, session, 2, spies);
    dismiss_proposal(&path, session, &spies_fingerprint).unwrap();
    states.push(snapshot(&path));
    assert!(
        !end_edge_ids(&path, session, 2).contains(&spies),
        "the dismissed proposal is hidden"
    );

    // Convert the log to a Historical Event in one step.
    let event = create_historical_event(&path, session, Some("The Siege of Mire")).unwrap();
    states.push(snapshot(&path));
    assert_eq!(event.node.title, "The Siege of Mire");
    assert!(
        session_proposals(&path, session).unwrap().convert.is_none(),
        "the Convert proposal is gone"
    );

    // Re-open: the dismissal persisted and the conversion is still there.
    open_world(&path).unwrap();
    assert!(
        !end_edge_ids(&path, session, 2).contains(&spies),
        "the dismissal survives a re-open"
    );
    assert!(
        session_proposals(&path, session).unwrap().convert.is_none(),
        "the conversion survives a re-open"
    );

    // Undo through every step, comparing the content with the state recorded after each command.
    assert_eq!(history_labels(&path).unwrap().redo_label, None);
    for i in (0..states.len() - 1).rev() {
        undo(&path).unwrap_or_else(|e| panic!("undo to step {i}: {e}"));
        assert!(
            snapshot(&path) == states[i],
            "content after undo to step {i} matches"
        );
    }
    let after_all_undo = history_labels(&path).unwrap();
    assert_eq!(after_all_undo.undo_label, None, "nothing left to undo");
    assert!(
        after_all_undo.redo_label.is_some(),
        "there is something to redo"
    );

    // Redo through every step, again comparing content.
    for (i, expected) in states.iter().enumerate().skip(1) {
        redo(&path).unwrap_or_else(|e| panic!("redo to step {i}: {e}"));
        assert!(
            snapshot(&path) == *expected,
            "content after redo to step {i} matches"
        );
    }
    assert_eq!(
        history_labels(&path).unwrap().redo_label,
        None,
        "nothing left to redo"
    );
    // The state after redo answers the filters as it did before the undo; the log and the Historical
    // Event are one Hop from the King (a mention Edge and an "involved in" Edge).
    assert_eq!(
        hood(&path, king, HopLimit::Hops(1), SHOW_BOTH),
        s(&[
            "King Aldric",
            "Lord Mire",
            "Ashford",
            "The Far Isles",
            "Session 12",
            "The Siege of Mire"
        ])
    );
}

fn sorted_ids(ids: &[i64]) -> Vec<i64> {
    let mut v = ids.to_vec();
    v.sort();
    v
}

fn bullet_new_edges(path: &Path, session: i64, index: usize) -> Vec<i64> {
    let p = session_proposals(path, session).unwrap();
    p.bullets
        .iter()
        .find(|b| b.bullet_index == index)
        .map(|b| b.new_edges.iter().map(|e| e.source_id).collect())
        .unwrap_or_default()
}

fn end_edge_ids(path: &Path, session: i64, index: usize) -> Vec<i64> {
    let p = session_proposals(path, session).unwrap();
    p.bullets
        .iter()
        .find(|b| b.bullet_index == index)
        .map(|b| b.end_edges.iter().map(|e| e.edge_id).collect())
        .unwrap_or_default()
}

fn end_fingerprint(path: &Path, session: i64, index: usize, edge: i64) -> String {
    let p = session_proposals(path, session).unwrap();
    let bullet = p
        .bullets
        .iter()
        .find(|b| b.bullet_index == index)
        .expect("the bullet has proposals");
    bullet
        .end_edges
        .iter()
        .find(|e| e.edge_id == edge)
        .expect("the Edge is proposed to end")
        .fingerprint
        .clone()
}

// ---- Checkpoints ---------------------------------------------------------------------------------

#[test]
fn opening_a_changed_world_checkpoints_it_and_opening_it_again_unchanged_does_not() {
    let _lock = lock();
    let root = tempdir().unwrap();
    start_clock(&root.path().join("checkpoints"));
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    create_node(&path, "Harasia").unwrap();

    assert!(
        taken(&checkpoint_on_open(&path)),
        "a changed World is checkpointed on open"
    );
    assert_eq!(
        checkpoint_on_open(&path),
        CheckpointOutcome::NotNeeded,
        "an unchanged World is not"
    );
    assert_eq!(list_checkpoints(&path).unwrap().len(), 1);

    create_node(&path, "Sapphire Empire").unwrap();
    assert!(
        taken(&checkpoint_on_open(&path)),
        "a change since the last Checkpoint is checkpointed on open"
    );
    assert_eq!(list_checkpoints(&path).unwrap().len(), 2);
}

#[test]
fn a_write_after_thirty_minutes_checkpoints_the_state_before_it_and_writes_inside_the_window_do_not(
) {
    let _lock = lock();
    let root = tempdir().unwrap();
    start_clock(&root.path().join("checkpoints"));
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    create_node(&path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&path)));
    let first = list_checkpoints(&path).unwrap()[0].id.clone();

    advance(10 * MINUTE);
    create_node(&path, "Inside the window").unwrap();
    assert_eq!(
        list_checkpoints(&path).unwrap().len(),
        1,
        "a write inside the window takes no Checkpoint"
    );

    advance(21 * MINUTE);
    create_node(&path, "After the window").unwrap();
    let list = list_checkpoints(&path).unwrap();
    assert_eq!(
        list.len(),
        2,
        "the first write after thirty minutes takes one"
    );
    let newest = checkpoint_file(&root.path().join("checkpoints"), &path, &list[0].id);
    assert_eq!(
        checkpoint_node_titles(&newest),
        s(&["Harasia", "Inside the window"]),
        "the Checkpoint holds the state before the write that triggered it"
    );
    assert_ne!(list[0].id, first);

    create_node(&path, "Straight after").unwrap();
    assert_eq!(
        list_checkpoints(&path).unwrap().len(),
        2,
        "the window restarts at the new Checkpoint"
    );
}

#[test]
fn closing_a_changed_world_checkpoints_it_and_clears_its_undo_history() {
    let _lock = lock();
    let root = tempdir().unwrap();
    start_clock(&root.path().join("checkpoints"));
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    create_node(&path, "Harasia").unwrap();
    assert!(history_labels(&path).unwrap().undo_label.is_some());

    assert!(
        taken(&close_world(&path)),
        "closing a changed World takes a Checkpoint"
    );
    assert_eq!(
        history_labels(&path).unwrap().undo_label,
        None,
        "closing clears the undo history"
    );
    assert_eq!(
        close_world(&path),
        CheckpointOutcome::NotNeeded,
        "closing again takes none"
    );
}

#[test]
fn only_the_newest_checkpoints_are_kept_at_the_retention_limit() {
    let _lock = lock();
    let root = tempdir().unwrap();
    let checkpoints = root.path().join("checkpoints");
    start_clock(&checkpoints);
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();

    // Twenty-one Checkpoints, each a change and then the interval, so every one is due.
    for i in 0..21 {
        create_node(&path, &format!("Node {i}")).unwrap();
        advance(31 * MINUTE);
        assert!(taken(&checkpoint_on_open(&path)), "Checkpoint {i} is taken");
    }
    assert_eq!(CHECKPOINT_LIMIT, 20, "the limit is twenty");
    let list = list_checkpoints(&path).unwrap();
    assert_eq!(list.len(), CHECKPOINT_LIMIT, "the twenty newest are kept");
    let folder = checkpoint_file(&checkpoints, &path, "x")
        .parent()
        .unwrap()
        .to_path_buf();
    let files = fs::read_dir(&folder)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "world")
        })
        .count();
    assert_eq!(
        files, CHECKPOINT_LIMIT,
        "the older files are gone from the folder too"
    );
    // The newest kept Checkpoint is the one after the last change: all twenty-one Nodes, the last one included.
    let newest = checkpoint_node_titles(&checkpoint_file(&checkpoints, &path, &list[0].id));
    assert_eq!(
        newest.len(),
        21,
        "the newest Checkpoint holds every Node written so far"
    );
    assert!(newest.contains(&"Node 20".to_string()));
}

#[test]
fn restoring_brings_back_an_older_version_clears_undo_and_still_works_after_the_file_is_moved() {
    let _lock = lock();
    let root = tempdir().unwrap();
    let checkpoints = root.path().join("checkpoints");
    start_clock(&checkpoints);
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    create_node(&path, "Harasia").unwrap();
    assert!(taken(&checkpoint_on_open(&path)));
    let old = list_checkpoints(&path).unwrap()[0].id.clone();

    advance(31 * MINUTE);
    create_node(&path, "Sapphire Empire").unwrap();
    assert!(taken(&checkpoint_on_open(&path)));
    create_node(&path, "Fenwick").unwrap();
    assert!(
        history_labels(&path).unwrap().undo_label.is_some(),
        "there is an undo step before the restore"
    );

    restore_checkpoint(&path, &old).unwrap();
    assert_eq!(
        titles(&path),
        s(&["Harasia"]),
        "the restored version has only what it had"
    );
    let history = history_labels(&path).unwrap();
    assert_eq!(
        history.undo_label, None,
        "restoring clears the undo history"
    );
    assert_eq!(history.redo_label, None);
    let after_restore = list_checkpoints(&path).unwrap();
    assert!(
        after_restore.len() >= 3,
        "the state before the restore is checkpointed first"
    );
    let pre_restore = after_restore[0].id.clone();

    // The World file is moved: its Checkpoints are found by the World identity in the file.
    let moved_dir = tempdir().unwrap();
    let moved = moved_dir.path().join("moved campaign.world");
    fs::rename(&path, &moved).unwrap();
    let ids =
        |list: &[world_engine::Checkpoint]| list.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    assert_eq!(
        ids(&list_checkpoints(&moved).unwrap()),
        ids(&after_restore),
        "the same Checkpoints after the move"
    );
    restore_checkpoint(&moved, &pre_restore).unwrap();
    assert_eq!(
        titles(&moved),
        s(&["Fenwick", "Harasia", "Sapphire Empire"]),
        "the pre-restore state brings the work back"
    );
}

#[test]
fn a_version_seven_world_is_checkpointed_before_it_is_upgraded_and_its_content_is_intact() {
    let _lock = lock();
    let root = tempdir().unwrap();
    let checkpoints = root.path().join("checkpoints");
    start_clock(&checkpoints);
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let king = create_node(&path, "King Aldric").unwrap().id;
    let mire = create_node(&path, "Lord Mire").unwrap().id;
    let rumored = create_edge(&path, king, mire, "is rumored to have funded", false)
        .unwrap()
        .id;
    set_edge_certainty(&path, rumored, Certainty::Rumor).unwrap();
    let served = create_edge(&path, mire, king, "served", false).unwrap().id;
    set_edge_time_state(&path, served, TimeState::Past).unwrap();
    set_node_text(&path, king, TextField::Hook, "The king of the realm.", None).unwrap();
    let before = snapshot(&path);
    let before_titles = titles(&path);

    // The fixture: a schema 7 World has no dismissal table and says so in its meta table.
    Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE dismissed_proposals; UPDATE meta SET value = '7' WHERE key = 'schema_version';")
        .unwrap();

    let info = open_world(&path).unwrap();
    assert_eq!(
        info.schema_version, 8,
        "the World is written at schema version 8"
    );
    // The first write into a changed World with no Checkpoint takes one too, so the upgrade's Checkpoint
    // is the newest of two; it is the one that holds the schema 7 file.
    let list = list_checkpoints(&path).unwrap();
    assert_eq!(
        list.len(),
        2,
        "a Checkpoint from the first changing write, and one before the upgrade"
    );
    let copy = checkpoint_file(&checkpoints, &path, &list[0].id);
    let version: String = Connection::open(&copy)
        .unwrap()
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        version, "7",
        "the Checkpoint holds the file as it was before the upgrade"
    );
    assert_eq!(checkpoint_node_titles(&copy), before_titles);

    assert_eq!(
        titles(&path),
        before_titles,
        "the Nodes are intact after the upgrade"
    );
    assert!(
        snapshot(&path) == before,
        "every row is intact after the upgrade"
    );
    assert_eq!(
        hood(&path, king, HopLimit::Hops(1), EdgeFilter::default()),
        s(&["King Aldric", "Lord Mire"])
    );
    assert_eq!(
        hood(&path, king, HopLimit::Hops(1), SHOW_PAST),
        s(&["King Aldric", "Lord Mire"])
    );
}
