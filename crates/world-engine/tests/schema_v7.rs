//! Schema version 7 (ADR 0017): the upgrade from a version 6 World, the built-in World Label, the default
//! Tiers, the containment repair and the pre-upgrade copy. Fixtures are frozen old-schema Worlds from `support`.
mod support;

use std::fs;
use std::path::Path;

use support::{
    add_edge, add_label, add_node, frozen_world, label_id, label_node, use_temp_checkpoints,
    DEFAULT_TIERS_AT_V7,
};
use tempfile::tempdir;
use world_engine::{
    create_world, get_edge, get_node, list_labels, list_tiers, open_world, CURRENT_SCHEMA_VERSION,
};

fn assert_default_tiers(path: &Path) {
    let tiers = list_tiers(path).unwrap();
    let names: Vec<&str> = tiers.iter().map(|t| t.name.as_str()).collect();
    let expected: Vec<&str> = DEFAULT_TIERS_AT_V7.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, expected, "the Tiers are in height order");
    for (position, (tier, (_, labels))) in tiers.iter().zip(DEFAULT_TIERS_AT_V7.iter()).enumerate()
    {
        assert_eq!(tier.position as usize, position);
        assert_eq!(
            tier.colour_slot as usize, position,
            "each Tier has its own colour slot"
        );
        let mut got: Vec<&str> = tier.labels.iter().map(|l| l.name.as_str()).collect();
        got.sort();
        let mut want: Vec<&str> = labels.to_vec();
        want.sort();
        assert_eq!(got, want, "default Labels of {}", tier.name);
    }
}

#[test]
fn a_new_world_has_the_default_tiers_with_their_labels() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Eldermarch").unwrap();

    assert_default_tiers(&path);
}

#[test]
fn an_upgraded_version_six_world_gets_the_default_tiers_and_the_built_in_world_label() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 6);

    open_world(&path).unwrap();

    assert_default_tiers(&path);
    let world = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "World")
        .expect("World label");
    assert!(world.builtin);
}

#[test]
fn a_custom_world_label_is_adopted_as_the_built_in_one_with_its_node_assignments_intact() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 6);
    let custom_id = add_label(&path, "world");
    let city_id = label_id(&path, "City");
    let node_id = add_node(&path, "The Old Capital");
    label_node(&path, node_id, custom_id);
    label_node(&path, node_id, city_id);

    open_world(&path).expect("a version 6 World should upgrade on open");

    let labels = list_labels(&path).unwrap();
    let worlds: Vec<_> = labels
        .iter()
        .filter(|l| l.name.eq_ignore_ascii_case("world"))
        .collect();
    assert_eq!(worlds.len(), 1, "no duplicate World Label is created");
    assert_eq!(worlds[0].id, custom_id, "the adopted Label keeps its id");
    assert!(worlds[0].builtin, "the adopted Label becomes built in");
    let node = get_node(&path, node_id).unwrap();
    let names: Vec<&str> = node.labels.iter().map(|l| l.name.as_str()).collect();
    assert!(
        names.contains(&"World"),
        "the Node keeps its World assignment, got {names:?}"
    );
    assert!(
        names.contains(&"City"),
        "the Node keeps its other assignments, got {names:?}"
    );
}

#[test]
fn a_containment_loop_in_an_older_world_becomes_a_plain_link_and_is_reported() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 6);
    let alder = add_node(&path, "Alder");
    let birch = add_node(&path, "Birch");
    let cedar = add_node(&path, "Cedar");
    // Alder is in Birch, Birch is in Cedar, so Cedar may not be in Alder (edge 3 closes the loop).
    // Edge 4 is a shortcut (Alder in Cedar directly) and must survive.
    add_edge(&path, alder, birch, "located in", true);
    add_edge(&path, birch, cedar, "located in", true);
    add_edge(&path, cedar, alder, "located in", true);
    add_edge(&path, alder, cedar, "located in", true);

    let info = open_world(&path).expect("a version 6 World with a loop should upgrade");

    assert!(get_edge(&path, 1).unwrap().containment);
    assert!(get_edge(&path, 2).unwrap().containment);
    assert!(
        !get_edge(&path, 3).unwrap().containment,
        "the later loop-closing Edge is demoted"
    );
    assert!(
        get_edge(&path, 4).unwrap().containment,
        "a shortcut is not a loop and stays"
    );
    let loop_notes: Vec<&String> = info
        .upgrade_notes
        .iter()
        .filter(|n| n.contains("containment loop"))
        .collect();
    assert_eq!(
        loop_notes.len(),
        1,
        "one report line per demoted Edge, got {:?}",
        info.upgrade_notes
    );
    assert!(
        loop_notes[0].contains("Edge 3"),
        "the report names the Edge by id: {}",
        loop_notes[0]
    );
    assert!(
        loop_notes[0].contains("Cedar") && loop_notes[0].contains("Alder"),
        "and both Node titles: {}",
        loop_notes[0]
    );
}

#[test]
fn upgrading_a_version_six_world_keeps_a_pre_v7_copy_of_the_original_file() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 6);
    let original = fs::read(&path).unwrap();

    open_world(&path).expect("a version 6 World should upgrade on open");

    let backup = dir.path().join("campaign.world.pre-v7.bak");
    assert_eq!(
        fs::read(&backup).expect("the backup copy should exist"),
        original
    );
}

#[test]
fn an_existing_pre_v7_backup_is_never_overwritten_and_the_copy_takes_the_next_free_name() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 6);
    let original = fs::read(&path).unwrap();
    let first = dir.path().join("campaign.world.pre-v7.bak");
    fs::write(&first, b"an earlier backup").unwrap();

    open_world(&path).expect("a version 6 World should upgrade on open");

    assert_eq!(
        fs::read(&first).unwrap(),
        b"an earlier backup",
        "the earlier backup is untouched"
    );
    let second = dir.path().join("campaign.world.pre-v7-2.bak");
    assert_eq!(
        fs::read(&second).expect("the copy takes the next free name"),
        original
    );
}

#[test]
fn a_brand_new_world_and_an_already_current_world_make_no_backup() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Eldermarch").unwrap();
    open_world(&path).unwrap();

    let backups: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".bak"))
        .collect();
    assert!(
        backups.is_empty(),
        "no backup for a new or current World, got {backups:?}"
    );
    assert_eq!(
        open_world(&path).unwrap().schema_version,
        CURRENT_SCHEMA_VERSION
    );
}
