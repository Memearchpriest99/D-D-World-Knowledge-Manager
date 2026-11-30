use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    add_hop_button, assign_label_to_tier, create_child_node, create_edge, create_label, create_node,
    create_world, default_world_path, delete_edge, delete_node, edges_of_node, get_edge, get_node,
    list_hop_buttons, list_labels, list_nodes, list_nodes_with_label, list_stubs, list_tiers,
    list_unplaced, neighbourhood, neighbourhood_page, neighbourhood_uncapped, node_deletion_impact, tree_view, HopLimit, open_world,
    record_recent_world, recent_worlds,
    remove_hop_button, rename_edge, resolve_tiers, search_nodes, set_edge_containment,
    set_node_labels, set_node_text, unassign_label_from_tier, update_node, world_revision,
    EngineError, NodeContent, TextField,
};

/// A seeded World: two Nodes, one Edge between them, one custom Label placed in the City Tier.
struct Fixture {
    _dir: TempDir,
    dir: PathBuf,
    path: PathBuf,
    a: i64,
    b: i64,
    label: i64,
    edge: i64,
}

fn tier_named(path: &Path, name: &str) -> i64 {
    list_tiers(path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no Tier called {name}"))
        .id
}

fn fixture() -> Fixture {
    let dir = tempdir().unwrap();
    let dir_path = dir.path().to_path_buf();
    let path = dir_path.join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let label = create_label(&path, "Ruin").unwrap().id;
    let edge = create_edge(&path, a, b, "located in", false).unwrap().id;
    assign_label_to_tier(&path, label, tier_named(&path, "City")).unwrap();
    Fixture { _dir: dir, dir: dir_path, path, a, b, label, edge }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Changes World data: the revision goes up by exactly one.
    Writes,
    /// Reads World data: the revision stays where it was.
    Reads,
    /// Does not touch World data (view preferences, the recent list, opening or making files):
    /// the revision stays where it was.
    NoWorldData,
}

struct Command {
    name: &'static str,
    kind: Kind,
    run: fn(&Fixture),
}

/// Every public engine function that takes a file path, with a call that exercises it.
/// The scan test below fails when a public function with a path parameter is missing here.
fn commands() -> Vec<Command> {
    use Kind::*;
    vec![
        Command { name: "graph_cache_loads", kind: NoWorldData, run: |f| {
            world_engine::graph_cache_loads(&f.path);
        } },
        Command { name: "create_world", kind: NoWorldData, run: |f| {
            create_world(&f.dir.join("second.world"), "Second").unwrap();
        } },
        Command { name: "open_world", kind: NoWorldData, run: |f| {
            open_world(&f.path).unwrap();
        } },
        Command { name: "default_world_path", kind: NoWorldData, run: |f| {
            default_world_path(&f.dir, "Second").unwrap();
        } },
        Command { name: "recent_worlds", kind: NoWorldData, run: |f| {
            recent_worlds(&f.dir.join("recent.json")).unwrap();
        } },
        Command { name: "record_recent_world", kind: NoWorldData, run: |f| {
            let info = open_world(&f.path).unwrap();
            record_recent_world(&f.dir.join("recent.json"), &info).unwrap();
        } },
        Command { name: "add_hop_button", kind: NoWorldData, run: |f| {
            add_hop_button(&f.path, 3).unwrap();
        } },
        Command { name: "remove_hop_button", kind: NoWorldData, run: |f| {
            add_hop_button(&f.path, 3).unwrap();
            remove_hop_button(&f.path, 3).unwrap();
        } },
        Command { name: "world_revision", kind: Reads, run: |f| {
            world_revision(&f.path).unwrap();
        } },
        Command { name: "get_node", kind: Reads, run: |f| {
            get_node(&f.path, f.a).unwrap();
        } },
        Command { name: "node_deletion_impact", kind: Reads, run: |f| {
            node_deletion_impact(&f.path, f.a).unwrap();
        } },
        Command { name: "list_stubs", kind: Reads, run: |f| {
            list_stubs(&f.path).unwrap();
        } },
        Command { name: "list_nodes", kind: Reads, run: |f| {
            list_nodes(&f.path).unwrap();
        } },
        Command { name: "list_nodes_with_label", kind: Reads, run: |f| {
            list_nodes_with_label(&f.path, f.label).unwrap();
        } },
        Command { name: "list_labels", kind: Reads, run: |f| {
            list_labels(&f.path).unwrap();
        } },
        Command { name: "get_edge", kind: Reads, run: |f| {
            get_edge(&f.path, f.edge).unwrap();
        } },
        Command { name: "edges_of_node", kind: Reads, run: |f| {
            edges_of_node(&f.path, f.a).unwrap();
        } },
        Command { name: "neighbourhood_uncapped", kind: Reads, run: |f| {
            neighbourhood_uncapped(&f.path, f.a, HopLimit::All).unwrap();
        } },
        Command { name: "neighbourhood_page", kind: Reads, run: |f| {
            neighbourhood_page(&f.path, f.a, HopLimit::All, 0).unwrap();
        } },
        Command { name: "neighbourhood", kind: Reads, run: |f| {
            neighbourhood(&f.path, f.a, 2).unwrap();
        } },
        Command { name: "search_nodes", kind: Reads, run: |f| {
            search_nodes(&f.path, "Harasia", None).unwrap();
        } },
        Command { name: "list_tiers", kind: Reads, run: |f| {
            list_tiers(&f.path).unwrap();
        } },
        Command { name: "resolve_tiers", kind: Reads, run: |f| {
            resolve_tiers(&f.path).unwrap();
        } },
        Command { name: "tree_view", kind: Reads, run: |f| {
            tree_view(&f.path, Some(f.a), HopLimit::All, 0, true).unwrap();
        } },
        Command { name: "list_unplaced", kind: Reads, run: |f| {
            list_unplaced(&f.path, 0).unwrap();
        } },
        Command { name: "list_hop_buttons", kind: Reads, run: |f| {
            list_hop_buttons(&f.path).unwrap();
        } },
        Command { name: "create_node", kind: Writes, run: |f| {
            create_node(&f.path, "A new Node").unwrap();
        } },
        Command { name: "update_node", kind: Writes, run: |f| {
            update_node(&f.path, f.a, NodeContent {
                title: "Harasia".into(),
                hook: "A changed hook".into(),
                ..Default::default()
            }).unwrap();
        } },
        Command { name: "set_node_text", kind: Writes, run: |f| {
            set_node_text(&f.path, f.a, TextField::Hook, "A changed hook").unwrap();
        } },
        Command { name: "delete_node", kind: Writes, run: |f| {
            delete_node(&f.path, f.b).unwrap();
        } },
        Command { name: "create_label", kind: Writes, run: |f| {
            create_label(&f.path, "Shrine").unwrap();
        } },
        Command { name: "set_node_labels", kind: Writes, run: |f| {
            set_node_labels(&f.path, f.a, &[f.label]).unwrap();
        } },
        Command { name: "create_edge", kind: Writes, run: |f| {
            create_edge(&f.path, f.b, f.a, "rules", false).unwrap();
        } },
        Command { name: "create_child_node", kind: Writes, run: |f| {
            create_child_node(&f.path, f.b, "A child", "located in", true).unwrap();
        } },
        Command { name: "rename_edge", kind: Writes, run: |f| {
            rename_edge(&f.path, f.edge, "borders").unwrap();
        } },
        Command { name: "set_edge_containment", kind: Writes, run: |f| {
            set_edge_containment(&f.path, f.edge, true).unwrap();
        } },
        Command { name: "delete_edge", kind: Writes, run: |f| {
            delete_edge(&f.path, f.edge).unwrap();
        } },
        Command { name: "assign_label_to_tier", kind: Writes, run: |f| {
            assign_label_to_tier(&f.path, f.label, tier_named(&f.path, "Town/Village")).unwrap();
        } },
        Command { name: "unassign_label_from_tier", kind: Writes, run: |f| {
            unassign_label_from_tier(&f.path, f.label).unwrap();
        } },
    ]
}

// The engine sources, embedded at compile time so the scan needs no file system lookups.
const ENGINE_SOURCES: [&str; 4] = [
    include_str!("../src/lib.rs"),
    include_str!("../src/graph.rs"),
    include_str!("../src/mentions.rs"),
    include_str!("../src/search.rs"),
];

/// The names of every `pub fn` in the engine whose parameter list takes a `&Path`.
fn public_path_functions() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for source in ENGINE_SOURCES {
        let mut rest = source;
        while let Some(i) = rest.find("pub fn ") {
            let after = &rest[i + "pub fn ".len()..];
            let name_end = after
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .expect("function name ends");
            let name = &after[..name_end];
            let open = after.find('(').expect("parameter list opens");
            let close = after.find(')').expect("parameter list closes");
            if after[open + 1..close].contains("&Path") {
                names.insert(name.to_string());
            }
            rest = &after[name_end..];
        }
    }
    names
}

#[test]
fn every_public_engine_function_that_takes_a_path_is_registered_in_the_command_table() {
    let registered: BTreeSet<String> = commands().iter().map(|c| c.name.to_string()).collect();
    let public = public_path_functions();

    let unregistered: Vec<&String> = public.difference(&registered).collect();
    let stale: Vec<&String> = registered.difference(&public).collect();

    assert!(
        unregistered.is_empty() && stale.is_empty(),
        "public engine functions with a path parameter that are not in the command table: {unregistered:?}; \
         table entries with no such public function: {stale:?}. \
         Add each new command to commands() in tests/revision.rs as Writes, Reads or NoWorldData."
    );
}

#[test]
fn a_new_world_is_at_revision_zero() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Fresh").unwrap();

    assert_eq!(world_revision(&path).unwrap(), 0);
}

#[test]
fn every_registered_command_bumps_the_revision_only_if_it_writes_world_data() {
    for command in commands() {
        let f = fixture();
        let before = world_revision(&f.path).unwrap();

        (command.run)(&f);

        let after = world_revision(&f.path).unwrap();
        match command.kind {
            Kind::Writes => assert_eq!(
                after,
                before + 1,
                "{} changes World data, so it must bump the revision by exactly one",
                command.name
            ),
            Kind::Reads | Kind::NoWorldData => assert_eq!(
                after, before,
                "{} must not change the revision",
                command.name
            ),
        }
    }
}

#[test]
fn a_refused_write_leaves_the_revision_unchanged() {
    let f = fixture();
    let before = world_revision(&f.path).unwrap();

    let err = create_edge(&f.path, f.a, f.a, "is itself", false).unwrap_err();

    assert!(matches!(err, EngineError::SelfLoop), "got {err:?}");
    assert_eq!(world_revision(&f.path).unwrap(), before);
}
