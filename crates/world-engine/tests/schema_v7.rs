use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use tempfile::tempdir;
use world_engine::{create_world, get_edge, get_node, list_labels, list_tiers, open_world};

/// A World exactly as schema version 6 leaves it: no Tier or hop button tables and no built-in World Label.
fn v6_world(dir: &Path, stem: &str) -> PathBuf {
    let path = dir.join(format!("{stem}.world"));
    create_world(&path, "Eldermarch").expect("world should be created");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE dismissed_proposals; DROP TABLE hop_buttons;
             DROP TABLE tier_labels;
             DROP TABLE tiers;
             DELETE FROM labels WHERE name = 'World';
             UPDATE meta SET value = '6' WHERE key = 'schema_version';",
        )
        .unwrap();
    }
    path
}

#[test]
fn upgrading_a_version_six_world_keeps_a_pre_v7_copy_of_the_original_file() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = v6_world(dir.path(), "campaign");
    let original = fs::read(&path).unwrap();

    open_world(&path).expect("a version 6 World should upgrade on open");

    let backup = dir.path().join("campaign.world.pre-v7.bak");
    assert_eq!(
        fs::read(&backup).expect("the backup copy should exist"),
        original
    );
}

#[test]
fn a_custom_world_label_is_adopted_as_the_built_in_one_with_its_node_assignments_intact() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = v6_world(dir.path(), "campaign");
    let (custom_id, node_id) = {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "INSERT INTO labels (name, builtin) VALUES ('world', 0);
             INSERT INTO nodes (title) VALUES ('The Old Capital');
             INSERT INTO node_labels (node_id, label_id)
                 SELECT n.id, l.id FROM nodes n, labels l
                 WHERE n.title = 'The Old Capital' AND l.name = 'world';
             INSERT INTO node_labels (node_id, label_id)
                 SELECT n.id, l.id FROM nodes n, labels l
                 WHERE n.title = 'The Old Capital' AND l.name = 'City';",
        )
        .unwrap();
        let custom_id: i64 = conn
            .query_row("SELECT id FROM labels WHERE name = 'world'", [], |row| {
                row.get(0)
            })
            .unwrap();
        let node_id: i64 = conn
            .query_row(
                "SELECT id FROM nodes WHERE title = 'The Old Capital'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        (custom_id, node_id)
    };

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

const DEFAULT_TIERS: [(&str, &[&str]); 7] = [
    ("World", &["World"]),
    ("Planet", &["Planet"]),
    ("Continent", &["Continent"]),
    ("Country/Kingdom", &["Country", "Kingdom"]),
    ("City", &["City"]),
    ("Town/Village", &["Town/Village"]),
    ("Dungeon/POI", &["Dungeon/POI"]),
];

fn assert_default_tiers(path: &Path) {
    let tiers = list_tiers(path).unwrap();
    let names: Vec<&str> = tiers.iter().map(|t| t.name.as_str()).collect();
    let expected: Vec<&str> = DEFAULT_TIERS.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, expected, "the Tiers are in height order");
    for (position, (tier, (_, labels))) in tiers.iter().zip(DEFAULT_TIERS.iter()).enumerate() {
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
fn an_upgraded_world_gets_the_default_tiers_and_the_built_in_world_label() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = v6_world(dir.path(), "campaign");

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
fn a_containment_loop_in_an_older_world_becomes_a_plain_link_and_is_reported() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = v6_world(dir.path(), "campaign");
    {
        let conn = Connection::open(&path).unwrap();
        // Alder is in Birch, Birch is in Cedar, so Cedar may not be in Alder (edge 3 closes the loop).
        // Edge 4 is a shortcut (Alder in Cedar directly) and must survive.
        conn.execute_batch(
            "INSERT INTO nodes (id, title) VALUES (1, 'Alder'), (2, 'Birch'), (3, 'Cedar');
             INSERT INTO edges (id, source, target, predicate, containment) VALUES
                 (1, 1, 2, 'located in', 1),
                 (2, 2, 3, 'located in', 1),
                 (3, 3, 1, 'located in', 1),
                 (4, 1, 3, 'located in', 1);",
        )
        .unwrap();
    }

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
fn an_existing_pre_v7_backup_is_never_overwritten_and_the_copy_takes_the_next_free_name() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = v6_world(dir.path(), "campaign");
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
}

/// Upgrades take a Checkpoint first, and refuse without a Checkpoint folder: point this test at a temp one.
fn checkpoints_configured() {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| tempfile::tempdir().unwrap());
    world_engine::set_checkpoint_dir(&root.path().join("checkpoints"));
}
