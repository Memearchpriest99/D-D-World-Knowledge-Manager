//! The Secret Label in an upgraded World (ADR 0034, secrets-and-knowers ticket 04): a DM's own Label of that name becomes
//! the built-in one on the same Nodes, and the upgrade says how many Nodes are now secret.
mod support;

use std::path::{Path, PathBuf};

use rusqlite::params;
use support::{
    add_label, add_node, assert_sound, columns, content, frozen_world, label_id, label_node, open,
    rows, stored_node_knowers, use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_world, get_node, hidden_in_view, list_checkpoints, list_labels, list_nodes, open_world,
    restore_checkpoint, set_node_knowers, EdgeFilter, Label, RestoreChats, WorldInfo,
};

const ONE_NODE: &str = "1 Node with your own Secret Label is now secret. Nobody is recorded as knowing it, so View as hides it until you fill in its Known by list.";
const TWO_NODES: &str = "2 Nodes with your own Secret Label are now secret. Nobody is recorded as knowing them, so View as hides them until you fill in their Known by lists.";

/// A World from before the Secret Label.
fn old_world() -> (TempDir, PathBuf) {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 16);
    (dir, path)
}

fn secret_labels(path: &Path) -> Vec<Label> {
    list_labels(path)
        .unwrap()
        .into_iter()
        .filter(|l| l.name.eq_ignore_ascii_case("secret"))
        .collect()
}

/// The upgrade notes about the Secret Label. Other notes (the backup) are not this test's business.
fn notes(info: &WorldInfo) -> Vec<&str> {
    info.upgrade_notes
        .iter()
        .map(String::as_str)
        .filter(|n| n.to_lowercase().contains("secret"))
        .collect()
}

#[test]
fn a_world_without_such_a_label_gets_it_on_no_node_and_with_no_note() {
    let (_dir, path) = old_world();
    let duke = add_node(&path, "Duke Perrin");
    label_node(&path, duke, label_id(&path, "Person"));
    let ruin = add_label(&path, "Secret Society");
    label_node(&path, duke, ruin);

    let info = open_world(&path).unwrap();

    assert_eq!(notes(&info), [] as [&str; 0]);
    let labels = secret_labels(&path);
    assert_eq!(labels.len(), 1);
    assert_eq!(
        (labels[0].name.as_str(), labels[0].builtin),
        ("Secret", true)
    );
    assert!(!get_node(&path, duke).unwrap().secret);
}

#[test]
fn a_label_named_secret_in_any_case_becomes_the_built_in_one_on_the_same_nodes() {
    for name in ["Secret", "secret", "SECRET", "sEcReT"] {
        let (_dir, path) = old_world();
        let cult = add_node(&path, "The Cult");
        let mill = add_node(&path, "The Mill");
        let duke = add_node(&path, "Duke Perrin");
        let own = add_label(&path, name);
        for node in [cult, mill] {
            label_node(&path, node, own);
        }
        label_node(&path, cult, label_id(&path, "Faction"));
        label_node(&path, duke, label_id(&path, "Person"));
        // The DM's Label was in a Tier, and stays there.
        open(&path)
            .execute(
                "INSERT INTO tier_labels (label_id, tier_id) SELECT ?1, MIN(id) FROM tiers",
                params![own],
            )
            .unwrap();
        let links = "SELECT node_id, label_id FROM node_labels";
        let tiers = "SELECT label_id, tier_id FROM tier_labels";
        let before = (rows(&open(&path), links), rows(&open(&path), tiers));

        let info = open_world(&path).unwrap();

        assert_eq!(notes(&info), [TWO_NODES], "{name}");
        assert_eq!(
            secret_labels(&path),
            [Label {
                id: own,
                name: "Secret".into(),
                builtin: true
            }],
            "{name}"
        );
        let after = (rows(&open(&path), links), rows(&open(&path), tiers));
        assert_eq!(after, before, "{name}");
        for node in [cult, mill] {
            let node = get_node(&path, node).unwrap();
            assert!(node.secret, "{name}");
            assert_eq!(node.knowers, [], "nobody is guessed to know it");
        }
        assert!(!get_node(&path, duke).unwrap().secret);
        assert_sound(&path);
    }
}

#[test]
fn the_note_counts_nodes_and_there_is_none_when_the_label_is_on_no_node() {
    let (_dir, path) = old_world();
    let own = add_label(&path, "secret");
    assert_eq!(notes(&open_world(&path).unwrap()), [] as [&str; 0]);
    assert_eq!(secret_labels(&path)[0].id, own);

    let (_dir, path) = old_world();
    let cult = add_node(&path, "The Cult");
    let own = add_label(&path, "secret");
    label_node(&path, cult, own);
    assert_eq!(notes(&open_world(&path).unwrap()), [ONE_NODE]);
}

#[test]
fn an_upgraded_world_cannot_hold_two_labels_named_secret() {
    // Several such Labels cannot be: every version that has Labels keeps their names unique whatever the letter case.
    // So the upgrade always takes over at most one, and no Node is left with an unlabelled secret.
    let (_dir, path) = old_world();
    add_label(&path, "secret");
    for name in ["Secret", "SECRET", "secret"] {
        let second = open(&path).execute(
            "INSERT INTO labels (name, builtin) VALUES (?1, 0)",
            params![name],
        );
        assert!(second.is_err(), "the file accepted a second Label {name}");
    }
}

#[test]
fn view_as_hides_the_taken_over_nodes_from_everyone_at_once() {
    let (_dir, path) = old_world();
    let cult = add_node(&path, "The Cult");
    let duke = add_node(&path, "Duke Perrin");
    let own = add_label(&path, "secret");
    label_node(&path, cult, own);
    open_world(&path).unwrap();

    let view = EdgeFilter {
        audience: Some(duke),
        ..EdgeFilter::default()
    };
    assert_eq!(hidden_in_view(&path, view).unwrap().node_ids, [cult]);
}

#[test]
fn running_the_step_again_keeps_the_label_and_the_lists_and_says_nothing() {
    let (_dir, path) = old_world();
    let cult = add_node(&path, "The Cult");
    let duke = add_node(&path, "Duke Perrin");
    let own = add_label(&path, "secret");
    label_node(&path, cult, own);
    open_world(&path).unwrap();
    set_node_knowers(&path, cult, &[duke]).unwrap();
    let upgraded = content(&path);

    let again = open_world(&path).unwrap();
    assert_eq!(notes(&again), [] as [&str; 0], "opening again");
    open(&path)
        .execute(
            "UPDATE meta SET value = '16' WHERE key = 'schema_version'", // schema-guard: frozen (the step before this one)
            [],
        )
        .unwrap();
    let rerun = open_world(&path).unwrap();

    assert_eq!(notes(&rerun), [] as [&str; 0], "running the step again");
    assert_eq!(content(&path), upgraded);
}

#[test]
fn restoring_a_checkpoint_from_before_the_upgrade_takes_the_label_over_again() {
    let (_dir, path) = old_world();
    let cult = add_node(&path, "The Cult");
    let own = add_label(&path, "secret");
    label_node(&path, cult, own);
    open_world(&path).unwrap();
    let checkpoint = list_checkpoints(&path).unwrap()[0].id.clone();
    set_node_knowers(&path, cult, &[cult]).unwrap();

    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    let node = get_node(&path, cult).unwrap();
    assert!(node.secret);
    assert_eq!(node.knowers, []);
}

#[test]
fn worlds_from_before_labels_or_tiers_get_the_label_too() {
    for version in [3, 6, 12] {
        use_temp_checkpoints();
        let dir = tempdir().unwrap();
        let path = frozen_world(dir.path(), "campaign", version);
        add_node(&path, "Duke Perrin");
        open_world(&path).unwrap();
        assert_eq!(secret_labels(&path).len(), 1, "from {version}");
        assert!(list_nodes(&path).unwrap().iter().all(|n| !n.secret));
    }
}

#[test]
fn new_upgraded_and_frozen_worlds_keep_who_knows_a_node_in_the_same_table() {
    let (dir, upgraded) = old_world();
    open_world(&upgraded).unwrap();
    let fresh = dir.path().join("fresh.world");
    create_world(&fresh, "Eldermarch").unwrap();
    let frozen = frozen_world(dir.path(), "frozen", 17);

    for path in [&upgraded, &fresh, &frozen] {
        let made: Vec<String> = columns(path)
            .into_iter()
            .filter(|c| c.starts_with("node_knowers."))
            .collect();
        assert_eq!(
            made,
            [
                "node_knowers.node_id INTEGER not_null=1",
                "node_knowers.knower_id INTEGER not_null=1",
            ]
        );
        let conn = open(path);
        assert_eq!(
            rows(
                &conn,
                "SELECT \"from\", \"table\", on_delete FROM pragma_foreign_key_list('node_knowers')"
            ),
            [
                r#"Text("knower_id")|Text("nodes")|Text("CASCADE")"#,
                r#"Text("node_id")|Text("nodes")|Text("CASCADE")"#,
            ]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT pk, name FROM pragma_table_info('node_knowers') WHERE pk > 0"
            ),
            [
                r#"Integer(1)|Text("node_id")"#,
                r#"Integer(2)|Text("knower_id")"#
            ]
        );
        assert_eq!(
            rows(
                &conn,
                "SELECT name, builtin FROM labels WHERE name = 'Secret'"
            ),
            [r#"Text("Secret")|Integer(1)"#]
        );
    }
    assert!(stored_node_knowers(&fresh, 1).is_empty());
}
