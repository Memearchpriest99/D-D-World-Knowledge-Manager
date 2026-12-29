//! Golden fixtures for the UI contract (shell-dto-removal ticket 01). Each test runs a shell command over
//! the sample World in `golden_world` and compares its JSON with `crates/world-engine/tests/golden/`.
//! A changed fixture is a changed UI contract. Capture a new shape with `GOLDEN_CAPTURE=1`.
//!
//! The UI type each fixture matches, checked by eye against src/*.ts (the TypeScript side is not
//! changed by this work):
//! - nodes.json: list_nodes, NodeData in src/Nodes.tsx.
//! - labels.json: list_labels, LabelData in src/Nodes.tsx.
//! - edge.json: set_edge_certainty, EdgeData in src/Edges.tsx.
//! - node_edges.json: node_edges, EdgeData[] in src/Edges.tsx (direction and other end).
//! - search_hits.json: search_nodes, SearchHit in src/Search.tsx.
//! - text_change.json: set_node_text. No TypeScript caller in src/ yet; the shape is the engine's TextChange.
//! - child_node.json: create_child_node, { node: NodeData } in src/ChildCreator.tsx (plus its edge).
//! - historical_event.json: create_historical_event, { node: { id, title } } in src/SessionProposals.tsx.
//! - tree_view.json and tree_view_all.json: tree_view, TreeView in src/TreeMode.tsx (TreeEdge inside).
//! - neighbourhood.json and neighbourhood_all.json: neighbourhood, Neighbourhood in src/EgoGraph.tsx.
//! - node_page.json: list_unplaced, UnplacedPage in src/TreeMode.tsx.
//! - tiers.json: list_tiers, TierInput[] in src/TierSettings.tsx.
//! - node_tiers.json: resolve_tiers, Placement in src/EgoGraph.tsx; TierRef in src/treeModel.ts is the Tier a Node sees.
//! - world_info.json: open_world, WorldInfo in src/App.tsx.
//! - recent_worlds.json: recent_worlds, RecentWorld[] in src/App.tsx.
//! - hook_length.json: hook_length, HookLength in src/Nodes.tsx.
//! - delete_label_refusal.json: delete_label, the refusal read by src/LabelCatalogue.tsx.
//! - calendar.json: save_calendar, Calendar in src/calendar.ts (the Settings Calendar section).
//! - eras.json: save_eras, Era in src/eras.ts (the Eras and Epochs editor).

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::json;
use tempfile::TempDir;
use world_engine::TextField;

use crate::golden_world::{self as world, assert_golden};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/world-engine/tests/golden")
}

/// A fresh copy of the sample World in its own folder. The folder lives as long as the sample.
struct Sample {
    _tmp: TempDir,
    root: PathBuf,
    world: String,
}

fn sample() -> Sample {
    let tmp = TempDir::new().expect("a temporary folder");
    let root = tmp.path().to_path_buf();
    let world_path = world::build(&root).to_string_lossy().into_owned();
    Sample {
        _tmp: tmp,
        root,
        world: world_path,
    }
}

fn check<T: Serialize>(name: &str, s: &Sample, value: T) {
    assert_golden(
        &fixtures(),
        name,
        serde_json::to_value(value).expect("serialise the result"),
        &s.root,
    );
}

/// The id of the Node with this title, read from the World's own list.
fn node_id(s: &Sample, title: &str) -> i64 {
    let nodes = serde_json::to_value(crate::list_nodes(s.world.clone()).unwrap()).unwrap();
    nodes
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["title"] == title)
        .unwrap_or_else(|| panic!("no Node titled {title}"))["id"]
        .as_i64()
        .unwrap()
}

/// The id of the Edge with this Predicate that starts or ends at the Node.
fn edge_id(s: &Sample, node: i64, predicate: &str) -> i64 {
    let edges = serde_json::to_value(crate::node_edges(s.world.clone(), node).unwrap()).unwrap();
    edges
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["predicate"] == predicate)
        .unwrap_or_else(|| panic!("no Edge {predicate} on Node {node}"))["id"]
        .as_i64()
        .unwrap()
}

#[test]
fn nodes_match_the_golden_fixture() {
    let s = sample();
    check("nodes", &s, crate::list_nodes(s.world.clone()).unwrap());
}

#[test]
fn labels_match_the_golden_fixture() {
    let s = sample();
    check("labels", &s, crate::list_labels(s.world.clone()).unwrap());
}

#[test]
fn an_edge_past_and_rumored_matches_the_golden_fixture() {
    let s = sample();
    let serves = edge_id(&s, node_id(&s, "Ilse Varr"), "serves");
    let edge = crate::set_edge_certainty(s.world.clone(), serves, "rumor".to_string()).unwrap();
    check("edge", &s, edge);
}

#[test]
fn node_edges_match_the_golden_fixture_in_both_directions() {
    let s = sample();
    check(
        "node_edges",
        &s,
        crate::node_edges(s.world.clone(), node_id(&s, "Kessel")).unwrap(),
    );
}

#[test]
fn search_hits_match_the_golden_fixture() {
    let s = sample();
    check(
        "search_hits",
        &s,
        crate::search_nodes(s.world.clone(), "Kessel".to_string(), None).unwrap(),
    );
}

#[test]
fn a_text_change_matches_the_golden_fixture() {
    let s = sample();
    let vell = node_id(&s, "Vell");
    let keep = node_id(&s, "Hollow Keep");
    let change = crate::set_node_text(
        s.world.clone(),
        vell,
        TextField::Hook,
        format!("Trade with @[Hollow Keep](node:{keep})."),
        None,
    )
    .unwrap();
    check("text_change", &s, change);
}

#[test]
fn a_child_node_matches_the_golden_fixture() {
    let s = sample();
    let keep = node_id(&s, "Hollow Keep");
    let child = crate::create_child_node(
        s.world.clone(),
        keep,
        "Stable Yard".to_string(),
        "within".to_string(),
        true,
    )
    .unwrap();
    check("child_node", &s, child);
}

#[test]
fn a_historical_event_matches_the_golden_fixture() {
    let s = sample();
    let session = node_id(&s, "Session 1");
    let event = crate::create_historical_event(
        s.world.clone(),
        session,
        Some("The Salt Accord".to_string()),
        false,
    )
    .unwrap();
    check("historical_event", &s, event);
}

#[test]
fn a_tree_view_with_a_number_of_levels_matches_the_golden_fixture() {
    let s = sample();
    let view = crate::tree_view(
        s.world.clone(),
        Some(node_id(&s, "Kessel")),
        serde_json::from_value(json!(2)).unwrap(),
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    check("tree_view", &s, view);
}

#[test]
fn a_tree_view_with_all_levels_matches_the_golden_fixture() {
    let s = sample();
    let view = crate::tree_view(
        s.world.clone(),
        Some(node_id(&s, "Kessel")),
        serde_json::from_value(json!("all")).unwrap(),
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    check("tree_view_all", &s, view);
}

#[test]
fn a_neighbourhood_with_a_number_of_hops_matches_the_golden_fixture() {
    let s = sample();
    let hood = crate::neighbourhood(
        s.world.clone(),
        node_id(&s, "Kessel"),
        serde_json::from_value(json!(2)).unwrap(),
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    check("neighbourhood", &s, hood);
}

#[test]
fn a_neighbourhood_with_all_hops_matches_the_golden_fixture() {
    let s = sample();
    let hood = crate::neighbourhood(
        s.world.clone(),
        node_id(&s, "Kessel"),
        serde_json::from_value(json!("all")).unwrap(),
        None,
        None,
        None,
        None,
        None,
    )
    .unwrap();
    check("neighbourhood_all", &s, hood);
}

#[test]
fn the_unplaced_page_matches_the_golden_fixture() {
    let s = sample();
    check(
        "node_page",
        &s,
        crate::list_unplaced(s.world.clone(), None, None, None, None, None).unwrap(),
    );
}

#[test]
fn a_saved_calendar_matches_the_golden_fixture() {
    let s = sample();
    let input = crate::calendar_preset(world_engine::CalendarPreset::Simple12x30);
    let saved = crate::save_calendar(s.world.clone(), input).unwrap();
    check("calendar", &s, saved);
}

#[test]
fn tiers_match_the_golden_fixture() {
    let s = sample();
    check("tiers", &s, crate::list_tiers(s.world.clone()).unwrap());
}

#[test]
fn node_tiers_match_the_golden_fixture_with_an_inferred_tier_and_a_mismatch() {
    let s = sample();
    check(
        "node_tiers",
        &s,
        crate::resolve_tiers(s.world.clone(), None, None, None, None).unwrap(),
    );
}

#[test]
fn world_info_matches_the_golden_fixture() {
    let s = sample();
    let info = world_engine::open_world(&s.root.join("golden.world")).unwrap();
    check("world_info", &s, info);
}

#[test]
fn recent_worlds_match_the_golden_fixture() {
    let s = sample();
    let list_file = s.root.join("recent-worlds.json");
    let info = world_engine::open_world(&s.root.join("golden.world")).unwrap();
    world_engine::record_recent_world(&list_file, &info).unwrap();
    check(
        "recent_worlds",
        &s,
        world_engine::recent_worlds(&list_file).unwrap(),
    );
}

#[test]
fn hook_length_matches_the_golden_fixture() {
    check(
        "hook_length",
        &sample(),
        crate::hook_length("The capital is @[Kessel](node:1).".to_string()),
    );
}

#[test]
fn the_in_use_label_refusal_matches_the_golden_fixture() {
    let s = sample();
    let ruin = world_engine::list_labels(Path::new(&s.world))
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Ruin")
        .unwrap()
        .id;
    let refusal = crate::delete_label(s.world.clone(), ruin).unwrap_err();
    check("delete_label_refusal", &s, refusal);
}

#[test]
fn a_saved_era_list_matches_the_golden_fixture() {
    let s = sample();
    crate::save_calendar(
        s.world.clone(),
        crate::calendar_preset(world_engine::CalendarPreset::Simple12x30),
    )
    .unwrap();
    let eras = vec![
        world_engine::EraInput {
            name: "Age of Ash".to_string(),
            start: None,
            epoch: None,
            primary: world_engine::NotationKind::After,
            hook: None,
            secret: false,
            dm_secret: None,
        },
        world_engine::EraInput {
            name: "Reign of Iron".to_string(),
            start: Some(world_engine::EraStart {
                year: 1,
                month: None,
                day: None,
            }),
            epoch: Some(world_engine::EpochInput {
                before_label: None,
                after_label: None,
                year_zero: false,
            }),
            primary: world_engine::NotationKind::After,
            hook: None,
            secret: false,
            dm_secret: None,
        },
    ];
    let saved = crate::save_eras(s.world.clone(), eras).unwrap();
    check("eras", &s, saved);
}
