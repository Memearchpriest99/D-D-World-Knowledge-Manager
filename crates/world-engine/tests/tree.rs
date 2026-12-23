//! Tree query: containers above their contents, levels from a focus, first-container placement, unplaced Nodes and the loop guard.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use std::collections::BTreeSet;
use tempfile::tempdir;

use rusqlite::{params, Connection};
use world_engine::{
    assign_label_to_tier, create_edge, create_label, create_node, create_world, list_tiers,
    list_unplaced, resolve_tiers, tree_view, HopLimit, NODE_CAP,
};

mod support;
use support::bulk;

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

/// A child is contained by its container: create_edge(path, child, container, _, true).
fn contains(path: &Path, container: i64, child: i64) -> i64 {
    create_edge(path, child, container, "located in", true)
        .unwrap()
        .id
}

/// Depth of each shown Node by id.
fn depths(view: &world_engine::TreeView) -> BTreeMap<i64, u32> {
    view.nodes.iter().map(|n| (n.node.id, n.depth)).collect()
}

#[test]
fn a_focus_shows_itself_and_n_levels_of_what_it_contains_but_not_its_containers() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let container = create_node(&path, "The Sapphire Empire").unwrap().id;
    let focus = create_node(&path, "Harasia").unwrap().id;
    let town = create_node(&path, "Mire").unwrap().id;
    let inn = create_node(&path, "The Drowned Inn").unwrap().id;
    let cellar = create_node(&path, "The Cellar").unwrap().id;
    contains(&path, container, focus);
    contains(&path, focus, town);
    contains(&path, town, inn);
    contains(&path, inn, cellar);

    let one = tree_view(
        &path,
        Some(focus),
        HopLimit::Hops(1),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(depths(&one), BTreeMap::from([(focus, 0), (town, 1)]));

    let two = tree_view(
        &path,
        Some(focus),
        HopLimit::Hops(2),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        depths(&two),
        BTreeMap::from([(focus, 0), (town, 1), (inn, 2)])
    );

    let all = tree_view(
        &path,
        Some(focus),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        depths(&all),
        BTreeMap::from([(focus, 0), (town, 1), (inn, 2), (cellar, 3)])
    );
    assert!(
        !all.nodes.iter().any(|n| n.node.id == container),
        "the focus's own container is not shown"
    );
    assert_eq!(all.total, 4);
    assert!(!all.truncated);
}

fn ids(view: &world_engine::TreeView) -> Vec<i64> {
    view.nodes.iter().map(|n| n.node.id).collect()
}

#[test]
fn with_no_focus_the_top_levels_of_every_tree_are_shown_largest_tree_first() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    // Created small, medium, big so that creation order is not size order.
    let small = create_node(&path, "Small Hamlet").unwrap().id;
    let small_child = create_node(&path, "Small Well").unwrap().id;
    contains(&path, small, small_child);
    let medium = create_node(&path, "Middling Town").unwrap().id;
    let medium_kids: Vec<i64> = (0..3)
        .map(|i| create_node(&path, &format!("Medium Ward {i}")).unwrap().id)
        .collect();
    for &kid in &medium_kids {
        contains(&path, medium, kid);
    }
    let big = create_node(&path, "Great Realm").unwrap().id;
    let big_kids: Vec<i64> = (0..6)
        .map(|i| create_node(&path, &format!("Province {i}")).unwrap().id)
        .collect();
    for &kid in &big_kids {
        contains(&path, big, kid);
    }

    let top = tree_view(
        &path,
        None,
        HopLimit::Hops(1),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        ids(&top),
        vec![big, medium, small],
        "roots, largest tree first"
    );
    assert!(top.nodes.iter().all(|n| n.depth == 0));
    assert!(!top.truncated);
    assert_eq!(top.total, 3);

    let two = tree_view(
        &path,
        None,
        HopLimit::Hops(2),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(two.total, 3 + 1 + 3 + 6, "roots plus their children");
    let expected_depths = BTreeMap::from([(big, 0), (medium, 0), (small, 0), (small_child, 1)]);
    let shown = depths(&two);
    for (id, depth) in expected_depths {
        assert_eq!(shown.get(&id), Some(&depth));
    }
    assert_eq!(two.nodes.len(), 13);
    assert!(two
        .nodes
        .iter()
        .filter(|n| n.depth == 1)
        .all(|n| n.node.id != big));
}

#[test]
fn a_node_with_two_containers_sits_under_the_earlier_one_and_both_edges_are_returned() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let first = create_node(&path, "The Guild of Salt").unwrap().id;
    let second = create_node(&path, "The Harbour Court").unwrap().id;
    let shared = create_node(&path, "The Salt Quay").unwrap().id;
    let earlier = contains(&path, first, shared);
    let later = contains(&path, second, shared);

    let view = tree_view(
        &path,
        None,
        HopLimit::Hops(2),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();

    let quay = view
        .nodes
        .iter()
        .find(|n| n.node.id == shared)
        .expect("the shared Node is shown once");
    assert_eq!(view.nodes.iter().filter(|n| n.node.id == shared).count(), 1);
    assert_eq!(
        quay.parent_id,
        Some(first),
        "the earlier containment Edge is the parent"
    );
    let mut edge_ids: Vec<i64> = view.edges.iter().map(|e| e.id).collect();
    edge_ids.sort();
    assert_eq!(
        edge_ids,
        vec![earlier, later],
        "both containment Edges are drawn"
    );
}

#[test]
fn a_redundant_shortcut_is_returned_like_any_other_containment_edge() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let realm = create_node(&path, "The Realm").unwrap().id;
    let province = create_node(&path, "The Province").unwrap().id;
    let town = create_node(&path, "The Town").unwrap().id;
    let e_province = contains(&path, realm, province);
    let e_town = contains(&path, province, town);
    let e_shortcut = contains(&path, realm, town);

    let view = tree_view(
        &path,
        Some(realm),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();

    assert_eq!(view.total, 3);
    let mut edge_ids: Vec<i64> = view.edges.iter().map(|e| e.id).collect();
    edge_ids.sort();
    assert_eq!(
        edge_ids,
        vec![e_province, e_town, e_shortcut],
        "the shortcut is drawn too"
    );
    let town_node = view.nodes.iter().find(|n| n.node.id == town).unwrap();
    assert_eq!(
        town_node.parent_id,
        Some(province),
        "the earliest containment Edge wins"
    );
    assert_eq!(
        town_node.depth, 1,
        "depth is the shortest containment distance, through the shortcut"
    );
}

#[test]
fn the_unplaced_count_and_list_cover_nodes_in_no_containment_relationship() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let realm = create_node(&path, "The Realm").unwrap().id;
    let town = create_node(&path, "The Town").unwrap().id;
    contains(&path, realm, town);
    let loner = create_node(&path, "A Lone Hermit").unwrap().id;
    let rumour_only = create_node(&path, "The Rumoured Ship").unwrap().id;
    let plain_partner = create_node(&path, "The Wandering Bard").unwrap().id;
    create_edge(&path, rumour_only, plain_partner, "is linked to", false).unwrap();

    let focused = tree_view(
        &path,
        Some(realm),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    let top = tree_view(
        &path,
        None,
        HopLimit::Hops(1),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        focused.unplaced_count, 3,
        "counted over the whole World, whatever the focus"
    );
    assert_eq!(top.unplaced_count, 3);

    let page = list_unplaced(&path, 0, world_engine::EdgeFilter::default()).unwrap();
    let listed: BTreeSet<i64> = page.nodes.iter().map(|n| n.id).collect();
    assert_eq!(listed, BTreeSet::from([loner, rumour_only, plain_partner]));
    assert_eq!((page.total, page.returned, page.truncated), (3, 3, false));
    let hermit = page.nodes.iter().find(|n| n.id == loner).unwrap();
    assert_eq!(hermit.title, "A Lone Hermit");
}

#[test]
fn other_links_are_returned_only_when_asked_for() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let realm = create_node(&path, "The Realm").unwrap().id;
    let town = create_node(&path, "The Town").unwrap().id;
    let containment = contains(&path, realm, town);
    let rule = create_edge(&path, realm, town, "rules", false).unwrap().id;
    let outsider = create_node(&path, "The Distant Isle").unwrap().id;
    create_edge(&path, town, outsider, "trades with", false).unwrap();

    let without = tree_view(
        &path,
        Some(realm),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        without.edges.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![containment]
    );

    let with = tree_view(
        &path,
        Some(realm),
        HopLimit::All,
        0,
        true,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    let mut ids: Vec<i64> = with.edges.iter().map(|e| e.id).collect();
    ids.sort();
    assert_eq!(
        ids,
        vec![containment, rule],
        "the link to a Node outside the tree is never drawn"
    );
}

#[test]
fn each_node_carries_its_tier_inferred_flag_and_mismatch_warning() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let sanctum = create_label(&path, "Sanctum").unwrap().id;
    let ward = create_label(&path, "Ward").unwrap().id;
    let tiers = list_tiers(&path).unwrap();
    let planet = tiers.iter().find(|t| t.name == "Planet").unwrap().id;
    let city = tiers.iter().find(|t| t.name == "City").unwrap().id;
    assign_label_to_tier(&path, sanctum, planet).unwrap();
    assign_label_to_tier(&path, ward, city).unwrap();

    let top = create_node(&path, "Eldermarch").unwrap().id;
    world_engine::set_node_labels(&path, top, &[sanctum]).unwrap();
    let plain = create_node(&path, "The Mere").unwrap().id;
    contains(&path, top, plain);
    let cellar = create_node(&path, "The Cellar Hub").unwrap().id;
    world_engine::set_node_labels(&path, cellar, &[ward]).unwrap();
    contains(&path, plain, cellar);
    // A Planet-tier Node inside a City-tier container: the container sits lower, so it is flagged.
    let throne = create_node(&path, "The Throne").unwrap().id;
    world_engine::set_node_labels(&path, throne, &[sanctum]).unwrap();
    contains(&path, cellar, throne);

    let view = tree_view(
        &path,
        Some(top),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    let truth = resolve_tiers(&path, world_engine::EdgeFilter::default()).unwrap();
    for shown in &view.nodes {
        let expected = truth.iter().find(|t| t.node_id == shown.node.id).unwrap();
        assert_eq!(
            shown.tier, expected.tier,
            "{} has the Tier the Tiers resolve to",
            shown.node.title
        );
        assert_eq!(
            shown.inferred, expected.inferred,
            "{} inferred flag",
            shown.node.title
        );
        assert_eq!(
            shown.mismatch, expected.mismatch,
            "{} mismatch flag",
            shown.node.title
        );
    }
    let by_title = |title: &str| view.nodes.iter().find(|n| n.node.title == title).unwrap();
    assert_eq!(
        by_title("Eldermarch")
            .tier
            .as_ref()
            .map(|t| t.name.as_str()),
        Some("Planet")
    );
    assert!(!by_title("Eldermarch").inferred);
    assert_eq!(
        by_title("The Mere").tier.as_ref().map(|t| t.name.as_str()),
        Some("Continent")
    );
    assert!(
        by_title("The Mere").inferred,
        "no tiered Label of its own: one band below its container"
    );
    assert!(
        by_title("The Throne").mismatch,
        "a Planet-tier Node inside a City-tier container is flagged"
    );
    assert!(!by_title("The Cellar Hub").mismatch);
}

#[test]
fn the_cap_pages_through_a_large_tree_and_each_edge_is_returned_once() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let (hub, edges) = bulk::seed(&path, |w| {
        let hub = w.node("The Great Hall");
        let mut edges = Vec::new();
        for i in 0..600 {
            let kid = w.node(&format!("Retainer {i}"));
            edges.push(w.edge(kid, hub, "located in", true));
        }
        (hub, edges)
    });

    let first = tree_view(
        &path,
        Some(hub),
        HopLimit::Hops(1),
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    let second = tree_view(
        &path,
        Some(hub),
        HopLimit::Hops(1),
        NODE_CAP,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();

    assert_eq!(
        (first.total, first.returned, first.truncated, first.offset),
        (601, 500, true, 0)
    );
    assert_eq!(
        (
            second.total,
            second.returned,
            second.truncated,
            second.offset
        ),
        (601, 101, false, 500)
    );
    let seen: BTreeSet<i64> = first
        .nodes
        .iter()
        .chain(second.nodes.iter())
        .map(|n| n.node.id)
        .collect();
    assert_eq!(seen.len(), 601, "every Node once across both pages");
    let hub_page_one = first.nodes.iter().find(|n| n.node.id == hub).unwrap();
    assert_eq!(
        hub_page_one.child_ids.len(),
        600,
        "every containment child of the hub is listed"
    );
    let loaded_children = hub_page_one
        .child_ids
        .iter()
        .filter(|id| first.nodes.iter().any(|n| n.node.id == **id))
        .count();
    assert_eq!(
        hub_page_one.child_ids.len() - loaded_children,
        101,
        "the children not in this response are '+N more'"
    );
    assert_eq!(
        first.edges.len(),
        499,
        "edges with both ends in the first page"
    );
    assert_eq!(
        second.edges.len(),
        101,
        "each crossing edge appears once, in the later page"
    );
    let all_edges: BTreeSet<i64> = first
        .edges
        .iter()
        .chain(second.edges.iter())
        .map(|e| e.id)
        .collect();
    assert_eq!(all_edges, edges.into_iter().collect::<BTreeSet<i64>>());
    assert_eq!(first.unplaced_count, 0);
}

#[test]
fn a_damaged_containment_loop_still_answers_without_looping() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = create_node(&path, "Loop A").unwrap().id;
    let b = create_node(&path, "Loop B").unwrap().id;
    {
        // Refused by the engine, so inserted directly to model a damaged file.
        let conn = Connection::open(&path).unwrap();
        for (source, target) in [(a, b), (b, a)] {
            conn.execute(
                "INSERT INTO edges (source, target, predicate, containment) VALUES (?1, ?2, 'located in', 1)",
                params![source, target],
            )
            .unwrap();
        }
    }

    let focused = tree_view(
        &path,
        Some(a),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(focused.total, 2);
    let forest = tree_view(
        &path,
        None,
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(forest.total, 0, "a loop has no root");
    assert_eq!(forest.unplaced_count, 0);
}

#[test]
fn parent_id_is_the_first_container_even_when_that_container_is_not_in_the_result() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let outside = create_node(&path, "The Outer Court").unwrap().id;
    let focus = create_node(&path, "The Inner Court").unwrap().id;
    let shared = create_node(&path, "The Shared Clerk").unwrap().id;
    contains(&path, outside, shared);
    contains(&path, focus, shared);

    let view = tree_view(
        &path,
        Some(focus),
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();

    let clerk = view.nodes.iter().find(|n| n.node.id == shared).unwrap();
    assert_eq!(
        clerk.parent_id,
        Some(outside),
        "the first container is the parent (ADR 0015), whether or not it is shown"
    );
    assert!(
        !view.nodes.iter().any(|n| n.node.id == outside),
        "the outside container is not shown"
    );
}

#[test]
fn the_unplaced_list_pages_at_the_cap() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    bulk::seed(&path, |w| {
        for i in 0..(NODE_CAP + 100) {
            w.node(&format!("Stray {i}"));
        }
    });

    let first = list_unplaced(&path, 0, world_engine::EdgeFilter::default()).unwrap();
    let second = list_unplaced(&path, NODE_CAP, world_engine::EdgeFilter::default()).unwrap();

    assert_eq!(
        (first.total, first.returned, first.truncated),
        (NODE_CAP + 100, NODE_CAP, true)
    );
    assert_eq!(
        (second.total, second.returned, second.truncated),
        (NODE_CAP + 100, 100, false)
    );
    let view = tree_view(
        &path,
        None,
        HopLimit::All,
        0,
        false,
        world_engine::EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        view.unplaced_count,
        NODE_CAP + 100,
        "the count is not capped"
    );
}
