//! The past and rumor filter applies to every query: neighbourhood, tree, Tiers and unplaced. Only
//! current, canon containment Edges are structural, so the filter never changes the hierarchy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    assign_label_to_tier, create_edge, create_label, create_node, create_world, edges_of_node,
    get_edge, graph_cache_loads, list_labels, list_tiers, list_unplaced, neighbourhood_page,
    resolve_tiers, set_edge_certainty, set_edge_time_state, set_node_labels, tree_view,
    world_revision, Certainty, EdgeFilter, HopLimit, TimeState,
};

const ALL_FOUR: [EdgeFilter; 4] = [
    EdgeFilter {
        include_past: false,
        include_rumors: false,
        as_of: None,
        audience: None,
    },
    EdgeFilter {
        include_past: false,
        include_rumors: true,
        as_of: None,
        audience: None,
    },
    EdgeFilter {
        include_past: true,
        include_rumors: false,
        as_of: None,
        audience: None,
    },
    EdgeFilter {
        include_past: true,
        include_rumors: true,
        as_of: None,
        audience: None,
    },
];

fn filter(include_past: bool, include_rumors: bool) -> EdgeFilter {
    EdgeFilter {
        include_past,
        include_rumors,
        as_of: None,
        audience: None,
    }
}

/// Node titles with their hop counts, for one neighbourhood batch.
fn hood(path: &Path, focus: i64, hops: u32, f: EdgeFilter) -> BTreeMap<String, u32> {
    neighbourhood_page(path, focus, HopLimit::Hops(hops), 0, f)
        .unwrap()
        .nodes
        .into_iter()
        .map(|n| (n.node.title, n.hops))
        .collect()
}

/// Node titles with their depths, for a tree view under a focus.
fn tree(path: &Path, focus: i64, f: EdgeFilter) -> BTreeMap<String, u32> {
    tree_view(path, Some(focus), HopLimit::All, 0, false, f)
        .unwrap()
        .nodes
        .into_iter()
        .map(|n| (n.node.title, n.depth))
        .collect()
}

fn names(map: &BTreeMap<String, u32>) -> Vec<&str> {
    map.keys().map(String::as_str).collect()
}

struct Court {
    _dir: TempDir,
    path: PathBuf,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
    e: i64,
    married: i64,
}

/// Harasia (A) is ruled by The Old Crown (B), was married to Queen Ysolde (C, past), has a rumored
/// heir (D, rumor), and Queen Ysolde lives in Exile Camp (E, current). E is reachable only via C.
fn court() -> Court {
    let dir = tempdir().unwrap();
    let path = dir.path().join("court.world");
    create_world(&path, "Court").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Old Crown").unwrap().id;
    let c = create_node(&path, "Queen Ysolde").unwrap().id;
    let d = create_node(&path, "Rumored Heir").unwrap().id;
    let e = create_node(&path, "Exile Camp").unwrap().id;
    create_edge(&path, a, b, "ruled by", false).unwrap();
    let married = create_edge(&path, a, c, "was married to", false)
        .unwrap()
        .id;
    set_edge_time_state(&path, married, TimeState::Past).unwrap();
    let heir = create_edge(&path, d, a, "heir of", false).unwrap().id;
    set_edge_certainty(&path, heir, Certainty::Rumor).unwrap();
    create_edge(&path, c, e, "lives in", false).unwrap();
    Court {
        _dir: dir,
        path,
        a,
        b,
        c,
        d,
        e,
        married,
    }
}

#[test]
fn the_default_filter_is_current_only_with_rumors_shown() {
    assert_eq!(EdgeFilter::default(), filter(false, true));
}

#[test]
fn neighbourhood_membership_follows_each_filter_combination() {
    let k = court();
    assert_eq!(
        names(&hood(&k.path, k.a, 1, filter(false, true))),
        ["Harasia", "Rumored Heir", "The Old Crown"]
    );
    assert_eq!(
        names(&hood(&k.path, k.a, 1, filter(true, false))),
        ["Harasia", "Queen Ysolde", "The Old Crown"]
    );
    assert_eq!(
        names(&hood(&k.path, k.a, 1, filter(false, false))),
        ["Harasia", "The Old Crown"]
    );
    assert_eq!(
        names(&hood(&k.path, k.a, 1, filter(true, true))),
        ["Harasia", "Queen Ysolde", "Rumored Heir", "The Old Crown"]
    );
}

#[test]
fn a_node_reached_only_through_a_hidden_edge_is_not_returned() {
    let k = court();
    // E is two hops away, through C, which is only reachable through a past Edge.
    assert!(!hood(&k.path, k.a, 2, EdgeFilter::default()).contains_key("Exile Camp"));
    assert!(!hood(&k.path, k.a, 2, filter(false, false)).contains_key("Exile Camp"));
    assert_eq!(hood(&k.path, k.a, 2, filter(true, true))["Exile Camp"], 2);
    assert_eq!(hood(&k.path, k.a, 2, filter(true, false))["Exile Camp"], 2);
}

#[test]
fn hop_counts_follow_the_filter() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("hops.world");
    create_world(&path, "Hops").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let c = create_node(&path, "Queen Ysolde").unwrap().id;
    let e = create_node(&path, "Exile Camp").unwrap().id;
    let married = create_edge(&path, a, c, "was married to", false)
        .unwrap()
        .id;
    set_edge_time_state(&path, married, TimeState::Past).unwrap();
    create_edge(&path, c, e, "lives in", false).unwrap();
    // A rumored direct link: E is one hop away when rumors are shown, two through C when not.
    let whisper = create_edge(&path, a, e, "whispered to be near", false)
        .unwrap()
        .id;
    set_edge_certainty(&path, whisper, Certainty::Rumor).unwrap();

    assert_eq!(hood(&path, a, 2, filter(true, true))["Exile Camp"], 1);
    assert_eq!(hood(&path, a, 2, filter(true, false))["Exile Camp"], 2);
    assert_eq!(hood(&path, a, 2, EdgeFilter::default())["Exile Camp"], 1);
    assert!(!hood(&path, a, 2, filter(false, false)).contains_key("Exile Camp"));
}

#[test]
fn tree_membership_and_depths_use_only_current_canon_containment_under_every_filter() {
    // Vael has Brindle (current, canon). Old Shrine is in Brindle through a past Edge and Hamlet
    // through a rumored one: neither places a Node, so no filter brings them into the tree.
    let k = kingdom();
    let expected = BTreeMap::from([("Brindle".to_string(), 1), ("Vael".to_string(), 0)]);
    for f in ALL_FOUR {
        assert_eq!(tree(&k.path, k.realm, f), expected, "{f:?}");
    }
}

#[test]
fn tree_child_ids_use_only_current_canon_containment_under_every_filter() {
    let k = kingdom();
    for f in ALL_FOUR {
        let view = tree_view(&k.path, Some(k.realm), HopLimit::All, 0, false, f).unwrap();
        let city = view
            .nodes
            .into_iter()
            .find(|n| n.node.id == k.city)
            .unwrap();
        assert_eq!(city.child_ids, Vec::<i64>::new(), "{f:?}");
    }
}

#[test]
fn tier_mismatch_and_container_follow_the_filter() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("tiers.world");
    create_world(&path, "Tiers").unwrap();
    let realm = create_node(&path, "Vael").unwrap().id;
    let town = create_node(&path, "Hamlet Gate").unwrap().id;
    set_node_labels(&path, realm, &[label_named(&path, "World", "World")]).unwrap();
    set_node_labels(
        &path,
        town,
        &[label_named(&path, "Town/Village", "Town/Village")],
    )
    .unwrap();
    // The World-tier Node is recorded as located in a town, but only through a past Edge, which
    // places nothing under any filter.
    let located = create_edge(&path, realm, town, "located in", true)
        .unwrap()
        .id;
    set_edge_time_state(&path, located, TimeState::Past).unwrap();

    let node = |f: EdgeFilter| {
        resolve_tiers(&path, f)
            .unwrap()
            .into_iter()
            .find(|t| t.node_id == realm)
            .unwrap()
    };
    for f in ALL_FOUR {
        let past = node(f);
        assert_eq!(past.container_id, None, "{f:?}");
        assert!(!past.mismatch, "{f:?}");
    }
    set_edge_time_state(&path, located, TimeState::Current).unwrap();
    let shown = node(filter(true, true));
    assert_eq!(shown.container_id, Some(town));
    assert!(
        shown.mismatch,
        "the World-tier Node sits in a lower Tier's container, which is flagged"
    );

    let view = tree_view(&path, None, HopLimit::All, 0, false, filter(true, true)).unwrap();
    let vael = view.nodes.iter().find(|n| n.node.id == realm).unwrap();
    assert!(vael.mismatch);
}

#[test]
fn unplaced_nodes_ignore_past_containment_under_every_filter() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("unplaced.world");
    create_world(&path, "Unplaced").unwrap();
    let realm = create_node(&path, "Vael").unwrap().id;
    let shrine = create_node(&path, "Old Shrine").unwrap().id;
    let located = create_edge(&path, shrine, realm, "located in", true)
        .unwrap()
        .id;
    set_edge_time_state(&path, located, TimeState::Past).unwrap();

    let unplaced = |f: EdgeFilter| {
        let page = list_unplaced(&path, 0, f).unwrap();
        let count = tree_view(&path, None, HopLimit::All, 0, false, f)
            .unwrap()
            .unplaced_count;
        assert_eq!(page.total, count, "the list and the count agree");
        page.nodes.into_iter().map(|n| n.title).collect::<Vec<_>>()
    };
    // A past containment Edge places neither end, whatever the filter shows.
    for f in ALL_FOUR {
        assert_eq!(
            unplaced(f),
            ["Vael", "Old Shrine"],
            "unplaced Nodes come back in id order ({f:?})"
        );
    }
}

#[test]
fn the_containment_loop_check_ignores_the_filter_and_past_edges() {
    let k = kingdom();
    // Shrine was located in Brindle (past). Brindle may now be located in its shrine...
    create_edge(&k.path, k.city, k.shrine, "located in", true)
        .expect("a past Edge does not forbid the reverse");
    // ...and the past Edge cannot come back to current, which would close the loop.
    let past = edges_of_node(&k.path, k.shrine)
        .unwrap()
        .into_iter()
        .find(|e| e.edge.source == k.shrine)
        .unwrap()
        .edge
        .id;
    assert!(set_edge_time_state(&k.path, past, TimeState::Current).is_err());
}

#[test]
fn the_cache_serves_every_filter_combination_from_one_load_and_a_flip_invalidates_it() {
    let k = court();
    assert_eq!(graph_cache_loads(&k.path), 0);
    for f in ALL_FOUR {
        hood(&k.path, k.a, 2, f);
        tree(&k.path, k.a, f);
        list_unplaced(&k.path, 0, f).unwrap();
        resolve_tiers(&k.path, f).unwrap();
    }
    assert_eq!(
        graph_cache_loads(&k.path),
        1,
        "one cached graph serves all four combinations"
    );

    assert!(!hood(&k.path, k.a, 1, EdgeFilter::default()).contains_key("Queen Ysolde"));
    let flipped_at = world_revision(&k.path).unwrap();
    set_edge_time_state(&k.path, k.married, TimeState::Current).unwrap();
    assert_eq!(world_revision(&k.path).unwrap(), flipped_at + 1);
    assert_eq!(
        get_edge(&k.path, k.married).unwrap().time_state,
        TimeState::Current
    );
    assert!(
        hood(&k.path, k.a, 1, EdgeFilter::default()).contains_key("Queen Ysolde"),
        "the flip is visible at once"
    );
    assert_eq!(graph_cache_loads(&k.path), 2, "one rebuild after the flip");
    assert_eq!(
        hood(&k.path, k.a, 1, filter(false, false))["The Old Crown"],
        1
    );
    assert_eq!(
        graph_cache_loads(&k.path),
        2,
        "the other combinations reuse the rebuilt graph"
    );
    let _ = (k.b, k.c, k.d, k.e);
}

// ---- fixtures -------------------------------------------------------------

struct Kingdom {
    _dir: TempDir,
    path: PathBuf,
    realm: i64,
    city: i64,
    shrine: i64,
}

/// Vael (realm) contains Brindle (city). Brindle contains Old Shrine through a past Edge and Hamlet
/// through a rumored one. Stray has no containment at all.
fn kingdom() -> Kingdom {
    let dir = tempdir().unwrap();
    let path = dir.path().join("kingdom.world");
    create_world(&path, "Kingdom").unwrap();
    let realm = create_node(&path, "Vael").unwrap().id;
    let city = create_node(&path, "Brindle").unwrap().id;
    let shrine = create_node(&path, "Old Shrine").unwrap().id;
    let hamlet = create_node(&path, "Hamlet").unwrap().id;
    create_node(&path, "Stray").unwrap();
    create_edge(&path, city, realm, "located in", true).unwrap();
    let past = create_edge(&path, shrine, city, "located in", true)
        .unwrap()
        .id;
    set_edge_time_state(&path, past, TimeState::Past).unwrap();
    let rumor = create_edge(&path, hamlet, city, "located in", true)
        .unwrap()
        .id;
    set_edge_certainty(&path, rumor, Certainty::Rumor).unwrap();
    Kingdom {
        _dir: dir,
        path,
        realm,
        city,
        shrine,
    }
}

/// The Label with this name, created if the World does not have it yet, placed in the Tier of the
/// same name.
fn label_named(path: &Path, name: &str, tier: &str) -> i64 {
    let label = match list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
    {
        Some(label) => label.id,
        None => create_label(path, name).unwrap().id,
    };
    let tier_id = list_tiers(path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == tier)
        .unwrap()
        .id;
    assign_label_to_tier(path, label, tier_id).unwrap();
    label
}

#[test]
fn with_no_flags_the_filter_hides_past_edges_and_shows_rumors() {
    let f = EdgeFilter::from_flags(None, None);
    assert!(!f.include_past, "past Edges are hidden by default");
    assert!(f.include_rumors, "rumored Edges are shown by default");
    assert_eq!(f, EdgeFilter::default());
}

#[test]
fn each_present_flag_is_taken_as_given_independently_of_the_other() {
    assert_eq!(EdgeFilter::from_flags(Some(true), None), filter(true, true));
    assert_eq!(
        EdgeFilter::from_flags(None, Some(false)),
        filter(false, false)
    );
    assert_eq!(
        EdgeFilter::from_flags(Some(true), Some(false)),
        filter(true, false)
    );
    assert_eq!(
        EdgeFilter::from_flags(Some(false), Some(true)),
        filter(false, true)
    );
}
