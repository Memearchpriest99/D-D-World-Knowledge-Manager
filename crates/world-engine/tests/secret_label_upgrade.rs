//! A DM's own Label named Secret, made before the app had one (ADR 0034). Version 17 took it over as the built-in Label of
//! secret Nodes, and version 19 takes that Label away again (known-by ticket 06). So a World from before version 17 ends
//! with those Nodes known to nobody, and keeps the Label only for a Tier. What version 19 does with the built-in Label is
//! in `schema_v19.rs`.
mod support;

use std::path::{Path, PathBuf};

use rusqlite::params;
use support::links::{hidden_by, only, sent_back};
use support::{
    add_label, add_node, assert_sound, columns, content, frozen_world, label_id, label_node, open,
    rows, stored_node_known_by, use_temp_checkpoints,
};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_label, create_world, delete_label, get_node, hidden_in_view, list_checkpoints,
    list_labels, open_world, restore_checkpoint, set_node_known_by, unassign_label_from_tier,
    EdgeFilter, KnownByLevel, Label, RestoreChats, WorldInfo,
};

const ONE_NODE: &str =
    "1 Node is now Unknown: nobody in the World knows it, so View as leaves it out.";
const TWO_NODES: &str =
    "2 Nodes are now Unknown: nobody in the World knows them, so View as leaves them out.";
const GONE: &str =
    "The Secret Label is gone. Who knows a Node is now set on its card, under Known by.";
const KEPT: &str = "The Secret Label stays as an ordinary Label, because a Tier uses it. Who knows a Node is now set on its card, under Known by.";

/// A World from before the built-in Secret Label.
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

fn labels_of(path: &Path, node: i64) -> Vec<String> {
    let labels = get_node(path, node).unwrap().labels;
    labels.into_iter().map(|l| l.name).collect()
}

/// Everything the DM is told. No note of version 17 says that a Node is secret: version 19 makes it Unknown in the same
/// upgrade, and says so once.
fn notes(info: &WorldInfo) -> Vec<&str> {
    info.upgrade_notes.iter().map(String::as_str).collect()
}

/// Puts a Label in the first Tier.
fn in_a_tier(path: &Path, label: i64) {
    open(path)
        .execute(
            "INSERT INTO tier_labels (label_id, tier_id) SELECT ?1, MIN(id) FROM tiers",
            params![label],
        )
        .unwrap();
}

#[track_caller]
fn assert_known_to_nobody(path: &Path, node: i64) {
    let nobody = ("nobody".to_string(), 0, vec![]);
    assert_eq!(
        stored_node_known_by(path, node),
        nobody,
        "nobody is guessed"
    );
    let known = get_node(path, node).unwrap().known_by.unwrap();
    assert_eq!(known.level, KnownByLevel::Unknown);
}

#[test]
fn a_world_without_such_a_label_has_no_secret_node_and_no_note() {
    let (_dir, path) = old_world();
    let duke = add_node(&path, "Duke Perrin");
    label_node(&path, duke, label_id(&path, "Person"));
    label_node(&path, duke, add_label(&path, "Secret Society"));

    let info = open_world(&path).unwrap();

    assert_eq!(notes(&info), [] as [&str; 0]);
    assert_eq!(secret_labels(&path), []);
    assert_eq!(labels_of(&path, duke), ["Person", "Secret Society"]);
    let public = ("everyone".to_string(), 0, vec![]);
    assert_eq!(stored_node_known_by(&path, duke), public);
}

#[test]
fn the_nodes_of_the_dms_own_secret_label_are_known_to_nobody_and_the_label_goes() {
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

        let info = open_world(&path).unwrap();

        assert_eq!(notes(&info), [TWO_NODES, GONE], "{name}");
        assert_eq!(secret_labels(&path), [], "{name}");
        for node in [cult, mill] {
            assert_known_to_nobody(&path, node);
        }
        assert_eq!(labels_of(&path, cult), ["Faction"], "{name}");
        assert_eq!(labels_of(&path, mill), ["Unsorted"], "{name}");
        let public = ("everyone".to_string(), 0, vec![]);
        assert_eq!(stored_node_known_by(&path, duke), public);
        assert_sound(&path);
    }
}

#[test]
fn the_dms_own_secret_label_stays_for_a_tier_and_is_theirs_again() {
    for name in ["Secret", "secret"] {
        let (_dir, path) = old_world();
        let cult = add_node(&path, "The Cult");
        let own = add_label(&path, name);
        label_node(&path, cult, own);
        in_a_tier(&path, own);
        let links = "SELECT node_id, label_id FROM node_labels";
        let tiers = "SELECT label_id, tier_id FROM tier_labels";
        let before = (rows(&open(&path), links), rows(&open(&path), tiers));

        let told = open_world(&path).unwrap();
        assert_eq!(notes(&told), [ONE_NODE, KEPT], "{name}");

        let after = (rows(&open(&path), links), rows(&open(&path), tiers));
        assert_eq!(after, before, "{name}");
        let kept = Label {
            id: own,
            name: "Secret".into(),
            builtin: false,
        };
        assert_eq!(secret_labels(&path), [kept], "{name}");
        assert_known_to_nobody(&path, cult);
        // Once it is on no Node they can delete it, as any Label of their own.
        unassign_label_from_tier(&path, own).unwrap();
        let faction = label_id(&path, "Faction");
        world_engine::set_node_labels(&path, cult, &[faction]).unwrap();
        delete_label(&path, own).unwrap();
        assert_known_to_nobody(&path, cult);
        assert_sound(&path);
    }
}

#[test]
fn the_dm_is_told_that_their_label_is_gone_even_when_it_was_on_no_node() {
    let (_dir, path) = old_world();
    add_label(&path, "secret");
    assert_eq!(notes(&open_world(&path).unwrap()), [GONE]);
    assert_eq!(secret_labels(&path), []);
}

#[test]
fn an_upgraded_world_cannot_hold_two_labels_named_secret() {
    // Every version that has Labels keeps their names unique whatever the letter case. So the upgrade always takes over at
    // most one, and no Node is left with an unlabelled secret.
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
fn view_as_hides_those_nodes_from_everyone_at_once() {
    let (_dir, path) = old_world();
    let cult = add_node(&path, "The Cult");
    let duke = add_node(&path, "Duke Perrin");
    label_node(&path, cult, add_label(&path, "secret"));
    open_world(&path).unwrap();

    for audience in [cult, duke] {
        let view = EdgeFilter {
            audience: Some(audience),
            ..EdgeFilter::default()
        };
        assert_eq!(hidden_in_view(&path, view).unwrap().node_ids, [cult]);
    }
}

#[test]
fn running_every_step_again_keeps_who_knows_the_nodes_and_says_nothing() {
    let (_dir, path) = old_world();
    let cult = add_node(&path, "The Cult");
    let duke = add_node(&path, "Duke Perrin");
    label_node(&path, cult, add_label(&path, "secret"));
    open_world(&path).unwrap();
    set_node_known_by(&path, cult, only(&[duke])).unwrap();
    let upgraded = content(&path);

    let again = open_world(&path).unwrap();
    assert_eq!(notes(&again), [] as [&str; 0], "opening again");
    open(&path)
        .execute(
            "UPDATE meta SET value = '16' WHERE key = 'schema_version'", // schema-guard: frozen (the step before the Label)
            [],
        )
        .unwrap();
    let rerun = open_world(&path).unwrap();

    assert_eq!(notes(&rerun), [] as [&str; 0], "running the steps again");
    assert_eq!(content(&path), upgraded);
}

#[test]
fn restoring_a_checkpoint_from_before_the_upgrade_takes_the_label_over_again() {
    let (_dir, path) = old_world();
    let cult = add_node(&path, "The Cult");
    label_node(&path, cult, add_label(&path, "secret"));
    open_world(&path).unwrap();
    let checkpoint = list_checkpoints(&path).unwrap()[0].id.clone();
    let known = set_node_known_by(&path, cult, hidden_by(&[cult])).unwrap();
    assert_eq!(sent_back(&known), hidden_by(&[cult]));
    create_label(&path, "Secret").unwrap();

    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_known_to_nobody(&path, cult);
    assert_eq!(secret_labels(&path), []);
}

#[test]
fn new_upgraded_and_frozen_worlds_keep_the_knowers_of_a_node_in_the_same_table() {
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
    }
}
