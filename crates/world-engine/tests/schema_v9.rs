//! Schema version 9 (ticket 03): the upgrade seeds the built-in default Label and gives it to every bare Node.
mod support;

use std::path::Path;

use support::{add_label, add_node, frozen_world, label_node, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{create_world, get_node, list_labels, open_world, CURRENT_SCHEMA_VERSION};

const DEFAULT_LABEL: &str = "Unsorted";

fn names_of(path: &Path, id: i64) -> Vec<String> {
    get_node(path, id)
        .unwrap()
        .labels
        .into_iter()
        .map(|l| l.name)
        .collect()
}

#[test]
fn the_current_schema_is_version_nine_and_a_new_world_seeds_the_default_label() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    let info = create_world(&path, "Eldermarch").unwrap();

    assert_eq!(CURRENT_SCHEMA_VERSION, 9);
    assert_eq!(info.schema_version, 9);
    let default = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == DEFAULT_LABEL)
        .expect("a new World has the default Label");
    assert!(default.builtin);
}

#[test]
fn a_version_eight_world_gives_the_default_label_to_bare_nodes_only() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 8);
    let bare = add_node(&path, "The Old Inn");
    let person_node = add_node(&path, "Mara Vell");
    let person = support::label_id(&path, "Person");
    label_node(&path, person_node, person);

    let info = open_world(&path).expect("a version 8 World should upgrade on open");

    assert_eq!(info.schema_version, 9);
    assert_eq!(names_of(&path, bare), vec![DEFAULT_LABEL]);
    assert_eq!(names_of(&path, person_node), vec!["Person"]);
}

#[test]
fn a_custom_label_named_like_the_default_is_taken_over_with_its_assignments() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 8);
    let custom = add_label(&path, "unsorted");
    let tagged = add_node(&path, "The Gilded Hand");
    label_node(&path, tagged, custom);

    open_world(&path).expect("a version 8 World should upgrade on open");

    let matching: Vec<_> = list_labels(&path)
        .unwrap()
        .into_iter()
        .filter(|l| l.name.eq_ignore_ascii_case(DEFAULT_LABEL))
        .collect();
    assert_eq!(matching.len(), 1, "one Label keeps the default's name");
    assert_eq!(matching[0].id, custom, "the custom Label keeps its id");
    assert!(matching[0].builtin, "and becomes built in");
    assert_eq!(names_of(&path, tagged), vec![DEFAULT_LABEL]);
}
