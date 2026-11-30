use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_label, create_node, create_world, get_node, list_labels, list_nodes,
    list_nodes_with_label, open_world, set_node_labels, update_node, EngineError, NodeContent,
};

const CORE_LABELS: [&str; 15] = [
    "Planet",
    "Continent",
    "Country",
    "Kingdom",
    "City",
    "Town/Village",
    "Dungeon/POI",
    "Person",
    "Family",
    "Faction",
    "Pantheon/God",
    "Magic System",
    "Artifact/Object",
    "Historical Event/War",
    "Session Log",
];

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn label_id(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no label named {name}"))
        .id
}

fn names_of(node: &world_engine::Node) -> Vec<String> {
    node.labels.iter().map(|l| l.name.clone()).collect()
}

#[test]
fn a_new_world_has_the_fifteen_built_in_core_labels_and_the_built_in_world_label() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let labels = list_labels(&path).unwrap();

    for name in CORE_LABELS {
        let found = labels
            .iter()
            .find(|l| l.name == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert!(found.builtin, "{name} should be built in");
    }
    assert_eq!(labels.iter().filter(|l| l.builtin).count(), 16);
}

#[test]
fn an_existing_world_at_schema_version_three_gets_the_core_labels_and_keeps_its_nodes() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let node_id = create_node(&path, "The Old Inn").unwrap().id;
    {
        // Put the World back in the exact shape ticket 03 left it: no label tables, version 3.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE dismissed_proposals; DROP TABLE hop_buttons; DROP TABLE tier_labels; DROP TABLE tiers; DROP TABLE edges;
             DROP TABLE node_labels;
             DROP TABLE labels;
             UPDATE meta SET value = '3' WHERE key = 'schema_version';",
        )
        .unwrap();
    }

    let info = open_world(&path).expect("a version 3 World should migrate on open");

    assert_eq!(info.schema_version, 8);
    assert_eq!(
        list_labels(&path)
            .unwrap()
            .iter()
            .filter(|l| l.builtin)
            .count(),
        16
    );
    assert_eq!(get_node(&path, node_id).unwrap().title, "The Old Inn");
}

#[test]
fn a_custom_label_can_be_created_and_then_used_on_a_node() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let node = create_node(&path, "The Gilded Hand").unwrap();

    let guild = create_label(&path, "  Thieves Guild ").expect("a custom label should be created");
    assert_eq!(guild.name, "Thieves Guild");
    assert!(!guild.builtin);

    let saved = set_node_labels(&path, node.id, &[guild.id]).unwrap();
    open_world(&path).unwrap();
    let reopened = get_node(&path, node.id).unwrap();

    assert_eq!(names_of(&saved), vec!["Thieves Guild"]);
    assert_eq!(reopened.labels, saved.labels);
}

#[test]
fn a_duplicate_label_name_is_rejected_ignoring_case() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = create_label(&path, "faction").unwrap_err();

    assert!(
        matches!(err, EngineError::DuplicateLabel(ref n) if n == "faction"),
        "got {err:?}"
    );
    let err = create_label(&path, "Thieves Guild")
        .and_then(|_| create_label(&path, "thieves guild"))
        .unwrap_err();
    assert!(matches!(err, EngineError::DuplicateLabel(_)), "got {err:?}");
}

#[test]
fn a_blank_label_name_is_rejected() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = create_label(&path, "   ").unwrap_err();

    assert!(matches!(err, EngineError::InvalidLabelName), "got {err:?}");
}

#[test]
fn labels_can_be_added_removed_and_swapped_freely_without_touching_the_card() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Brackwater").unwrap().id;
    let content = NodeContent {
        title: "Brackwater".into(),
        hook: "A fishing town on a tidal river.".into(),
        traits: vec!["smells of brine".into()],
        secrets: "The mayor is a lich.".into(),
    };
    update_node(&path, id, content.clone(), None).unwrap();
    let town = label_id(&path, "Town/Village");
    let city = label_id(&path, "City");
    let person = label_id(&path, "Person");

    set_node_labels(&path, id, &[town]).unwrap();
    let swapped = set_node_labels(&path, id, &[city]).expect("a Town can become a City");
    let grown = set_node_labels(&path, id, &[city, person]).unwrap();
    let cleared = set_node_labels(&path, id, &[]).unwrap();

    assert_eq!(names_of(&swapped), vec!["City"]);
    assert_eq!(names_of(&grown), vec!["City", "Person"]);
    assert!(cleared.labels.is_empty());
    assert_eq!(cleared.hook, content.hook);
    assert_eq!(cleared.traits, content.traits);
    assert_eq!(cleared.secrets, content.secrets);
}

#[test]
fn setting_the_same_label_twice_stores_it_once() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Brackwater").unwrap().id;
    let town = label_id(&path, "Town/Village");

    let saved = set_node_labels(&path, id, &[town, town]).unwrap();

    assert_eq!(names_of(&saved), vec!["Town/Village"]);
}

#[test]
fn labelling_with_an_unknown_label_or_a_missing_node_is_rejected_and_changes_nothing() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Brackwater").unwrap().id;
    let town = label_id(&path, "Town/Village");
    set_node_labels(&path, id, &[town]).unwrap();

    let bad_label = set_node_labels(&path, id, &[town, 9999]).unwrap_err();
    let bad_node = set_node_labels(&path, 999, &[town]).unwrap_err();

    assert!(
        matches!(bad_label, EngineError::LabelNotFound(9999)),
        "got {bad_label:?}"
    );
    assert!(
        matches!(bad_node, EngineError::NodeNotFound(999)),
        "got {bad_node:?}"
    );
    assert_eq!(
        names_of(&get_node(&path, id).unwrap()),
        vec!["Town/Village"]
    );
}

#[test]
fn a_label_alone_does_not_make_a_node_stop_being_a_stub() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let id = create_node(&path, "Brackwater").unwrap().id;
    let town = label_id(&path, "Town/Village");

    let saved = set_node_labels(&path, id, &[town]).unwrap();

    assert!(saved.stub);
}

#[test]
fn list_nodes_includes_each_node_labels() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = create_node(&path, "Brackwater").unwrap().id;
    let _b = create_node(&path, "Nobody Here").unwrap().id;
    let faction = label_id(&path, "Faction");
    set_node_labels(&path, a, &[faction]).unwrap();

    let nodes = list_nodes(&path).unwrap();

    assert_eq!(names_of(&nodes[0]), vec!["Faction"]);
    assert!(nodes[1].labels.is_empty());
}

#[test]
fn filtering_by_label_returns_exactly_the_nodes_carrying_it() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let red_hand = create_node(&path, "The Red Hand").unwrap().id;
    let brackwater = create_node(&path, "Brackwater").unwrap().id;
    let mara = create_node(&path, "Mara Vell").unwrap().id;
    let _lonely = create_node(&path, "Lonely Crossroads").unwrap().id;
    let faction = label_id(&path, "Faction");
    let person = label_id(&path, "Person");
    let town = label_id(&path, "Town/Village");
    set_node_labels(&path, red_hand, &[faction]).unwrap();
    set_node_labels(&path, brackwater, &[town]).unwrap();
    set_node_labels(&path, mara, &[person, faction]).unwrap();

    let factions: Vec<i64> = list_nodes_with_label(&path, faction)
        .unwrap()
        .iter()
        .map(|n| n.id)
        .collect();
    let towns: Vec<i64> = list_nodes_with_label(&path, town)
        .unwrap()
        .iter()
        .map(|n| n.id)
        .collect();

    assert_eq!(factions, vec![red_hand, mara]);
    assert_eq!(towns, vec![brackwater]);
}

#[test]
fn filtering_by_an_unknown_label_says_it_is_not_found() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = list_nodes_with_label(&path, 9999).unwrap_err();

    assert!(
        matches!(err, EngineError::LabelNotFound(9999)),
        "got {err:?}"
    );
}

/// Upgrades take a Checkpoint first, and refuse without a Checkpoint folder: point this test at a temp one.
fn checkpoints_configured() {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| tempfile::tempdir().unwrap());
    world_engine::set_checkpoint_dir(&root.path().join("checkpoints"));
}
