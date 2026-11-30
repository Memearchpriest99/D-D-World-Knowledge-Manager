//! Phase 1.5 journey (ticket 22): a containment hierarchy with Tiers, custom hop buttons, edge changes
//! seen by the next query, the re-open, and the v6 to v7 upgrade. Every step goes through the World
//! Engine commands the UI calls. Canvas, outline and dialog behaviour is in docs/manual-smoke-checklist.txt.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use rusqlite::Connection;
use tempfile::tempdir;
use world_engine::{
    add_hop_button, assign_label_to_tier, create_edge, create_label, create_node, create_world,
    delete_edge, get_edge, list_hop_buttons, list_labels, list_nodes, list_tiers, list_unplaced,
    neighbourhood, open_world, remove_hop_button, set_edge_containment, set_node_labels, tree_view,
    world_revision, EngineError, HopLimit, TreeNode, TreeView,
};

fn label_id(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no Label {name}"))
        .id
}

fn tier_id(path: &Path, name: &str) -> i64 {
    list_tiers(path)
        .unwrap()
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no Tier {name}"))
        .id
}

fn node_with_label(path: &Path, title: &str, label: &str) -> i64 {
    let id = create_node(path, title).unwrap().id;
    set_node_labels(path, id, &[label_id(path, label)]).unwrap();
    id
}

/// Makes `child` contained by `container` and checks that the revision moved by exactly one.
fn contain(path: &Path, child: i64, container: i64) -> i64 {
    let before = world_revision(path).unwrap();
    let edge = create_edge(path, child, container, "located in", true)
        .expect("containment Edge should be accepted");
    assert_eq!(
        world_revision(path).unwrap(),
        before + 1,
        "a containment Edge bumps the revision once"
    );
    edge.id
}

fn row<'a>(view: &'a TreeView, title: &str) -> &'a TreeNode {
    view.nodes
        .iter()
        .find(|n| n.node.title == title)
        .unwrap_or_else(|| panic!("{title} is not in the tree"))
}

fn tier_of(view: &TreeView, title: &str) -> Option<(String, u8)> {
    row(view, title)
        .tier
        .as_ref()
        .map(|t| (t.name.clone(), t.position))
}

#[test]
fn a_dm_builds_a_hierarchy_with_tiers_and_sees_every_change_in_both_views() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("eldermarch.world");
    create_world(&path, "Eldermarch").unwrap();
    assert_eq!(
        world_revision(&path).unwrap(),
        0,
        "a new World is at revision 0"
    );

    // Nodes carrying Tier Labels, one Person, and a Node that is in no containment at all.
    let known_world = node_with_label(&path, "The Known World", "World");
    let planet = node_with_label(&path, "Eldermarch", "Planet");
    let north = node_with_label(&path, "Northmarch", "Continent");
    let south = node_with_label(&path, "Southreach", "Continent");
    let khazan = node_with_label(&path, "Khazan", "Kingdom");
    let ashford = node_with_label(&path, "Ashford", "City");
    let port = node_with_label(&path, "Port Vell", "City");
    let mire = node_with_label(&path, "Lord Mire", "Person");
    let lost = create_node(&path, "The Lost Letter").unwrap().id;

    // Containment, child to container. Port Vell has two containers; Ashford has a redundant shortcut
    // (it is in Khazan, which is in Northmarch, which is in Eldermarch, and also directly in Eldermarch).
    contain(&path, planet, known_world);
    contain(&path, north, planet);
    contain(&path, south, planet);
    contain(&path, khazan, north);
    contain(&path, ashford, khazan);
    contain(&path, port, khazan);
    contain(&path, port, south);
    let shortcut = contain(&path, ashford, planet);
    contain(&path, mire, ashford);

    // Refused: each would close a loop, and nothing changes (revision included).
    let before_refusals = world_revision(&path).unwrap();
    for (child, container) in [(planet, ashford), (known_world, port), (khazan, khazan)] {
        let err = create_edge(&path, child, container, "located in", true).unwrap_err();
        assert!(
            matches!(err, EngineError::ContainmentLoop { .. }),
            "got {err:?}"
        );
    }
    let rule = create_edge(&path, known_world, mire, "rules", false).unwrap();
    let err = set_edge_containment(&path, rule.id, true).unwrap_err();
    assert!(
        matches!(err, EngineError::ContainmentLoop { .. }),
        "flipping a link into a loop is refused, got {err:?}"
    );
    assert!(
        !get_edge(&path, rule.id).unwrap().containment,
        "the refused flip leaves the Edge a plain link"
    );
    assert_eq!(
        world_revision(&path).unwrap(),
        before_refusals + 1,
        "only the plain link changed the World"
    );

    // The canvas (neighbourhood) and the tree both see the new Edges on the next query.
    let around_ashford = neighbourhood(&path, ashford, 1).unwrap();
    let titles: BTreeSet<&str> = around_ashford
        .nodes
        .iter()
        .map(|n| n.node.title.as_str())
        .collect();
    assert_eq!(
        titles,
        BTreeSet::from(["Ashford", "Khazan", "Eldermarch", "Lord Mire"])
    );
    assert!(around_ashford.edges.iter().any(|e| e.id == shortcut));

    let tree = tree_view(
        &path,
        Some(planet),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(tree.total, 7, "Eldermarch and everything it contains");
    assert_eq!(
        row(&tree, "Port Vell").parent_id,
        Some(khazan),
        "the earlier container is the first container"
    );
    assert_eq!(
        row(&tree, "Ashford").depth,
        1,
        "the shortcut makes Ashford one level below Eldermarch"
    );
    assert!(
        tree.edges.iter().any(|e| e.id == shortcut),
        "the redundant shortcut is drawn"
    );
    assert_eq!(
        tree_view(
            &path,
            None,
            HopLimit::All,
            0,
            false,
            world_engine::EdgeFilter::default()
        )
        .unwrap()
        .unplaced_count,
        1
    );
    let unplaced = list_unplaced(&path, 0, world_engine::EdgeFilter::default()).unwrap();
    assert_eq!(
        unplaced.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![lost]
    );

    // Tiers: the default Tiers resolve the Labels; a custom Label joins City and is read from the tree.
    assert_eq!(
        tier_of(&tree, "Khazan"),
        Some(("Country/Kingdom".to_string(), 3))
    );
    assert_eq!(tier_of(&tree, "Ashford"), Some(("City".to_string(), 4)));
    let guild = create_label(&path, "Thieves Guild").unwrap();
    assign_label_to_tier(&path, guild.id, tier_id(&path, "City")).unwrap();
    let rat_hole = node_with_label(&path, "The Rat Hole", "Thieves Guild");
    let rat_edge = contain(&path, rat_hole, ashford);
    let tree = tree_view(
        &path,
        Some(planet),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        tier_of(&tree, "The Rat Hole"),
        Some(("City".to_string(), 4)),
        "the custom Label's Tier is read by the tree"
    );
    assert!(!row(&tree, "The Rat Hole").inferred);
    let mire_row = row(&tree, "Lord Mire");
    assert!(
        mire_row.inferred,
        "Lord Mire has no tiered Label, so it sits one band below its container"
    );
    assert_eq!(
        tier_of(&tree, "Lord Mire"),
        Some(("Town/Village".to_string(), 5))
    );

    // Edge changes bump the revision and the next queries see them: delete the shortcut.
    let before = world_revision(&path).unwrap();
    delete_edge(&path, shortcut).unwrap();
    assert_eq!(world_revision(&path).unwrap(), before + 1);
    let tree = tree_view(
        &path,
        Some(planet),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert!(
        !tree.edges.iter().any(|e| e.id == shortcut),
        "the deleted shortcut is gone from the tree"
    );
    assert_eq!(
        row(&tree, "Ashford").depth,
        3,
        "Ashford is back to three levels down"
    );
    let around_ashford = neighbourhood(&path, ashford, 1).unwrap();
    assert!(
        !around_ashford
            .nodes
            .iter()
            .any(|n| n.node.title == "Eldermarch"),
        "and gone from the canvas"
    );

    // Custom hop buttons: add, list, remove.
    assert!(list_hop_buttons(&path).unwrap().is_empty());
    assert_eq!(add_hop_button(&path, 4).unwrap(), vec![4]);
    assert_eq!(add_hop_button(&path, 7).unwrap(), vec![4, 7]);
    assert_eq!(remove_hop_button(&path, 4).unwrap(), vec![7]);

    // Re-open the World: everything persisted.
    let revision = world_revision(&path).unwrap();
    let info = open_world(&path).unwrap();
    assert_eq!(info.name, "Eldermarch");
    assert!(
        info.upgrade_notes.is_empty(),
        "a current World reports no upgrade"
    );
    assert_eq!(
        world_revision(&path).unwrap(),
        revision,
        "re-opening does not write"
    );
    assert_eq!(list_nodes(&path).unwrap().len(), 10);
    assert_eq!(list_hop_buttons(&path).unwrap(), vec![7]);
    assert_eq!(list_tiers(&path).unwrap().len(), 7);
    assert!(get_edge(&path, rat_edge).unwrap().containment);
    assert!(!get_edge(&path, rule.id).unwrap().containment);
    let tree = tree_view(
        &path,
        Some(planet),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        tree.total, 8,
        "the tree after re-open holds the Rat Hole too"
    );
    assert_eq!(
        tier_of(&tree, "The Rat Hole"),
        Some(("City".to_string(), 4))
    );
    assert_eq!(row(&tree, "Port Vell").parent_id, Some(khazan));
    assert_eq!(row(&tree, "Lord Mire").parent_id, Some(ashford));
    assert_eq!(row(&tree, "Eldermarch").depth, 0);
}

/// A version 6 World with a custom "world" Label on a Node and a containment loop (Cedar in Alder closes
/// Alder in Birch in Cedar), built in the test. Schema 6 has no Tier or hop button tables.
fn v6_world_with_custom_world_label_and_a_loop(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("eldermarch.world");
    create_world(&path, "Eldermarch").unwrap();
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "DROP TABLE dismissed_proposals; DROP TABLE hop_buttons;
             DROP TABLE tier_labels;
             DROP TABLE tiers;
             DELETE FROM labels WHERE name = 'World';
             INSERT INTO labels (name, builtin) VALUES ('world', 0);
             INSERT INTO nodes (id, title) VALUES (1, 'Alder Hall'), (2, 'Birch Town'), (3, 'Cedar Keep');
             INSERT INTO node_labels (node_id, label_id)
                 SELECT 1, id FROM labels WHERE name = 'world';
             INSERT INTO edges (id, source, target, predicate, containment) VALUES
                 (1, 1, 2, 'located in', 1),
                 (2, 2, 3, 'located in', 1),
                 (3, 3, 1, 'located in', 1),
                 (4, 1, 3, 'located in', 1);
             UPDATE meta SET value = '6' WHERE key = 'schema_version';",
        )
        .unwrap();
    }
    path
}

#[test]
fn a_version_six_world_upgrades_with_a_backup_an_adopted_label_and_a_loop_report() {
    checkpoints_configured();
    let dir = tempdir().unwrap();
    let path = v6_world_with_custom_world_label_and_a_loop(dir.path());
    let original = fs::read(&path).unwrap();
    let custom_world: i64 = Connection::open(&path)
        .unwrap()
        .query_row("SELECT id FROM labels WHERE name = 'world'", [], |row| {
            row.get(0)
        })
        .unwrap();

    let info = open_world(&path).expect("a version 6 World upgrades on open");

    // Backup copy of the file as it was before the upgrade.
    let backup = dir.path().join("eldermarch.world.pre-v7.bak");
    assert_eq!(
        fs::read(&backup).expect("the .pre-v7.bak copy exists"),
        original
    );
    assert!(
        info.upgrade_notes.iter().any(|n| n.contains("pre-v7.bak")),
        "the report names the backup: {:?}",
        info.upgrade_notes
    );

    // The custom Label is adopted as the built-in World Label, keeping its id and its Node.
    let worlds: Vec<_> = list_labels(&path)
        .unwrap()
        .into_iter()
        .filter(|l| l.name.eq_ignore_ascii_case("world"))
        .collect();
    assert_eq!(worlds.len(), 1, "no duplicate World Label");
    assert_eq!(worlds[0].id, custom_world);
    assert!(worlds[0].builtin);
    let world_tier = list_tiers(&path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == "World")
        .expect("default Tiers exist");
    assert_eq!(
        world_tier
            .labels
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        vec!["World"]
    );

    // The loop: the later loop-closing Edge is demoted, the shortcut and the others stay containment.
    assert!(get_edge(&path, 1).unwrap().containment);
    assert!(get_edge(&path, 2).unwrap().containment);
    assert!(
        !get_edge(&path, 3).unwrap().containment,
        "the loop-closing Edge is demoted"
    );
    assert!(
        get_edge(&path, 4).unwrap().containment,
        "the shortcut is not a loop"
    );
    let loop_notes: Vec<_> = info
        .upgrade_notes
        .iter()
        .filter(|n| n.contains("containment loop"))
        .collect();
    assert_eq!(
        loop_notes.len(),
        1,
        "one report line for the demoted Edge: {:?}",
        info.upgrade_notes
    );
    assert!(
        loop_notes[0].contains("Edge 3")
            && loop_notes[0].contains("Cedar Keep")
            && loop_notes[0].contains("Alder Hall")
    );

    // The upgraded World answers the hierarchy queries, with the adopted Label as the top Tier.
    // Cedar Keep is the top of the tree (Birch Town is in it, Alder Hall is in Birch Town and, by the
    // shortcut, directly in Cedar Keep too, so Alder Hall is one level down).
    let tree = tree_view(
        &path,
        Some(3),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(tree.total, 3, "Cedar Keep, Birch Town and Alder Hall");
    assert_eq!(
        row(&tree, "Alder Hall").depth,
        1,
        "the shortcut Edge 4 is the shortest containment"
    );
    assert_eq!(
        tier_of(&tree, "Alder Hall"),
        Some(("World".to_string(), 0)),
        "the adopted World Label is the top Tier"
    );

    // A second open is a current World: no new backup, no report.
    let again = open_world(&path).unwrap();
    assert!(again.upgrade_notes.is_empty());
    assert!(
        !dir.path().join("eldermarch.world.pre-v7-2.bak").exists(),
        "no second backup on a second open"
    );
}

/// Upgrades take a Checkpoint first, and refuse without a Checkpoint folder: point this test at a temp one.
fn checkpoints_configured() {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| tempfile::tempdir().unwrap());
    world_engine::set_checkpoint_dir(&root.path().join("checkpoints"));
}
