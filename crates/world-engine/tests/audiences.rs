//! Audiences on Edges (ADR 0028, ticket 01). An Edge with no Audience is known to everyone; otherwise it is known to
//! its Audience Nodes. A Node with Edges is shown to an Audience only when one of its Edges is known to it. Tests call
//! the public engine API on real temporary World files.
mod support;

use std::path::Path;

use support::use_temp_checkpoints;
use tempfile::tempdir;
use world_engine::{
    accept_session_edge, checkpoint_on_open, create_edge, create_node, create_world, delete_node,
    edge_audiences_of_node, get_node, list_checkpoints, list_unplaced, neighbourhood_page, redo,
    restore_checkpoint, set_edge_audiences, set_node_text, undo, EdgeFilter, EngineError, HopLimit,
    RestoreChats, TextField,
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
fn an_edge_takes_audiences_and_clears_them_and_empty_means_everyone() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let sapphire = node(&path, "Sapphire Empire");
    let cult = node(&path, "Cult of the Seven");
    let edge = create_edge(&path, harasia, sapphire, "rules", false)
        .unwrap()
        .id;

    let stored = set_edge_audiences(&path, edge, &[cult]).unwrap();
    assert_eq!(stored.iter().map(|n| n.id).collect::<Vec<_>>(), vec![cult]);
    let of_harasia = edge_audiences_of_node(&path, harasia).unwrap();
    assert_eq!(of_harasia.len(), 1);
    assert_eq!(of_harasia[0].edge_id, edge);
    assert_eq!(of_harasia[0].audiences[0].title, "Cult of the Seven");

    set_edge_audiences(&path, edge, &[]).unwrap();
    assert!(edge_audiences_of_node(&path, harasia).unwrap().is_empty());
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
    set_edge_audiences(&path, secret, &[cult]).unwrap();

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
    set_edge_audiences(&path, hides, &[cult]).unwrap();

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
    set_edge_audiences(&path, edge, &[merchants]).unwrap();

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
    set_edge_audiences(&path, contains, &[town]).unwrap();

    let refused = create_edge(&path, town, city, "contains", true);

    assert!(
        matches!(refused, Err(EngineError::ContainmentLoop { .. })),
        "the loop check ignores Audiences, so the loop is still refused"
    );
}

#[test]
fn deleting_the_only_audience_of_a_surviving_edge_is_refused_and_lists_the_edges() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let cult = node(&path, "Cult of the Seven");
    let relic = node(&path, "Relic");
    let edge = create_edge(&path, harasia, relic, "hides", false)
        .unwrap()
        .id;
    set_edge_audiences(&path, edge, &[cult]).unwrap();

    match delete_node(&path, cult) {
        Err(EngineError::SoleAudience {
            name,
            count,
            edge_ids,
            edge_names,
        }) => {
            assert_eq!(name, "Cult of the Seven");
            assert_eq!(count, 1);
            assert_eq!(edge_ids, vec![edge]);
            assert_eq!(edge_names, vec!["Harasia —hides→ Relic".to_string()]);
        }
        other => panic!("expected the sole-Audience refusal, got {other:?}"),
    }
    assert_eq!(get_node(&path, cult).unwrap().title, "Cult of the Seven");
    assert_eq!(
        edge_audiences_of_node(&path, harasia).unwrap()[0].edge_id,
        edge
    );

    // Another Audience first, and the delete goes through: the Edge stays known to someone.
    let merchants = node(&path, "Merchants");
    set_edge_audiences(&path, edge, &[cult, merchants]).unwrap();
    delete_node(&path, cult).unwrap();
    let left = &edge_audiences_of_node(&path, harasia).unwrap()[0];
    assert_eq!(
        left.audiences.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![merchants]
    );
}

#[test]
fn an_edge_that_the_deleted_node_ends_is_removed_with_it_and_is_not_refused() {
    let (_dir, path) = world();
    let cult = node(&path, "Cult of the Seven");
    let relic = node(&path, "Relic");
    let edge = create_edge(&path, cult, relic, "hides", false).unwrap().id;
    set_edge_audiences(&path, edge, &[cult]).unwrap();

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
    assert!(edge_audiences_of_node(&path, harasia).unwrap().is_empty());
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

    set_edge_audiences(&path, edge, &[cult]).unwrap();
    undo(&path).unwrap();
    assert!(edge_audiences_of_node(&path, harasia).unwrap().is_empty());

    redo(&path).unwrap();
    assert_eq!(
        edge_audiences_of_node(&path, harasia).unwrap()[0].edge_id,
        edge
    );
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
    set_edge_audiences(&path, edge, &[cult]).unwrap();

    checkpoint_on_open(&path);
    let checkpoint = list_checkpoints(&path).unwrap()[0].id.clone();
    set_edge_audiences(&path, edge, &[]).unwrap();
    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(
        edge_audiences_of_node(&path, harasia).unwrap()[0].audiences[0].id,
        cult
    );
}

// --- Story 29: a session Edge whose Audience title matches more than one Node is refused, not guessed ---

#[test]
fn accepting_an_edge_whose_audience_title_matches_two_nodes_is_refused_and_names_both() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let kazan = node(&path, "Kazan");
    let first = node(&path, "The Cult");
    let second = node(&path, "the cult");

    match accept_session_edge(&path, harasia, kazan, "rules", Some("THE CULT")) {
        Err(EngineError::AmbiguousAudience { title, node_ids }) => {
            assert_eq!(title, "THE CULT");
            assert_eq!(node_ids, vec![first, second]);
        }
        other => panic!("expected the ambiguous-Audience refusal, got {other:?}"),
    }
    let message = accept_session_edge(&path, harasia, kazan, "rules", Some("the cult"))
        .unwrap_err()
        .to_string();
    assert!(
        message.contains(&format!("Node {first}")) && message.contains(&format!("Node {second}"))
    );
    assert!(
        edge_audiences_of_node(&path, harasia).unwrap().is_empty(),
        "nothing was saved: no Edge was made"
    );
}

#[test]
fn accepting_an_edge_with_one_matching_audience_uses_that_node_and_a_new_title_makes_a_stub() {
    let (_dir, path) = world();
    let harasia = node(&path, "Harasia");
    let kazan = node(&path, "Kazan");
    let cult = node(&path, "The Cult");

    let edge = accept_session_edge(&path, harasia, kazan, "rules", Some("the CULT")).unwrap();
    let known = edge_audiences_of_node(&path, harasia).unwrap();
    assert_eq!(known.len(), 1);
    assert_eq!(known[0].edge_id, edge.id);
    assert_eq!(known[0].audiences[0].id, cult);

    accept_session_edge(&path, harasia, kazan, "fears", Some("Brand New Faction")).unwrap();
    let stubs: Vec<String> = edge_audiences_of_node(&path, harasia)
        .unwrap()
        .into_iter()
        .flat_map(|e| e.audiences)
        .map(|n| n.title)
        .collect();
    assert!(stubs.contains(&"Brand New Faction".to_string()));
}
