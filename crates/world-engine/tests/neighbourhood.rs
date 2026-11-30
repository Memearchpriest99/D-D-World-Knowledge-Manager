use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{create_edge, create_node, create_world, neighbourhood, EngineError, Neighbourhood};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn titles(hood: &Neighbourhood) -> Vec<(String, u8)> {
    let mut out: Vec<(String, u8)> = hood.nodes.iter().map(|n| (n.node.title.clone(), n.hops)).collect();
    out.sort();
    out
}

#[test]
fn a_one_hop_neighbourhood_has_the_focus_and_its_direct_neighbours_in_both_directions() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let focus = create_node(&path, "King Aldric").unwrap().id;
    let vassal = create_node(&path, "Lord Mire").unwrap().id;
    let spy = create_node(&path, "The Whisperer").unwrap().id;
    let unrelated = create_node(&path, "The Far Isles").unwrap().id;
    let funds = create_edge(&path, focus, vassal, "funds", false).unwrap();
    let serves = create_edge(&path, spy, focus, "reports to", false).unwrap();
    create_edge(&path, vassal, unrelated, "trades with", false).unwrap();

    let hood = neighbourhood(&path, focus, 1).expect("1-hop query should succeed");

    assert_eq!(hood.focus_id, focus);
    assert_eq!(hood.hops, 1);
    assert_eq!(
        titles(&hood),
        vec![
            ("King Aldric".to_string(), 0),
            ("Lord Mire".to_string(), 1),
            ("The Whisperer".to_string(), 1),
        ]
    );
    let mut edge_ids: Vec<i64> = hood.edges.iter().map(|e| e.id).collect();
    edge_ids.sort();
    assert_eq!(edge_ids, { let mut v = vec![funds.id, serves.id]; v.sort(); v });
    let out = hood.edges.iter().find(|e| e.id == funds.id).unwrap();
    assert_eq!((out.source, out.target), (focus, vassal), "outgoing Edge keeps its direction");
    let inc = hood.edges.iter().find(|e| e.id == serves.id).unwrap();
    assert_eq!((inc.source, inc.target), (spy, focus), "incoming Edge keeps its direction");
}

#[test]
fn the_neighbourhood_returns_the_full_node_with_its_labels_and_hook() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let focus = create_node(&path, "King Aldric").unwrap().id;
    let other = create_node(&path, "The Red Hand").unwrap().id;
    create_edge(&path, focus, other, "funds", false).unwrap();

    let hood = neighbourhood(&path, focus, 1).unwrap();
    let hand = hood.nodes.iter().find(|n| n.node.id == other).expect("neighbour present");

    assert_eq!(hand.node.title, "The Red Hand");
    assert_eq!(hand.hops, 1);
}

#[test]
fn a_neighbourhood_of_a_node_with_no_edges_is_just_that_node() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let lonely = create_node(&path, "The Hermit").unwrap().id;

    let hood = neighbourhood(&path, lonely, 2).unwrap();

    assert_eq!(titles(&hood), vec![("The Hermit".to_string(), 0)]);
    assert!(hood.edges.is_empty());
}

#[test]
fn a_neighbourhood_of_a_missing_node_is_rejected() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    let err = neighbourhood(&path, 9999, 1).unwrap_err();

    assert!(matches!(err, EngineError::NodeNotFound(9999)), "got {err:?}");
}

#[test]
fn only_one_or_two_hops_are_accepted() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let focus = create_node(&path, "King Aldric").unwrap().id;

    assert!(matches!(neighbourhood(&path, focus, 0).unwrap_err(), EngineError::InvalidHopCount(0)));
    assert!(matches!(neighbourhood(&path, focus, 3).unwrap_err(), EngineError::InvalidHopCount(3)));
}

#[test]
fn a_two_hop_neighbourhood_reaches_neighbours_of_neighbours_and_reports_distance() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let focus = create_node(&path, "King Aldric").unwrap().id;
    let vassal = create_node(&path, "Lord Mire").unwrap().id;
    let cousin = create_node(&path, "Cousin Ash").unwrap().id;
    let far = create_node(&path, "The Far Isles").unwrap().id;
    let first = create_edge(&path, focus, vassal, "funds", false).unwrap();
    let second = create_edge(&path, cousin, vassal, "is kin of", false).unwrap();
    create_edge(&path, far, cousin, "trades with", false).unwrap();

    let hood = neighbourhood(&path, focus, 2).unwrap();

    assert_eq!(
        titles(&hood),
        vec![
            ("Cousin Ash".to_string(), 2),
            ("King Aldric".to_string(), 0),
            ("Lord Mire".to_string(), 1),
        ]
    );
    let mut edge_ids: Vec<i64> = hood.edges.iter().map(|e| e.id).collect();
    edge_ids.sort();
    let mut expected = vec![first.id, second.id];
    expected.sort();
    assert_eq!(edge_ids, expected, "the Edge between two 2-hop Nodes is not walked");
    let kin = hood.edges.iter().find(|e| e.id == second.id).unwrap();
    assert_eq!((kin.source, kin.target), (cousin, vassal));
}

#[test]
fn past_and_rumor_edges_are_not_traversed_in_phase_one() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let focus = create_node(&path, "King Aldric").unwrap().id;
    let visible = create_node(&path, "The Red Hand").unwrap().id;
    let past_friend = create_node(&path, "Old Friend").unwrap().id;
    let rumoured = create_node(&path, "Rumoured Heir").unwrap().id;
    let behind_rumour = create_node(&path, "Behind the Rumour").unwrap().id;
    let shown = create_edge(&path, focus, visible, "funds", false).unwrap();
    let past = create_edge(&path, focus, past_friend, "was allied with", false).unwrap();
    let rumour = create_edge(&path, focus, rumoured, "may have fathered", false).unwrap();
    create_edge(&path, rumoured, behind_rumour, "is hidden by", false).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute("UPDATE edges SET time_state = 'past' WHERE id = ?1", [past.id]).unwrap();
        conn.execute("UPDATE edges SET certainty = 'rumor' WHERE id = ?1", [rumour.id]).unwrap();
    }

    let hood = neighbourhood(&path, focus, 2).unwrap();

    assert_eq!(titles(&hood), vec![("King Aldric".to_string(), 0), ("The Red Hand".to_string(), 1)]);
    assert_eq!(hood.edges.iter().map(|e| e.id).collect::<Vec<_>>(), vec![shown.id]);
}

#[test]
fn a_hub_with_five_hundred_spokes_is_returned_in_full_at_two_hops() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let hub = create_node(&path, "The Great Hall").unwrap().id;
    let mut spokes = Vec::new();
    for i in 0..500 {
        let spoke = create_node(&path, &format!("Retainer {i}")).unwrap().id;
        create_edge(&path, hub, spoke, "employs", false).unwrap();
        spokes.push(spoke);
    }

    let from_spoke = neighbourhood(&path, spokes[0], 2).unwrap();

    assert_eq!(from_spoke.nodes.len(), 501, "the spoke, the hub and every other retainer");
    assert_eq!(from_spoke.edges.len(), 500);
    assert_eq!(from_spoke.nodes.iter().filter(|n| n.hops == 2).count(), 499);
}
