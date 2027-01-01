//! Schema version 17 (ADR 0034, secrets-and-knowers ticket 01): each Node's secrets text becomes a secret of its own,
//! with nobody recorded as knowing it. No text is lost, split or guessed, nothing else in the World changes, a
//! Checkpoint is taken first, and an upgraded World has the shape of a new one.
mod support;

use std::path::{Path, PathBuf};
use support::links::entries;

use rusqlite::params;
use sha2::{Digest, Sha256};
use support::{
    add_edge, add_node, add_secret, assert_sound, columns, content, frozen_world, meta, open, rows,
    stored_secrets, use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_world, edges_of_node, get_node, list_checkpoints, open_world, restore_checkpoint,
    save_card, search_nodes, stale_embeddings, CardContent, RestoreChats, CURRENT_SCHEMA_VERSION,
};

fn frozen(version: u32) -> (TempDir, PathBuf) {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", version);
    (dir, path)
}

/// A Node of a World from before this version, with its secrets text as that version stored it.
fn node_with_text(path: &Path, title: &str, text: &str) -> i64 {
    let id = add_node(path, title);
    open(path)
        .execute(
            "UPDATE nodes SET secrets = ?1 WHERE id = ?2",
            params![text, id],
        )
        .unwrap();
    id
}

fn count(path: &Path, table: &str) -> i64 {
    open(path)
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn has_column(path: &Path, column: &str) -> bool {
    columns(path)
        .iter()
        .any(|c| c.starts_with(&format!("{column} ")))
}

/// What `columns` does not show: each table's primary key, foreign keys and indexes, and the triggers.
fn keys_and_indexes(path: &Path) -> Vec<String> {
    let conn = open(path);
    let mut out = rows(
        &conn,
        "SELECT 'trigger', name, tbl_name FROM sqlite_master WHERE type = 'trigger'",
    );
    for (what, sql) in [
        (
            "primary key",
            "SELECT m.name, i.name, i.pk FROM sqlite_master m, pragma_table_info(m.name) i
             WHERE m.type = 'table' AND i.pk > 0",
        ),
        (
            "foreign key",
            "SELECT m.name, f.\"from\", f.\"table\", f.\"to\", f.on_delete, f.on_update
             FROM sqlite_master m, pragma_foreign_key_list(m.name) f WHERE m.type = 'table'",
        ),
        (
            "index",
            "SELECT m.name, l.name, l.\"unique\", i.seqno, i.name
             FROM sqlite_master m, pragma_index_list(m.name) l, pragma_index_info(l.name) i
             WHERE m.type = 'table'",
        ),
    ] {
        out.extend(
            rows(&conn, sql)
                .into_iter()
                .map(|row| format!("{what} {row}")),
        );
    }
    out
}

/// The parts of the World this step has no business with. Columns are named, so a later column does not count.
fn untouched(path: &Path) -> Vec<Vec<String>> {
    let conn = open(path);
    [
        "SELECT id, title, hook, traits FROM nodes",
        "SELECT node_id, label_id FROM node_labels",
        "SELECT id, source, target, predicate, containment, from_mention, time_state, certainty FROM edges",
        "SELECT edge_id, node_id FROM edge_audiences",
        "SELECT node_id, start_year FROM node_dates",
        "SELECT session_node_id, fingerprint FROM dismissed_proposals",
        "SELECT id, body FROM conversations",
    ]
    .iter()
    .map(|sql| rows(&conn, sql))
    .collect()
}

#[test]
fn a_new_world_is_written_at_the_current_schema_with_the_secret_tables_and_no_text_column() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    let made: Vec<String> = columns(&path)
        .into_iter()
        .filter(|c| c.starts_with("secrets.") || c.starts_with("secret_knowers."))
        .collect();
    assert_eq!(
        made,
        [
            "secret_knowers.secret_id INTEGER not_null=1",
            "secret_knowers.node_id INTEGER not_null=1",
            "secrets.id INTEGER not_null=0",
            "secrets.node_id INTEGER not_null=1",
            "secrets.position INTEGER not_null=1",
            "secrets.text TEXT not_null=1",
            "secrets.known_by_scope TEXT not_null=1",
            "secrets.being_hidden INTEGER not_null=1",
        ]
    );
    assert!(!has_column(&path, "nodes.secrets"));
}

#[test]
fn each_nodes_text_becomes_one_secret_exactly_as_stored_that_nobody_knows() {
    let (_dir, path) = frozen(16);
    let guard = add_node(&path, "Boar Guard");
    let mention =
        format!("He reports to the @[Boar Guard](node:{guard}).\r\n\r\n- And lies.\nOften.");
    let texts = [
        mention.as_str(),
        "  Padded, with a tab\t and a last line break \n",
        "Zażółć, déjà vu, 王国の秘密, \u{1D507}",
        "It's \"quoted\"; DROP TABLE nodes; -- 100% \\ {}",
        "A broken @[mention](node:x) and one of nobody @[Gone](node:999)",
        "First secret.\n\nSecond secret?\n1. A list\n2. of things",
    ];
    let nodes: Vec<i64> = texts
        .iter()
        .enumerate()
        .map(|(i, text)| node_with_text(&path, &format!("Node {i}"), text))
        .collect();

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    for (&node, &text) in nodes.iter().zip(&texts) {
        let stored = stored_secrets(&path, node);
        assert_eq!(stored.len(), 1, "one secret for {text:?}: {stored:?}");
        assert_eq!(stored[0].text, text);
        assert_eq!(stored[0].position, 0);
        assert!(stored[0].knowers.is_empty());
        let card = get_node(&path, node).unwrap();
        let shown: Vec<&str> = card.secrets.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(shown, [text]);
        assert!(!get_node(&path, node).unwrap().stub);
    }
    assert_eq!(count(&path, "secrets"), texts.len() as i64);
    assert_eq!(count(&path, "secret_knowers"), 0);
    assert!(!has_column(&path, "nodes.secrets"));
}

#[test]
fn a_node_with_blank_text_gets_no_secret() {
    let (_dir, path) = frozen(16);
    let nodes: Vec<i64> = ["", " ", "\n\t \r\n", "\u{a0}"]
        .iter()
        .map(|text| node_with_text(&path, "Blank", text))
        .collect();

    open_world(&path).unwrap();

    assert_eq!(count(&path, "secrets"), 0);
    for node in nodes {
        let node = get_node(&path, node).unwrap();
        assert!(node.secrets.is_empty());
        assert!(node.stub, "a Node with a title and nothing else is a Stub");
    }
}

#[test]
fn a_checkpoint_of_the_old_file_is_taken_first() {
    let (_dir, path) = frozen(16);
    let duke = node_with_text(&path, "Duke Perrin", "He is a changeling.");

    open_world(&path).unwrap();

    let checkpoints = list_checkpoints(&path).unwrap();
    assert_eq!(checkpoints.len(), 1);
    let copy = use_temp_checkpoints()
        .join(meta(&path, "world_id"))
        .join(format!("{}.world", checkpoints[0].id));
    assert_eq!(meta(&copy, "schema_version"), "16");
    let text: String = open(&copy)
        .query_row("SELECT secrets FROM nodes WHERE id = ?1", [duke], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(text, "He is a changeling.");
}

#[test]
fn restoring_a_checkpoint_from_before_the_upgrade_upgrades_it_again() {
    let (_dir, path) = frozen(16);
    let duke = node_with_text(&path, "Duke Perrin", "He is a changeling.");
    open_world(&path).unwrap();
    let checkpoint = list_checkpoints(&path)
        .unwrap()
        .first()
        .expect("the upgrade took a Checkpoint")
        .id
        .clone();
    let mut rewritten = entries(&path, duke);
    rewritten[0].text = "Rewritten.".into();
    save_card(
        &path,
        duke,
        CardContent {
            title: "Duke Perrin".into(),
            secrets: rewritten,
            ..Default::default()
        },
        None,
    )
    .unwrap();

    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    assert_eq!(
        get_node(&path, duke).unwrap().secrets[0].text,
        "He is a changeling."
    );
    assert_eq!(stored_secrets(&path, duke).len(), 1);
}

#[test]
fn running_the_step_twice_changes_nothing() {
    let (_dir, path) = frozen(16);
    let silas = add_node(&path, "Silas Quint");
    let duke = node_with_text(&path, "Duke Perrin", " He is a changeling. ");
    node_with_text(&path, "Lady Ysra", "");
    open_world(&path).unwrap();
    // What the DM recorded since must survive a second run too.
    add_secret(&path, duke, 1, "He gambles.", &[silas]);
    let upgraded = content(&path);
    let shape = columns(&path);

    open_world(&path).unwrap();
    assert_eq!(content(&path), upgraded, "opening again");

    open(&path)
        .execute(
            "UPDATE meta SET value = '16' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    assert_eq!(
        open_world(&path).unwrap().schema_version,
        CURRENT_SCHEMA_VERSION
    );
    assert_eq!(content(&path), upgraded, "running the step again");
    assert_eq!(columns(&path), shape);
}

#[test]
fn an_upgraded_world_has_the_tables_columns_keys_and_indexes_of_a_new_one() {
    let (dir, path) = frozen(16);
    node_with_text(&path, "Duke Perrin", "He is a changeling.");
    open_world(&path).unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();

    assert_eq!(columns(&path), columns(&new_path));
    assert_eq!(keys_and_indexes(&path), keys_and_indexes(&new_path));
    let conn = open(&new_path);
    assert_eq!(
        rows(
            &conn,
            "SELECT \"from\", \"table\", on_delete FROM pragma_foreign_key_list('secrets')
             UNION ALL
             SELECT \"from\", \"table\", on_delete FROM pragma_foreign_key_list('secret_knowers')"
        ),
        [
            r#"Text("node_id")|Text("nodes")|Text("CASCADE")"#,
            r#"Text("node_id")|Text("nodes")|Text("CASCADE")"#,
            r#"Text("secret_id")|Text("secrets")|Text("CASCADE")"#,
        ]
    );
    assert_eq!(
        rows(
            &conn,
            "SELECT pk, name FROM pragma_table_info('secret_knowers') WHERE pk > 0"
        ),
        [
            r#"Integer(1)|Text("secret_id")"#,
            r#"Integer(2)|Text("node_id")"#
        ]
    );
}

#[test]
fn a_frozen_version_seventeen_world_upgrades_to_the_same_tables_and_columns_as_a_new_world() {
    // The fixture is the version 17 file as it was left on disk. Upgrading it must reach the same shape as a new World.
    let (dir, path) = frozen(17);
    open_world(&path).unwrap();
    let new_path = dir.path().join("new.world");
    create_world(&new_path, "Eldermarch").unwrap();

    assert_eq!(
        columns(&path),
        columns(&new_path),
        "the frozen fixture drifted from what the engine creates"
    );
}

#[test]
fn the_step_leaves_the_rest_of_the_world_alone_and_the_file_sound() {
    let (_dir, path) = frozen(16);
    let guard = add_node(&path, "Boar Guard");
    add_node(&path, "Removed later");
    let duke = node_with_text(&path, "Duke Perrin", "He is a changeling.");
    let edge = add_edge(&path, duke, guard, "commands", false);
    open(&path)
        .execute_batch(&format!(
            "DELETE FROM nodes WHERE title = 'Removed later';
             UPDATE nodes SET hook = 'Lord of the marches.', traits = '[\"Rides a grey horse\"]' WHERE id = {duke};
             INSERT INTO node_labels (node_id, label_id) SELECT {duke}, id FROM labels WHERE name = 'Person';
             INSERT INTO edge_audiences (edge_id, node_id) VALUES ({edge}, {guard});
             INSERT INTO node_dates (node_id, start_year) VALUES ({duke}, 412);
             INSERT INTO dismissed_proposals (session_node_id, fingerprint) VALUES ({duke}, 'f');
             INSERT INTO conversations (id, created_ms, updated_ms, title, turns, read_secrets, body)
               VALUES ('c1', 1, 1, 'Who?', 1, 0, '{{}}');"
        ))
        .unwrap();
    let before = untouched(&path);

    assert_eq!(
        open_world(&path).unwrap().schema_version,
        CURRENT_SCHEMA_VERSION
    );

    assert_eq!(untouched(&path), before);
    assert_sound(&path);
    let hits = search_nodes(&path, "Perrin", None).unwrap();
    assert_eq!(hits.first().map(|h| h.id), Some(duke));
}

#[test]
fn older_worlds_go_all_the_way_up_with_their_text() {
    // Version 3 is the oldest with Nodes.
    for version in [3, 12] {
        let (_dir, path) = frozen(version);
        let guard = add_node(&path, "Boar Guard");
        let text = format!(" He reports to the @[Boar Guard](node:{guard}).\nEvery week. ");
        let duke = node_with_text(&path, "Duke Perrin", &text);

        let info = open_world(&path).unwrap();

        assert_eq!(
            info.schema_version, CURRENT_SCHEMA_VERSION,
            "from version {version}"
        );
        let stored = stored_secrets(&path, duke);
        assert_eq!(stored.len(), 1, "from version {version}");
        assert_eq!(stored[0].text, text, "from version {version}");
        assert!(stored[0].knowers.is_empty(), "from version {version}");
        assert!(stored_secrets(&path, guard).is_empty());
        assert!(!has_column(&path, "nodes.secrets"), "from {version}");
        assert_sound(&path);
    }
}

#[test]
fn a_mention_in_an_upgraded_secret_still_follows_a_rename_and_keeps_its_edge() {
    let (_dir, path) = frozen(16);
    let guard = add_node(&path, "Boar Guard");
    let duke = node_with_text(
        &path,
        "Duke Perrin",
        &format!("He reports to the @[Boar Guard](node:{guard})."),
    );
    let edge = add_edge(&path, duke, guard, "is mentioned", false);
    open(&path)
        .execute("UPDATE edges SET from_mention = 1 WHERE id = ?1", [edge])
        .unwrap();
    open_world(&path).unwrap();

    let rename = |title: &str| CardContent {
        title: title.into(),
        secrets: entries(&path, guard),
        ..Default::default()
    };
    save_card(&path, guard, rename("Wolf Guard"), None).unwrap();

    assert_eq!(
        stored_secrets(&path, duke)[0].text,
        format!("He reports to the @[Wolf Guard](node:{guard}).")
    );
    let edges = edges_of_node(&path, duke).unwrap();
    assert_eq!(edges.iter().map(|e| e.edge.id).collect::<Vec<_>>(), [edge]);
}

#[test]
fn the_upgrade_leaves_every_vector_fresh() {
    // One secret reads in the text as the old field did, so a World is not embedded again for the upgrade.
    let (_dir, path) = frozen(16);
    let duke = node_with_text(&path, "Duke Perrin", "He is a changeling.");
    for (kind, text) in [
        ("public", "Duke Perrin"),
        ("full", "Duke Perrin\nDM Secrets: He is a changeling."),
    ] {
        let hash: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        open(&path)
            .execute(
                "INSERT INTO node_vectors (node_id, kind, model, content_hash, vector)
                 VALUES (?1, ?2, 'model', ?3, x'00')",
                params![duke, kind, hash],
            )
            .unwrap();
    }

    assert_eq!(
        open_world(&path).unwrap().schema_version,
        CURRENT_SCHEMA_VERSION
    );

    assert_eq!(stale_embeddings(&path, "model").unwrap(), []);
}
