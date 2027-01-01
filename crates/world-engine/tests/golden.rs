//! The engine's own serialised forms match the golden fixtures in `tests/golden/` (shell-dto-removal).
//! The shell's commands return these types directly, so a change here is a change to the UI contract.
//! The sample World and the comparison are shared with the shell's tests (see `golden/world.rs`).
#[path = "golden/world.rs"]
mod world;

use std::path::Path;

use serde_json::json;
use tempfile::TempDir;
use world_engine::{
    create_child_node, create_historical_event, create_label, edges_of_node, list_labels,
    list_nodes, save_card, search_nodes, set_edge_certainty, set_node_text, CardContent, Certainty,
    TextField,
};

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

/// A fresh sample World in its own folder. The folder lives as long as the returned guard.
fn sample() -> (TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let path = world::build(dir.path());
    (dir, path)
}

fn check<T: serde::Serialize>(name: &str, dir: &TempDir, value: T) {
    world::assert_golden(
        &fixtures(),
        name,
        serde_json::to_value(value).expect("serialise"),
        dir.path(),
    );
}

fn id_of(path: &Path, title: &str) -> i64 {
    list_nodes(path)
        .unwrap()
        .into_iter()
        .find(|n| n.title == title)
        .unwrap_or_else(|| panic!("no Node titled {title}"))
        .id
}

#[test]
fn nodes_serialise_to_the_golden_fixture() {
    let (dir, path) = sample();
    check("nodes", &dir, list_nodes(&path).unwrap());
}

#[test]
fn labels_serialise_to_the_golden_fixture() {
    let (dir, path) = sample();
    check("labels", &dir, list_labels(&path).unwrap());
}

#[test]
fn an_edge_serialises_to_the_golden_fixture_past_and_rumored() {
    let (dir, path) = sample();
    let serves = edges_of_node(&path, id_of(&path, "Ilse Varr"))
        .unwrap()
        .into_iter()
        .find(|e| e.edge.predicate == "serves")
        .expect("the sample has a serves Edge")
        .edge
        .id;
    let edge = set_edge_certainty(&path, serves, Certainty::Rumor).unwrap();
    check("edge", &dir, edge);
}

#[test]
fn node_edges_serialise_to_the_golden_fixture() {
    let (dir, path) = sample();
    check(
        "node_edges",
        &dir,
        edges_of_node(&path, id_of(&path, "Kessel")).unwrap(),
    );
}

#[test]
fn search_hits_serialise_to_the_golden_fixture() {
    let (dir, path) = sample();
    check(
        "search_hits",
        &dir,
        search_nodes(&path, "Kessel", None).unwrap(),
    );
}

#[test]
fn a_text_change_serialises_to_the_golden_fixture() {
    let (dir, path) = sample();
    let vell = id_of(&path, "Vell");
    let keep = id_of(&path, "Hollow Keep");
    let change = set_node_text(
        &path,
        vell,
        TextField::Hook,
        &format!("Trade with @[Hollow Keep](node:{keep})."),
        None,
    )
    .unwrap();
    check("text_change", &dir, change);
}

#[test]
fn a_child_node_serialises_to_the_golden_fixture() {
    let (dir, path) = sample();
    let keep = id_of(&path, "Hollow Keep");
    let child = create_child_node(&path, keep, "Stable Yard", "within", true).unwrap();
    check("child_node", &dir, child);
}

#[test]
fn a_historical_event_serialises_to_the_golden_fixture() {
    let (dir, path) = sample();
    let session = id_of(&path, "Session 1");
    let event = create_historical_event(&path, session, Some("The Salt Accord"), false).unwrap();
    check("historical_event", &dir, event);
}

#[test]
fn the_node_content_input_takes_the_ui_keys_and_a_saved_node_reads_them_back() {
    let (_dir, path) = sample();
    let vell = id_of(&path, "Vell");
    let content: CardContent = serde_json::from_value(json!({
        "title": "Vell",
        "hook": "A quiet port.",
        "traits": ["Fog", "Gulls"],
        "secrets": [{
            "id": null,
            "text": "The harbour master smuggles.",
            "knownBy": { "scope": "nobody", "beingHidden": false, "knowerIds": [] }
        }]
    }))
    .expect("the UI's keys deserialise");
    let node = save_card(&path, vell, content, None).unwrap();
    assert_eq!(node.hook, "A quiet port.");
    assert_eq!(node.traits, vec!["Fog".to_string(), "Gulls".to_string()]);
    let texts: Vec<&str> = node.secrets.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["The harbour master smuggles."]);
}

#[test]
fn a_label_created_in_the_sample_serialises_with_its_name_and_builtin_flag() {
    let (_dir, path) = sample();
    let label = create_label(&path, "Harbour").unwrap();
    assert_eq!(
        serde_json::to_value(label).unwrap(),
        json!({ "id": label_id_of(&path, "Harbour"), "name": "Harbour", "builtin": false })
    );
}

fn label_id_of(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap()
        .id
}

#[test]
fn tiers_serialise_to_the_golden_fixture() {
    let (dir, path) = sample();
    check("tiers", &dir, world_engine::list_tiers(&path).unwrap());
}

#[test]
fn node_tiers_serialise_to_the_golden_fixture_with_an_inferred_tier_and_a_mismatch() {
    let (dir, path) = sample();
    check(
        "node_tiers",
        &dir,
        world_engine::resolve_tiers(&path, world_engine::EdgeFilter::default()).unwrap(),
    );
}

#[test]
fn a_tree_view_serialises_to_the_golden_fixture_for_a_number_and_for_all_levels() {
    let (dir, path) = sample();
    let kessel = id_of(&path, "Kessel");
    let two = world_engine::tree_view(
        &path,
        Some(kessel),
        world_engine::HopLimit::Hops(2),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    check("tree_view", &dir, two);
    let all = world_engine::tree_view(
        &path,
        Some(kessel),
        world_engine::HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    check("tree_view_all", &dir, all);
}

#[test]
fn a_neighbourhood_serialises_to_the_golden_fixture_for_a_number_and_for_all_hops() {
    let (dir, path) = sample();
    let kessel = id_of(&path, "Kessel");
    let two = world_engine::neighbourhood_page(
        &path,
        kessel,
        world_engine::HopLimit::Hops(2),
        0,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    check("neighbourhood", &dir, two);
    let all = world_engine::neighbourhood_page(
        &path,
        kessel,
        world_engine::HopLimit::All,
        0,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    check("neighbourhood_all", &dir, all);
}

#[test]
fn the_unplaced_page_serialises_to_the_golden_fixture() {
    let (dir, path) = sample();
    let page = world_engine::list_unplaced(&path, 0, world_engine::EdgeFilter::default()).unwrap();
    check("node_page", &dir, page);
}

#[test]
fn a_saved_calendar_serialises_to_the_golden_fixture() {
    let (dir, path) = sample();
    let saved = world_engine::save_calendar(
        &path,
        world_engine::calendar_preset(world_engine::CalendarPreset::Simple12x30),
    )
    .unwrap();
    check("calendar", &dir, saved);
}

#[test]
fn a_saved_era_list_serialises_to_the_golden_fixture() {
    let (dir, path) = sample();
    world_engine::save_calendar(
        &path,
        world_engine::calendar_preset(world_engine::CalendarPreset::Simple12x30),
    )
    .unwrap();
    let saved = world_engine::save_eras(
        &path,
        vec![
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
        ],
    )
    .unwrap();
    check("eras", &dir, saved);
}
