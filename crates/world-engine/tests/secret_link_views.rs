//! View as and secret links (ADR 0028, ADR 0034, secrets-and-knowers ticket 06): an Audience that knows none of the secrets
//! behind a link sees the link in no query that takes a filter, and a link nobody knows is in no Audience's view at all.
mod support;

use support::links::{cards, listed, secret, Cards};
use world_engine::{
    create_edge, create_node, hidden_in_view, list_labels, list_nodes, list_unplaced,
    neighbourhood_page, resolve_tiers, set_edge_certainty, set_edge_containment,
    set_edge_time_state, set_node_knowers, set_node_labels, tree_view, Certainty, EdgeFilter,
    HopLimit, TimeState,
};

fn as_seen_by(audience: i64) -> EdgeFilter {
    EdgeFilter {
        audience: Some(audience),
        ..EdgeFilter::default()
    }
}

fn edge(w: &Cards, source: i64, target: i64) -> i64 {
    create_edge(&w.path, source, target, "knows", false)
        .unwrap()
        .id
}

fn make_secret(w: &Cards, node: i64, knowers: &[i64]) {
    let labels = list_labels(&w.path).unwrap();
    let label = labels.iter().find(|l| l.name == "Secret").unwrap().id;
    set_node_labels(&w.path, node, &[label]).unwrap();
    set_node_knowers(&w.path, node, knowers).unwrap();
}

fn hidden(w: &Cards, filter: EdgeFilter) -> (Vec<i64>, Vec<i64>) {
    let hidden = hidden_in_view(&w.path, filter).unwrap();
    (hidden.node_ids, hidden.edge_ids)
}

/// The Nodes a neighbourhood reaches, by id, each with its hop count.
fn reached(w: &Cards, focus: i64, filter: EdgeFilter) -> Vec<(i64, u32)> {
    let hood = neighbourhood_page(&w.path, focus, HopLimit::All, 0, filter).unwrap();
    assert_eq!(hood.total, hood.nodes.len());
    let mut found: Vec<(i64, u32)> = hood.nodes.iter().map(|n| (n.node.id, n.hops)).collect();
    found.sort();
    found
}

fn unplaced(w: &Cards, filter: EdgeFilter) -> Vec<i64> {
    let page = list_unplaced(&w.path, 0, filter).unwrap();
    let tree = tree_view(&w.path, None, HopLimit::All, 0, false, filter).unwrap();
    assert_eq!(tree.unplaced_count, page.total);
    page.nodes.iter().map(|n| n.id).collect()
}

/// Whether each query that returns Edges draws this one, by the query's name. The hidden set counts as a query too: it is
/// what the ghosted mode fades and the "N hidden" chip counts.
fn drawn(w: &Cards, link: i64, filter: EdgeFilter) -> Vec<(String, bool)> {
    let mut out = vec![(
        "hidden_in_view".to_string(),
        !hidden(w, filter).1.contains(&link),
    )];
    for node in list_nodes(&w.path).unwrap() {
        let hood = neighbourhood_page(&w.path, node.id, HopLimit::All, 0, filter).unwrap();
        let ends = [w.duke, w.guard];
        if ends.contains(&node.id) {
            out.push((
                format!("neighbourhood of {}", node.title),
                hood.edges.iter().any(|e| e.id == link),
            ));
        } else {
            assert!(
                !hood.edges.iter().any(|e| e.id == link),
                "{} is not linked to it",
                node.title
            );
        }
    }
    out
}

fn assert_drawn(w: &Cards, link: i64, filter: EdgeFilter, expected: bool) {
    for (query, shown) in drawn(w, link, filter) {
        assert_eq!(shown, expected, "{query} under {filter:?}");
    }
}

// ---- hidden and ghosted ------------------------------------------------------------------------

#[test]
fn a_link_nobody_knows_is_in_no_audiences_view_and_in_the_dms() {
    let w = cards();
    let link = w.duke_reports(&[]);
    // Every Node of the World, both ends among them, and an id that is no Node.
    for viewer in [w.silas, w.ysra, w.guard, w.mill, w.duke, 9999] {
        assert_drawn(&w, link, as_seen_by(viewer), false);
    }
    assert_eq!(listed(&w.path, link), Some(vec![]), "its badge");
    assert_drawn(&w, link, EdgeFilter::default(), true);
    assert_eq!(hidden(&w, EdgeFilter::default()), (vec![], vec![]));
}

#[test]
fn a_past_or_rumored_link_stays_secret_whatever_the_filters_show() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    set_edge_time_state(&w.path, link, TimeState::Past).unwrap();
    set_edge_certainty(&w.path, link, Certainty::Rumor).unwrap();
    let all = |audience| EdgeFilter {
        include_past: true,
        include_rumors: true,
        ..as_seen_by(audience)
    };
    assert_drawn(&w, link, all(w.ysra), false);
    assert_drawn(&w, link, all(w.silas), true);
}

#[test]
fn a_public_node_that_only_the_link_reaches_is_hidden_with_it() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    let trade = edge(&w, w.duke, w.mill);

    // The rule of ADR 0028: a public Node that has Edges is shown only through one the Audience knows.
    assert_eq!(hidden(&w, as_seen_by(w.ysra)), (vec![w.guard], vec![link]));
    assert_eq!(
        unplaced(&w, as_seen_by(w.ysra)),
        [w.silas, w.ysra, w.mill, w.duke]
    );
    assert_eq!(
        reached(&w, w.duke, as_seen_by(w.ysra)),
        [(w.mill, 1), (w.duke, 0)]
    );

    assert_eq!(hidden(&w, as_seen_by(w.silas)), (vec![], vec![]));
    assert_eq!(unplaced(&w, as_seen_by(w.silas)).len(), 5);
    assert!(!hidden(&w, as_seen_by(w.ysra)).1.contains(&trade));
}

#[test]
fn hop_counts_go_the_long_way_round_a_link_the_audience_does_not_know() {
    let w = cards();
    w.duke_reports(&[w.silas]);
    let gate = create_node(&w.path, "The Gate").unwrap().id;
    for (from, to) in [(w.duke, w.mill), (w.mill, gate), (gate, w.guard)] {
        edge(&w, from, to);
    }
    let hops = |viewer| {
        let found = reached(&w, w.duke, as_seen_by(viewer));
        found.iter().find(|n| n.0 == w.guard).unwrap().1
    };
    assert_eq!(hops(w.silas), 1);
    assert_eq!(hops(w.ysra), 3);
    let near =
        neighbourhood_page(&w.path, w.duke, HopLimit::Hops(1), 0, as_seen_by(w.ysra)).unwrap();
    assert_eq!(near.total, 2, "the total does not count what is hidden");
}

#[test]
fn what_is_hidden_is_exactly_what_the_filtered_query_leaves_out() {
    // Ghosted mode asks for everything and fades the hidden set, so the two must agree.
    let w = cards();
    let (guard, mill) = (w.at(w.guard), w.at(w.mill));
    w.write(
        w.duke,
        "",
        vec![
            secret(format!("He reports to {guard}."), &[w.silas]),
            secret(format!("He burned {mill}."), &[]),
        ],
    );
    edge(&w, w.duke, w.silas);
    edge(&w, w.duke, w.ysra);
    let drawn = |filter| {
        let hood = neighbourhood_page(&w.path, w.duke, HopLimit::All, 0, filter).unwrap();
        let mut nodes: Vec<i64> = hood.nodes.iter().map(|n| n.node.id).collect();
        nodes.sort();
        let edges: Vec<i64> = hood.edges.iter().map(|e| e.id).collect();
        (nodes, edges)
    };
    let (all_nodes, all_edges) = drawn(EdgeFilter::default());
    assert_eq!((all_nodes.len(), all_edges.len()), (5, 4));
    for (viewer, gone) in [(w.silas, vec![w.mill]), (w.duke, vec![w.guard, w.mill])] {
        let (nodes, edges) = hidden(&w, as_seen_by(viewer));
        assert_eq!(nodes, gone, "as {viewer} sees it");
        assert_eq!(edges.len(), gone.len());
        let mut left = (all_nodes.clone(), all_edges.clone());
        left.0.retain(|id| !nodes.contains(id));
        left.1.retain(|id| !edges.contains(id));
        assert_eq!(drawn(as_seen_by(viewer)), left);
    }
}

// ---- Tree and Tiers ----------------------------------------------------------------------------

#[test]
fn a_link_made_containment_places_its_node_only_for_those_who_know_it() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    set_edge_containment(&w.path, link, true).unwrap();
    edge(&w, w.duke, w.mill);
    let tree = |viewer, focus| {
        tree_view(&w.path, focus, HopLimit::All, 0, true, as_seen_by(viewer)).unwrap()
    };
    let container = |viewer| {
        let tiers = resolve_tiers(&w.path, as_seen_by(viewer)).unwrap();
        tiers
            .iter()
            .find(|t| t.node_id == w.duke)
            .unwrap()
            .container_id
    };

    let known = tree(w.silas, None);
    assert_eq!(known.total, 2, "the Duke in the Boar Guard");
    assert_eq!(known.nodes[0].child_ids, [w.duke]);
    assert_eq!(known.nodes[1].parent_id, Some(w.guard));
    assert!(known.edges.iter().any(|e| e.id == link));
    assert_eq!(container(w.silas), Some(w.guard));
    assert!(!unplaced(&w, as_seen_by(w.silas)).contains(&w.duke));

    let other = tree(w.ysra, None);
    assert_eq!((other.total, other.edges.len()), (0, 0));
    let focused = tree(w.ysra, Some(w.guard));
    assert_eq!(focused.total, 1, "the focus alone");
    assert!(focused.nodes[0].child_ids.is_empty());
    assert!(focused.edges.is_empty());
    assert_eq!(container(w.ysra), None);
    // The Duke has another Edge she knows, so he is unplaced for her. The Boar Guard is not even that.
    assert_eq!(
        unplaced(&w, as_seen_by(w.ysra)),
        [w.silas, w.ysra, w.mill, w.duke]
    );
}

#[test]
fn the_tree_draws_a_link_among_the_other_links_only_for_those_who_know_it() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    for child in [w.duke, w.guard] {
        create_edge(&w.path, child, w.mill, "within", true).unwrap();
    }
    for (viewer, expected) in [(w.silas, true), (w.ysra, false)] {
        let tree = tree_view(&w.path, None, HopLimit::All, 0, true, as_seen_by(viewer)).unwrap();
        assert_eq!(tree.total, 3);
        assert_eq!(tree.edges.iter().any(|e| e.id == link), expected);
    }
}

// ---- a link to or from a secret Node -----------------------------------------------------------

#[test]
fn a_link_that_touches_a_secret_node_is_seen_only_by_who_knows_both() {
    for secret_end in [true, false] {
        let w = cards();
        let link = w.duke_reports(&[w.silas, w.mill]);
        let node = if secret_end { w.guard } else { w.duke };
        make_secret(&w, node, &[w.silas, w.ysra]);

        assert_drawn(&w, link, as_seen_by(w.silas), true);
        // Lady Ysra knows the Node and not the link, so the Node stays without it.
        assert_drawn(&w, link, as_seen_by(w.ysra), false);
        assert!(!hidden(&w, as_seen_by(w.ysra)).0.contains(&node));
        // The Mill knows the link and not the Node, so both go.
        assert_drawn(&w, link, as_seen_by(w.mill), false);
        assert!(hidden(&w, as_seen_by(w.mill)).0.contains(&node));
        assert_drawn(&w, link, EdgeFilter::default(), true);
    }
}
