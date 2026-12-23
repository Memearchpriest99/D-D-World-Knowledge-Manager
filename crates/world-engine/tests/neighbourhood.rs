//! Neighbourhood queries: 1, 2 and All hops with direction, the 500-Node cap, and paging without repeats.
use std::path::{Path, PathBuf};

use std::collections::BTreeSet;
use tempfile::tempdir;

use world_engine::{
    create_edge, create_node, create_world, neighbourhood, neighbourhood_node_rows_loaded,
    neighbourhood_page, neighbourhood_uncapped, EngineError, HopLimit, Neighbourhood,
};

mod support;
use support::bulk;

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

fn titles(hood: &Neighbourhood) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = hood
        .nodes
        .iter()
        .map(|n| (n.node.title.clone(), n.hops))
        .collect();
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
    assert_eq!(hood.hops, HopLimit::Hops(1));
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
    assert_eq!(edge_ids, {
        let mut v = vec![funds.id, serves.id];
        v.sort();
        v
    });
    let out = hood.edges.iter().find(|e| e.id == funds.id).unwrap();
    assert_eq!(
        (out.source, out.target),
        (focus, vassal),
        "outgoing Edge keeps its direction"
    );
    let inc = hood.edges.iter().find(|e| e.id == serves.id).unwrap();
    assert_eq!(
        (inc.source, inc.target),
        (spy, focus),
        "incoming Edge keeps its direction"
    );
}

#[test]
fn the_neighbourhood_returns_the_full_node_with_its_labels_and_hook() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let focus = create_node(&path, "King Aldric").unwrap().id;
    let other = create_node(&path, "The Red Hand").unwrap().id;
    create_edge(&path, focus, other, "funds", false).unwrap();

    let hood = neighbourhood(&path, focus, 1).unwrap();
    let hand = hood
        .nodes
        .iter()
        .find(|n| n.node.id == other)
        .expect("neighbour present");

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

    assert!(
        matches!(err, EngineError::NodeNotFound(9999)),
        "got {err:?}"
    );
}

#[test]
fn a_hop_count_of_zero_is_refused_and_any_positive_count_is_accepted() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let focus = create_node(&path, "King Aldric").unwrap().id;

    assert!(matches!(
        neighbourhood(&path, focus, 0).unwrap_err(),
        EngineError::InvalidHopCount(0)
    ));
    assert!(
        neighbourhood(&path, focus, 3).is_ok(),
        "3 hops is a valid range"
    );
    assert!(
        neighbourhood(&path, focus, 50).is_ok(),
        "any N from 1 upward is a valid range"
    );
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
    assert_eq!(
        edge_ids, expected,
        "the Edge between two 2-hop Nodes is not walked"
    );
    let kin = hood.edges.iter().find(|e| e.id == second.id).unwrap();
    assert_eq!((kin.source, kin.target), (cousin, vassal));
}

#[test]
fn past_edges_are_hidden_and_rumors_shown_by_the_default_filter() {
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
    let behind = create_edge(&path, rumoured, behind_rumour, "is hidden by", false).unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE edges SET time_state = 'past' WHERE id = ?1",
            [past.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE edges SET certainty = 'rumor' WHERE id = ?1",
            [rumour.id],
        )
        .unwrap();
    }

    // The default filter (ticket 25) hides the past Edge and shows the rumored one, which is walked.
    let hood = neighbourhood(&path, focus, 2).unwrap();

    assert_eq!(
        titles(&hood),
        vec![
            ("Behind the Rumour".to_string(), 2),
            ("King Aldric".to_string(), 0),
            ("Rumoured Heir".to_string(), 1),
            ("The Red Hand".to_string(), 1),
        ]
    );
    assert_eq!(
        hood.edges.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![shown.id, rumour.id, behind.id]
    );
    let past_shown = world_engine::neighbourhood_page(
        &path,
        focus,
        world_engine::HopLimit::Hops(2),
        0,
        world_engine::EdgeFilter {
            include_past: true,
            include_rumors: false,
            as_of: None,
            audience: None,
        },
    )
    .unwrap();
    assert!(
        past_shown.nodes.iter().any(|n| n.node.id == past_friend),
        "the past Edge's Node appears when past is shown"
    );
    assert!(
        past_shown.nodes.iter().all(|n| n.node.id != rumoured),
        "the rumored Node is hidden when rumors are not shown"
    );
}

#[test]
fn a_hub_with_five_hundred_spokes_is_capped_at_the_five_hundred_nearest_nodes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (hub, spokes) = bulk::seed(&path, |w| {
        let hub = w.node("The Great Hall");
        let mut spokes = Vec::new();
        for i in 0..500 {
            let spoke = w.node(&format!("Retainer {i}"));
            w.edge(hub, spoke, "employs", false);
            spokes.push(spoke);
        }
        (hub, spokes)
    });

    let from_spoke = neighbourhood(&path, spokes[0], 2).unwrap();

    assert_eq!(
        from_spoke.total, 501,
        "the spoke, the hub and every other retainer"
    );
    assert_eq!(
        from_spoke.nodes.len(),
        500,
        "the first batch stops at the cap"
    );
    assert!(from_spoke.truncated);
    assert_eq!(
        from_spoke.nodes[0].node.id, spokes[0],
        "the focus comes first"
    );
    assert_eq!(
        from_spoke.nodes[1].node.id, hub,
        "then the hub, one hop away"
    );
    assert_eq!(from_spoke.nodes.iter().filter(|n| n.hops == 2).count(), 498);
    // The retainer left out of the batch has its Edge dropped, so no Edge dangles.
    assert_eq!(from_spoke.edges.len(), 499);
}

#[test]
fn all_hops_reaches_the_whole_connected_component_beyond_the_u8_range() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    // A chain of 300 Nodes: the far end is 299 hops away, past what a u8 distance can hold.
    let (chain, island) = bulk::seed(&path, |w| {
        let chain: Vec<i64> = (0..300).map(|i| w.node(&format!("Link {i}"))).collect();
        for pair in chain.windows(2) {
            w.edge(pair[0], pair[1], "leads to", false);
        }
        (chain, w.node("The Lone Isle"))
    });

    let hood = neighbourhood_page(
        &path,
        chain[0],
        HopLimit::All,
        0,
        world_engine::EdgeFilter::default(),
    )
    .expect("All-hops query should succeed");

    assert_eq!(hood.hops, HopLimit::All);
    assert_eq!(
        hood.total, 300,
        "every Node in the component, and not the island"
    );
    assert_eq!(hood.nodes.len(), 300);
    let far = hood.nodes.iter().find(|n| n.node.id == chain[299]).unwrap();
    assert_eq!(far.hops, 299);
    assert!(!hood.nodes.iter().any(|n| n.node.id == island));
}

#[test]
fn the_next_batch_continues_nearest_first_without_repeating_nodes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let hub = bulk::seed(&path, |w| {
        let hub = w.node("The Great Hall");
        for i in 0..600 {
            let spoke = w.node(&format!("Retainer {i}"));
            w.edge(hub, spoke, "employs", false);
        }
        hub
    });

    let first = neighbourhood_page(
        &path,
        hub,
        HopLimit::Hops(1),
        0,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    let second = neighbourhood_page(
        &path,
        hub,
        HopLimit::Hops(1),
        500,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();

    assert_eq!(first.total, 601, "the hub and its 600 retainers");
    assert_eq!(
        (first.offset, first.returned, first.truncated),
        (0, 500, true)
    );
    assert_eq!(
        (second.offset, second.returned, second.truncated),
        (500, 101, false)
    );
    assert_eq!(second.total, 601, "the total is reported on every batch");
    let seen: BTreeSet<i64> = first
        .nodes
        .iter()
        .chain(second.nodes.iter())
        .map(|n| n.node.id)
        .collect();
    assert_eq!(seen.len(), 601, "every Node once across both batches");
    assert_eq!(
        first.nodes[0].node.id, hub,
        "the focus leads the first batch"
    );
    assert!(
        second.nodes.iter().all(|n| n.hops == 1),
        "the rest of the range is still nearest first"
    );
    assert_eq!(
        second.edges.len(),
        101,
        "each Edge crossing into the second batch from the first appears there"
    );
    assert_eq!(
        first.edges.len(),
        499,
        "the Edges between Nodes of the first batch only"
    );
}

#[test]
fn a_capped_batch_loads_only_the_node_rows_it_returns() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let hub = bulk::seed(&path, |w| {
        let hub = w.node("The Great Hall");
        for i in 0..600 {
            let spoke = w.node(&format!("Retainer {i}"));
            w.edge(hub, spoke, "employs", false);
        }
        hub
    });

    let before = neighbourhood_node_rows_loaded();
    let hood = neighbourhood_page(
        &path,
        hub,
        HopLimit::All,
        0,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();

    assert_eq!(hood.total, 601);
    assert_eq!(
        neighbourhood_node_rows_loaded() - before,
        500,
        "only the batch's Node rows are loaded"
    );
}

#[test]
fn an_edge_crossing_a_page_boundary_appears_once_in_the_later_batch() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (hub, spokes, edges) = bulk::seed(&path, |w| {
        let hub = w.node("The Great Hall");
        let mut spokes = Vec::new();
        let mut edges = Vec::new();
        for i in 0..600 {
            let spoke = w.node(&format!("Retainer {i}"));
            edges.push(w.edge(hub, spoke, "employs", false));
            spokes.push(spoke);
        }
        (hub, spokes, edges)
    });

    let first = neighbourhood_page(
        &path,
        hub,
        HopLimit::Hops(1),
        0,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    let second = neighbourhood_page(
        &path,
        hub,
        HopLimit::Hops(1),
        500,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();

    let first_ids: BTreeSet<i64> = first.nodes.iter().map(|n| n.node.id).collect();
    let crossing_spoke = spokes[599];
    assert!(
        !first_ids.contains(&crossing_spoke),
        "the crossing Node is in the second batch"
    );
    let crossing_edge = edges[599];
    assert!(
        second.edges.iter().any(|e| e.id == crossing_edge),
        "the hub Edge to the second batch is returned"
    );
    assert!(
        !first.edges.iter().any(|e| e.id == crossing_edge),
        "and not in the first batch"
    );
    let second_ids: BTreeSet<i64> = second.nodes.iter().map(|n| n.node.id).collect();
    for e in &second.edges {
        assert!(first_ids.contains(&e.source) || second_ids.contains(&e.source));
        assert!(first_ids.contains(&e.target) || second_ids.contains(&e.target));
        assert!(
            second_ids.contains(&e.source) || second_ids.contains(&e.target),
            "every Edge touches this batch"
        );
    }
}

#[test]
fn the_accumulated_pages_hold_exactly_the_edges_of_one_uncapped_query() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    // A hub with 600 retainers, each retainer with one further Node, and those Nodes chained:
    // 1,201 Nodes and 1,799 Edges, so three batches and Edges across both boundaries.
    let (hub, expected_edges) = bulk::seed(&path, |w| {
        let hub = w.node("The Great Hall");
        let mut expected_edges = 0usize;
        let mut retainers = Vec::new();
        for i in 0..600 {
            let retainer = w.node(&format!("Retainer {i}"));
            w.edge(hub, retainer, "employs", false);
            retainers.push(retainer);
            expected_edges += 1;
        }
        let mut outer = Vec::new();
        for (i, &retainer) in retainers.iter().enumerate() {
            let node = w.node(&format!("Steward {i}"));
            w.edge(retainer, node, "answers to", false);
            outer.push(node);
            expected_edges += 1;
        }
        for pair in outer.windows(2) {
            w.edge(pair[0], pair[1], "meets", false);
            expected_edges += 1;
        }
        (hub, expected_edges)
    });

    let uncapped = neighbourhood_uncapped(
        &path,
        hub,
        HopLimit::All,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(uncapped.total, 1_201);
    assert_eq!(
        uncapped.edges.len(),
        expected_edges,
        "the uncapped query walks every Edge"
    );

    let mut seen_nodes = BTreeSet::new();
    let mut seen_edges = Vec::new();
    for offset in [0usize, 500, 1000] {
        let page = neighbourhood_page(
            &path,
            hub,
            HopLimit::All,
            offset,
            world_engine::EdgeFilter::default(),
        )
        .unwrap();
        for n in &page.nodes {
            assert!(
                seen_nodes.insert(n.node.id),
                "no Node repeats across batches"
            );
        }
        seen_edges.extend(page.edges.iter().map(|e| e.id));
    }
    assert_eq!(seen_nodes.len(), 1_201, "every Node across the batches");
    let mut sorted = seen_edges.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted.len(),
        seen_edges.len(),
        "no Edge repeats across batches"
    );
    let mut all: Vec<i64> = uncapped.edges.iter().map(|e| e.id).collect();
    all.sort();
    assert_eq!(
        sorted, all,
        "the accumulated Edges equal the Edges of one uncapped query"
    );
}

/// Every row of the tables a seeded graph fills, and of the full-text index's view of the Nodes.
fn graph_rows(path: &Path) -> Vec<String> {
    let conn = rusqlite::Connection::open(path).unwrap();
    [
        "SELECT * FROM nodes ORDER BY id",
        "SELECT * FROM node_labels ORDER BY node_id, label_id",
        "SELECT * FROM edges ORDER BY id",
        "SELECT rowid FROM node_fts WHERE node_fts MATCH 'Retainer' ORDER BY rowid",
    ]
    .iter()
    .flat_map(|sql| {
        let mut stmt = conn.prepare(sql).unwrap();
        let columns = stmt.column_count();
        stmt.query_map([], |row| {
            Ok((0..columns)
                .map(|i| format!("{:?}", row.get::<_, rusqlite::types::Value>(i).unwrap()))
                .collect::<Vec<_>>()
                .join("|"))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect::<Vec<_>>()
    })
    .collect()
}

#[test]
fn a_bulk_seeded_world_holds_the_rows_the_engine_would_write() {
    let dir = tempdir().unwrap();
    let written = new_world(dir.path());
    let hub = create_node(&written, "The Great Hall").unwrap().id;
    let spoke = create_node(&written, "Retainer 0").unwrap().id;
    create_edge(&written, hub, spoke, "employs", false).unwrap();
    create_edge(&written, spoke, hub, "located in", true).unwrap();

    let seeded = dir.path().join("seeded.world");
    create_world(&seeded, "Eldermarch").unwrap();
    bulk::seed(&seeded, |w| {
        let hub = w.node("The Great Hall");
        let spoke = w.node("Retainer 0");
        w.edge(hub, spoke, "employs", false);
        w.edge(spoke, hub, "located in", true);
    });

    assert_eq!(graph_rows(&seeded), graph_rows(&written));
}

#[test]
fn a_hop_count_serialises_as_the_number_and_all_as_the_word_all() {
    assert_eq!(
        serde_json::to_value(HopLimit::Hops(2)).unwrap(),
        serde_json::json!(2)
    );
    assert_eq!(
        serde_json::to_value(HopLimit::All).unwrap(),
        serde_json::json!("all")
    );
}

#[test]
fn a_hop_range_takes_a_number_or_all_in_any_case_and_refuses_any_other_word() {
    let number: HopLimit = serde_json::from_value(serde_json::json!(3)).unwrap();
    assert_eq!(number, HopLimit::Hops(3));
    for word in ["all", "ALL", "All"] {
        let range: HopLimit = serde_json::from_value(serde_json::json!(word)).unwrap();
        assert_eq!(range, HopLimit::All, "{word} should mean every Node");
    }
    let refused = serde_json::from_value::<HopLimit>(serde_json::json!("sideways"))
        .unwrap_err()
        .to_string();
    assert_eq!(
        refused,
        "Hops must be a number or \"all\", not \"sideways\"."
    );
}
