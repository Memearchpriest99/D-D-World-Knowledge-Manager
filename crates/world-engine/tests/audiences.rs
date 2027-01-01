//! The Nodes that know an Edge (ADR 0028, ticket 01), as Known by sets them (ADR 0034, amendment of 2026-12-30). A
//! Node with Edges is shown to an Audience only when one of its Edges is known to it. Tests call the public engine API
//! on real temporary World files.
mod support;

use std::path::Path;

use support::links::{assert_known, assert_public, everyone, nobody, only};
use support::use_temp_checkpoints;
use tempfile::tempdir;
use world_engine::{
    checkpoint_on_open, create_edge, create_node, create_world, delete_node, edges_of_node,
    list_checkpoints, list_unplaced, neighbourhood_page, redo, restore_checkpoint,
    set_edge_known_by, set_node_text, undo, EdgeFilter, EngineError, HopLimit, RestoreChats,
    TextField,
};

fn world() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    (dir, path)
}

fn node(path: &Path, title: &str) -> i64 {
    create_node(path, title).unwrap().id
}

fn mention(title: &str, id: i64) -> String {
    format!("@[{title}](node:{id})")
}

/// The Node ids a neighbourhood shows, sorted.
fn shown(path: &Path, focus: i64, hops: u32, filter: EdgeFilter) -> Vec<i64> {
    let mut ids: Vec<i64> = neighbourhood_page(path, focus, HopLimit::Hops(hops), 0, filter)
        .unwrap()
        .nodes
        .iter()
        .map(|n| n.node.id)
        .collect();
    ids.sort();
    ids
}

fn as_known_to(audience: i64) -> EdgeFilter {
    EdgeFilter {
        audience: Some(audience),
        ..EdgeFilter::default()
    }
}

#[test]
fn an_edge_takes_an_audience_and_everyone_knows_it_again_after() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let sapphire = node(&path, "Sapphire Empire");
    let cult = node(&path, "Cult of the Seven");
    let edge = create_edge(&path, harasia, sapphire, "rules", false)
        .unwrap()
        .id;

    let stored = set_edge_known_by(&path, edge, only(&[cult])).unwrap();
    assert_eq!(stored.knowers[0].title, "Cult of the Seven");
    assert_known(&path, edge, &only(&[cult]));

    set_edge_known_by(&path, edge, everyone()).unwrap();
    assert_public(&path, edge);
}

#[test]
fn a_filtered_neighbourhood_shows_only_what_the_audience_knows_across_two_hops() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let sapphire = node(&path, "Sapphire Empire");
    let guard = node(&path, "Guard");
    let relic = node(&path, "Relic");
    let cult = node(&path, "Cult of the Seven");
    let other = node(&path, "Merchants");
    // Public: Harasia -- Sapphire, and Harasia -- Guard.
    create_edge(&path, harasia, sapphire, "rules", false).unwrap();
    create_edge(&path, harasia, guard, "guards", false).unwrap();
    // Known only by the cult: Sapphire -- Relic.
    let secret = create_edge(&path, sapphire, relic, "hides", false)
        .unwrap()
        .id;
    set_edge_known_by(&path, secret, only(&[cult])).unwrap();

    // The cult reaches the Relic in two hops from Harasia; the merchants do not.
    assert_eq!(
        shown(&path, harasia, 2, as_known_to(cult)),
        vec![harasia, sapphire, guard, relic]
    );
    assert_eq!(
        shown(&path, harasia, 2, as_known_to(other)),
        vec![harasia, sapphire, guard]
    );
    // The DM view (no audience) still shows everything.
    assert_eq!(
        shown(&path, harasia, 2, EdgeFilter::default()),
        vec![harasia, sapphire, guard, relic]
    );
}

#[test]
fn a_member_does_not_inherit_what_its_faction_knows() {
    let (_dir, path) = world();
    let cult = node(&path, "Cult of the Seven");
    let member = node(&path, "Brother Oren");
    let relic = node(&path, "Relic");
    // The cult contains its member (a public containment Edge), and the cult alone knows where the relic is.
    create_edge(&path, cult, member, "contains", true).unwrap();
    let hides = create_edge(&path, cult, relic, "hides", false).unwrap().id;
    set_edge_known_by(&path, hides, only(&[cult])).unwrap();

    assert_eq!(
        shown(&path, member, 3, as_known_to(member)),
        vec![cult, member]
    );
    assert_eq!(
        shown(&path, member, 3, as_known_to(cult)),
        vec![cult, member, relic]
    );
}

#[test]
fn a_node_with_edges_appears_to_an_audience_only_when_one_of_them_is_known_to_it() {
    let (_dir, path) = world();
    let loner = node(&path, "Lonely Hermit");
    let hidden = node(&path, "Buried Gate");
    let cult = node(&path, "Cult");
    let merchants = node(&path, "Merchants");
    let other = node(&path, "Sapphire Empire");
    // The Gate's only Edge is known by the merchants alone.
    let edge = create_edge(&path, hidden, other, "guards", false)
        .unwrap()
        .id;
    set_edge_known_by(&path, edge, only(&[merchants])).unwrap();

    let for_cult: Vec<i64> = list_unplaced(&path, 0, as_known_to(cult))
        .unwrap()
        .nodes
        .iter()
        .map(|n| n.id)
        .collect();
    let for_merchants: Vec<i64> = list_unplaced(&path, 0, as_known_to(merchants))
        .unwrap()
        .nodes
        .iter()
        .map(|n| n.id)
        .collect();

    // A Node with no Edges appears to everyone; the Gate has an Edge only the merchants know.
    assert!(for_cult.contains(&loner));
    assert!(!for_cult.contains(&hidden));
    assert!(for_merchants.contains(&hidden));
}

#[test]
fn a_containment_loop_is_refused_the_same_way_whatever_the_audiences() {
    let (_dir, path) = world();
    let city = node(&path, "Harasia");
    let town = node(&path, "Old Town");
    let contains = create_edge(&path, city, town, "contains", true).unwrap().id;
    set_edge_known_by(&path, contains, only(&[town])).unwrap();

    let refused = create_edge(&path, town, city, "contains", true);

    assert!(
        matches!(refused, Err(EngineError::ContainmentLoop { .. })),
        "the loop check ignores Audiences, so the loop is still refused"
    );
}

#[test]
fn an_edge_whose_only_audience_is_deleted_is_known_to_nobody() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let cult = node(&path, "Cult of the Seven");
    let relic = node(&path, "Relic");
    let edge = create_edge(&path, harasia, relic, "hides", false)
        .unwrap()
        .id;
    set_edge_known_by(&path, edge, only(&[cult])).unwrap();

    delete_node(&path, cult).unwrap();

    assert_known(&path, edge, &nobody());
}

#[test]
fn an_edge_that_the_deleted_node_ends_is_removed_with_it() {
    let (_dir, path) = world();
    let cult = node(&path, "Cult of the Seven");
    let relic = node(&path, "Relic");
    let edge = create_edge(&path, cult, relic, "hides", false).unwrap().id;
    set_edge_known_by(&path, edge, only(&[cult])).unwrap();

    delete_node(&path, cult).unwrap();

    assert!(matches!(
        world_engine::get_edge(&path, edge),
        Err(EngineError::EdgeNotFound(_))
    ));
}

#[test]
fn a_mention_edge_starts_with_no_audience() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let crown = node(&path, "The Old Crown");

    let saved = set_node_text(
        &path,
        harasia,
        TextField::Hook,
        &format!("Once ruled from {}.", mention("The Old Crown", crown)),
        None,
    )
    .unwrap();

    assert_eq!(saved.created.len(), 1);
    let edges = edges_of_node(&path, harasia).unwrap();
    assert_public(&path, edges[0].edge.id);
}

#[test]
fn setting_and_clearing_an_audience_can_be_undone_and_redone() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let relic = node(&path, "Relic");
    let cult = node(&path, "Cult of the Seven");
    let edge = create_edge(&path, harasia, relic, "hides", false)
        .unwrap()
        .id;

    set_edge_known_by(&path, edge, only(&[cult])).unwrap();
    undo(&path).unwrap();
    assert_public(&path, edge);

    redo(&path).unwrap();
    assert_known(&path, edge, &only(&[cult]));
}

#[test]
fn a_checkpoint_restore_brings_the_audiences_back() {
    use_temp_checkpoints();
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let relic = node(&path, "Relic");
    let cult = node(&path, "Cult of the Seven");
    let edge = create_edge(&path, harasia, relic, "hides", false)
        .unwrap()
        .id;
    set_edge_known_by(&path, edge, only(&[cult])).unwrap();

    checkpoint_on_open(&path);
    let checkpoint = list_checkpoints(&path).unwrap()[0].id.clone();
    set_edge_known_by(&path, edge, everyone()).unwrap();
    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_known(&path, edge, &only(&[cult]));
}
