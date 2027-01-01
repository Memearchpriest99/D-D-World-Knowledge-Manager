//! View as and Nodes that not everyone knows (ADR 0028, ADR 0034, secrets-and-knowers ticket 04, known-by ticket 06). An
//! Audience that does not know such a Node (a secret Node here) sees neither the Node nor any Edge that touches it, in
//! every query that takes a filter. Each test is named after the rule it guards: when that rule alone breaks, that test
//! fails.
mod support;

use std::path::PathBuf;

use support::links::{everyone, hidden_by, new_entry, nobody, only, secret_to};
use support::{add_secret, bulk};
use tempfile::{tempdir, TempDir};
use world_engine::{
    calendar_preset, create_edge, create_node, create_world, delete_node, get_node, hidden_in_view,
    list_labels, list_nodes, list_unplaced, neighbourhood_page, neighbourhood_uncapped,
    resolve_tiers, save_calendar, save_card, set_edge_audiences, set_edge_certainty,
    set_edge_known_by, set_edge_time_state, set_node_dates, set_node_known_by, set_node_labels,
    tree_view, undo, CalendarDate, CalendarPreset, CardContent, Certainty, DateEntry,
    DatePrecision, EdgeFilter, EngineError, HopLimit, KnownByLevel, Neighbourhood, Node, TimeState,
    TreeNode, NODE_CAP,
};

struct World {
    _dir: TempDir,
    path: PathBuf,
}

fn empty_world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    World { _dir: dir, path }
}

/// What an Audience sees, with the other filters at their defaults.
fn as_seen_by(audience: i64) -> EdgeFilter {
    EdgeFilter {
        audience: Some(audience),
        ..EdgeFilter::default()
    }
}

impl World {
    fn node(&self, title: &str) -> i64 {
        create_node(&self.path, title).unwrap().id
    }

    fn set_labels(&self, node: i64, names: &[&str]) {
        let labels = list_labels(&self.path).unwrap();
        let ids: Vec<i64> = names
            .iter()
            .map(|name| labels.iter().find(|l| l.name == *name).unwrap().id)
            .collect();
        set_node_labels(&self.path, node, &ids).unwrap();
    }

    /// A Node with these Labels that exactly these Nodes know and hide. With none it is known to nobody.
    fn secret_node(&self, title: &str, labels: &[&str], knowers: &[i64]) -> i64 {
        let id = self.node(title);
        if !labels.is_empty() {
            self.set_labels(id, labels);
        }
        set_node_known_by(&self.path, id, secret_to(knowers)).unwrap();
        id
    }

    fn edge(&self, source: i64, target: i64, predicate: &str) -> i64 {
        create_edge(&self.path, source, target, predicate, false)
            .unwrap()
            .id
    }

    /// Puts `child` in `container`.
    fn within(&self, child: i64, container: i64) -> i64 {
        create_edge(&self.path, child, container, "within", true)
            .unwrap()
            .id
    }

    fn hidden(&self, filter: EdgeFilter) -> (Vec<i64>, Vec<i64>) {
        let hidden = hidden_in_view(&self.path, filter).unwrap();
        (hidden.node_ids, hidden.edge_ids)
    }

    fn hood(&self, focus: i64, filter: EdgeFilter) -> Neighbourhood {
        neighbourhood_page(&self.path, focus, HopLimit::All, 0, filter).unwrap()
    }

    /// The Nodes a neighbourhood reaches, by id, each with its hop count.
    fn reached(&self, focus: i64, filter: EdgeFilter) -> Vec<(i64, u32)> {
        let mut found: Vec<(i64, u32)> = self
            .hood(focus, filter)
            .nodes
            .iter()
            .map(|n| (n.node.id, n.hops))
            .collect();
        found.sort();
        found
    }

    /// The whole forest, other links included.
    fn tree(&self, filter: EdgeFilter) -> Vec<TreeNode> {
        tree_view(&self.path, None, HopLimit::All, 0, true, filter)
            .unwrap()
            .nodes
    }

    fn unplaced(&self, filter: EdgeFilter) -> Vec<i64> {
        let page = list_unplaced(&self.path, 0, filter).unwrap();
        let ids: Vec<i64> = page.nodes.iter().map(|n| n.id).collect();
        assert_eq!(page.total, ids.len());
        ids
    }

    /// Every query that takes a filter, by name, with every Node and Edge id its answer names.
    fn answers(&self, filter: EdgeFilter) -> Vec<(String, Vec<i64>, Vec<i64>)> {
        let all: Vec<i64> = list_nodes(&self.path)
            .unwrap()
            .iter()
            .map(|n| n.id)
            .collect();
        let mut out = Vec::new();
        for &focus in &all {
            for (name, hood) in [
                ("neighbourhood_page", self.hood(focus, filter)),
                (
                    "neighbourhood_uncapped",
                    neighbourhood_uncapped(&self.path, focus, HopLimit::All, filter).unwrap(),
                ),
            ] {
                out.push((
                    format!("{name} from {focus}"),
                    hood.nodes.iter().map(|n| n.node.id).collect(),
                    hood.edges.iter().map(|e| e.id).collect(),
                ));
            }
        }
        for focus in std::iter::once(None).chain(all.iter().map(|&id| Some(id))) {
            let tree = tree_view(&self.path, focus, HopLimit::All, 0, true, filter).unwrap();
            out.push((
                format!("tree_view from {focus:?}"),
                tree.nodes
                    .iter()
                    .flat_map(|n| {
                        [n.node.id]
                            .into_iter()
                            .chain(n.parent_id)
                            .chain(n.child_ids.clone())
                    })
                    .collect(),
                tree.edges.iter().map(|e| e.id).collect(),
            ));
        }
        out.push(("list_unplaced".into(), self.unplaced(filter), Vec::new()));
        out.push((
            "resolve_tiers".into(),
            resolve_tiers(&self.path, filter)
                .unwrap()
                .iter()
                .flat_map(|t| [t.node_id].into_iter().chain(t.container_id))
                .collect(),
            Vec::new(),
        ));
        out
    }

    /// No query under this filter names the Node or the Edges, and the hidden set has all of them.
    fn assert_gone(&self, node: i64, edges: &[i64], filter: EdgeFilter) {
        for (query, nodes, shown_edges) in self.answers(filter) {
            assert!(!nodes.contains(&node), "{query} names the secret Node");
            for edge in edges {
                assert!(!shown_edges.contains(edge), "{query} names Edge {edge}");
            }
        }
        let (hidden_nodes, hidden_edges) = self.hidden(filter);
        assert!(
            hidden_nodes.contains(&node),
            "the hidden count has the Node"
        );
        for edge in edges {
            assert!(hidden_edges.contains(edge), "and Edge {edge}");
        }
    }
}

/// Aldric and the Market are public. The Cult is secret and known by Silas alone. Every Edge is public except `leads`,
/// whose Audience is Aldric. The Harbour hangs on the Cult alone.
struct Scene {
    w: World,
    aldric: i64,
    market: i64,
    harbour: i64,
    silas: i64,
    cult: i64,
    trades: i64,
    serves: i64,
    leads: i64,
    rules: i64,
}

fn scene() -> Scene {
    let w = empty_world();
    let aldric = w.node("Aldric");
    let market = w.node("Market");
    let harbour = w.node("Harbour");
    let silas = w.node("Silas Quint");
    let cult = w.secret_node("Cult of the Seven", &["Faction"], &[silas]);
    let trades = w.edge(aldric, market, "trades at");
    let serves = w.edge(cult, market, "meets at");
    let leads = w.edge(aldric, cult, "leads");
    set_edge_audiences(&w.path, leads, &[aldric]).unwrap();
    let rules = w.edge(cult, harbour, "rules");
    Scene {
        w,
        aldric,
        market,
        harbour,
        silas,
        cult,
        trades,
        serves,
        leads,
        rules,
    }
}

// ---- who is hidden -----------------------------------------------------------------------------

#[test]
fn view_as_hides_a_secret_node_whose_edges_are_public() {
    let s = scene();
    s.w.assert_gone(s.cult, &[s.serves, s.rules], as_seen_by(s.market));
}

#[test]
fn view_as_hides_an_edge_the_audience_knows_when_it_touches_a_secret_node_the_audience_does_not_know(
) {
    let s = scene();
    // `leads` names Aldric as its Audience, and still goes.
    s.w.assert_gone(s.cult, &[s.leads], as_seen_by(s.aldric));
    assert_eq!(
        s.w.hidden(as_seen_by(s.aldric)),
        (vec![s.harbour, s.cult], vec![s.serves, s.leads, s.rules]),
        "the hidden count: the Cult, the Harbour only it reaches, and the Cult's three Edges"
    );
    assert_eq!(
        s.w.reached(s.aldric, as_seen_by(s.aldric)),
        [(s.aldric, 0), (s.market, 1)]
    );
}

#[test]
fn a_knower_sees_the_secret_node_and_the_edges_it_knows() {
    let s = scene();
    assert_eq!(
        s.w.hidden(as_seen_by(s.silas)),
        (vec![], vec![s.leads]),
        "knowing the Node does not open an Edge whose Audience is someone else"
    );
    assert_eq!(
        s.w.reached(s.cult, as_seen_by(s.silas)),
        [(s.aldric, 2), (s.market, 1), (s.harbour, 1), (s.cult, 0)]
    );
}

#[test]
fn an_empty_known_by_list_means_nobody_in_every_filter() {
    let s = scene();
    s.w.within(s.cult, s.harbour);
    set_node_known_by(&s.w.path, s.cult, secret_to(&[])).unwrap();
    let edges = [s.serves, s.leads, s.rules];

    // Every Node of the World, the Cult itself, and an id that is no Node.
    for viewer in [s.aldric, s.market, s.harbour, s.silas, s.cult, 9999] {
        s.w.assert_gone(s.cult, &edges, as_seen_by(viewer));
    }
}

#[test]
fn viewing_as_the_secret_node_itself_follows_its_own_list() {
    let s = scene();
    s.w.assert_gone(s.cult, &[s.serves, s.leads, s.rules], as_seen_by(s.cult));
    // The rest of the World is still shown.
    assert!(!s.w.hidden(as_seen_by(s.cult)).0.contains(&s.market));

    set_node_known_by(&s.w.path, s.cult, secret_to(&[s.cult])).unwrap();

    assert_eq!(s.w.hidden(as_seen_by(s.cult)), (vec![], vec![s.leads]));
}

#[test]
fn knowing_a_secret_node_is_not_inherited_through_containment_or_membership() {
    let w = empty_world();
    let watch = w.node("The Watch");
    let guard = w.node("Boar Guard");
    let keep = w.node("The Keep");
    let cult = w.secret_node("The Cult", &[], &[watch, keep]);
    w.edge(guard, watch, "member of");
    w.within(guard, keep);
    let meets = w.edge(cult, keep, "meets in");
    w.assert_gone(cult, &[meets], as_seen_by(guard));

    // Nor the other way: what a member knows, its Faction and its place do not.
    set_node_known_by(&w.path, cult, secret_to(&[guard])).unwrap();
    w.assert_gone(cult, &[meets], as_seen_by(watch));
    w.assert_gone(cult, &[meets], as_seen_by(keep));
}

#[test]
fn knowing_a_secret_node_does_not_open_the_secret_nodes_inside_it() {
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let lair = w.secret_node("The Lair", &[], &[silas]);
    let vault = w.secret_node("The Vault", &[], &[]);
    let inside = w.within(vault, lair);
    let door = w.edge(silas, lair, "guards");
    w.assert_gone(vault, &[inside], as_seen_by(silas));
    assert_eq!(w.hidden(as_seen_by(silas)), (vec![vault], vec![inside]));
    assert!(!w.hidden(as_seen_by(silas)).1.contains(&door));
}

#[test]
fn knowing_a_secret_of_a_secret_node_does_not_show_the_node() {
    let s = scene();
    add_secret(&s.w.path, s.cult, 0, "They serve the Duke.", &[s.aldric]);
    s.w.assert_gone(s.cult, &[s.serves], as_seen_by(s.aldric));
}

#[test]
fn a_secret_node_with_no_edges_is_hidden_although_a_public_one_is_shown() {
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let hermit = w.node("A Hermit");
    let relic = w.secret_node("The Relic", &[], &[silas]);

    w.assert_gone(relic, &[], as_seen_by(hermit));
    assert_eq!(w.hidden(as_seen_by(hermit)).0, [relic]);
    assert_eq!(w.unplaced(as_seen_by(hermit)), [silas, hermit]);
    assert_eq!(w.unplaced(as_seen_by(silas)), [silas, hermit, relic]);
}

#[test]
fn the_dms_view_shows_every_secret_node_and_edge() {
    let s = scene();
    let dm = EdgeFilter::default();
    assert_eq!(s.w.hidden(dm), (vec![], vec![]));
    assert_eq!(s.w.reached(s.aldric, dm).len(), 4);
    assert_eq!(s.w.hood(s.aldric, dm).edges.len(), 4);
    assert_eq!(s.w.hood(s.cult, dm).total, 4);
    assert_eq!(resolve_tiers(&s.w.path, dm).unwrap().len(), 5);
}

// ---- the graph without the Node ----------------------------------------------------------------

#[test]
fn a_hidden_secret_node_does_not_hold_the_graph_together() {
    let s = scene();
    let pier = s.w.node("Pier");
    let berths = s.w.edge(pier, s.harbour, "berths at");
    let view = as_seen_by(s.aldric);

    // The Harbour has another Edge now, so it is not hidden, but no path from Aldric reaches it any more.
    assert_eq!(s.w.hidden(view).0, [s.cult]);
    assert_eq!(s.w.reached(s.aldric, view), [(s.aldric, 0), (s.market, 1)]);
    assert_eq!(s.w.reached(s.harbour, view), [(s.harbour, 0), (pier, 1)]);
    assert!(!s.w.hidden(view).1.contains(&berths));
}

#[test]
fn hop_counts_go_the_long_way_round_a_hidden_secret_node() {
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let (a, b, c, d) = (w.node("A"), w.node("B"), w.node("C"), w.node("D"));
    let cult = w.secret_node("The Cult", &[], &[silas]);
    for (from, to) in [(a, cult), (cult, d), (a, b), (b, c), (c, d)] {
        w.edge(from, to, "knows");
    }

    let known = w.reached(a, as_seen_by(silas));
    assert!(known.contains(&(d, 2)), "through the Cult: {known:?}");
    assert_eq!(
        w.reached(a, as_seen_by(b)),
        [(a, 0), (b, 1), (c, 2), (d, 3)]
    );
    let near = neighbourhood_page(&w.path, a, HopLimit::Hops(2), 0, as_seen_by(b)).unwrap();
    assert_eq!(near.total, 3, "the total does not count what is hidden");
}

#[test]
fn a_node_reached_only_by_the_hidden_edges_of_a_secret_node_is_not_unplaced_either() {
    let s = scene();
    // The Harbour's one Edge is past, which the plain filter also hides; it must not turn up as a Node with no Edges.
    set_edge_time_state(&s.w.path, s.rules, TimeState::Past).unwrap();
    let unplaced = s.w.unplaced(as_seen_by(s.aldric));
    assert_eq!(unplaced, [s.aldric, s.market, s.silas]);
    assert_eq!(
        s.w.unplaced(as_seen_by(s.silas)),
        [s.aldric, s.market, s.harbour, s.silas, s.cult]
    );
}

#[test]
fn focusing_on_a_hidden_secret_node_shows_nothing_and_is_not_an_error() {
    let s = scene();
    let view = as_seen_by(s.aldric);
    for hops in [HopLimit::Hops(1), HopLimit::All] {
        for offset in [0, 1] {
            let hood = neighbourhood_page(&s.w.path, s.cult, hops, offset, view).unwrap();
            assert_eq!(hood.focus_id, s.cult);
            assert_eq!((hood.total, hood.returned), (0, 0));
            assert!(!hood.truncated);
            assert!(hood.nodes.is_empty() && hood.edges.is_empty());
        }
        for others in [false, true] {
            let tree = tree_view(&s.w.path, Some(s.cult), hops, 0, others, view).unwrap();
            assert_eq!((tree.total, tree.returned), (0, 0));
            assert!(!tree.truncated);
            assert!(tree.nodes.is_empty() && tree.edges.is_empty());
        }
    }
    assert!(matches!(
        neighbourhood_page(&s.w.path, 9999, HopLimit::All, 0, view),
        Err(EngineError::NodeNotFound(9999))
    ));

    // A public Node whose every Edge is hidden is still shown as the focus, as before.
    assert_eq!(s.w.reached(s.harbour, view), [(s.harbour, 0)]);
}

// ---- Tree and Tiers ----------------------------------------------------------------------------

/// The Keep lies in the secret Lair, which lies in the City. The Gate is both in the Lair and, later, in the City.
/// The Keep is a City in a Dungeon, which is a mismatch, and the Ruin (no Tier of its own) takes its Tier from the Lair.
struct Places {
    w: World,
    silas: i64,
    city: i64,
    lair: i64,
    keep: i64,
    gate: i64,
    ruin: i64,
}

fn places() -> Places {
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let city = w.node("The City");
    w.set_labels(city, &["City"]);
    let lair = w.secret_node("The Lair", &["Dungeon/POI"], &[silas]);
    let keep = w.node("The Keep");
    w.set_labels(keep, &["City"]);
    let gate = w.node("The Gate");
    let ruin = w.node("The Ruin");
    w.within(lair, city);
    w.within(keep, lair);
    w.within(gate, lair);
    w.within(gate, city);
    w.within(ruin, lair);
    Places {
        w,
        silas,
        city,
        lair,
        keep,
        gate,
        ruin,
    }
}

#[test]
fn a_tree_never_names_a_hidden_secret_node_as_parent_or_child_or_flags_a_mismatch_for_it() {
    let p = places();
    let find = |tree: &[TreeNode], id: i64| tree.iter().find(|n| n.node.id == id).cloned();

    let known = p.w.tree(as_seen_by(p.silas));
    assert!(
        find(&known, p.keep).unwrap().mismatch,
        "a City in a Dungeon"
    );
    assert_eq!(find(&known, p.gate).unwrap().parent_id, Some(p.lair));

    let view = as_seen_by(p.keep);
    let tree = p.w.tree(view);
    let shown: Vec<i64> = tree.iter().map(|n| n.node.id).collect();
    assert_eq!(
        shown,
        [p.city, p.gate],
        "the Keep and the Ruin hang on nothing"
    );
    let city = find(&tree, p.city).unwrap();
    assert_eq!(
        city.child_ids,
        [p.gate],
        "\"+N more\" does not count the Lair"
    );
    let gate = find(&tree, p.gate).unwrap();
    assert_eq!(
        (gate.parent_id, gate.depth),
        (Some(p.city), 1),
        "its other container"
    );
    assert!(tree.iter().all(|n| !n.mismatch));
    p.w.assert_gone(p.lair, &[], view);
}

#[test]
fn the_unplaced_count_never_counts_a_hidden_secret_node_or_what_only_it_holds() {
    let p = places();
    let relic = p.w.secret_node("The Relic", &[], &[]);
    let count = |filter| {
        let tree = tree_view(&p.w.path, None, HopLimit::Hops(1), 0, false, filter).unwrap();
        assert_eq!(tree.unplaced_count, p.w.unplaced(filter).len());
        tree.unplaced_count
    };
    assert_eq!(count(EdgeFilter::default()), 2, "Silas and the Relic");
    assert_eq!(count(as_seen_by(p.keep)), 1, "Silas alone");
    assert!(!p.w.unplaced(as_seen_by(p.keep)).contains(&relic));
}

#[test]
fn a_tier_is_never_taken_from_a_hidden_secret_container() {
    let p = places();
    let tier_of = |filter, id| {
        resolve_tiers(&p.w.path, filter)
            .unwrap()
            .into_iter()
            .find(|t| t.node_id == id)
    };
    let known = tier_of(as_seen_by(p.silas), p.ruin).unwrap();
    assert!(known.inferred && known.tier.is_some());
    assert_eq!(known.container_id, Some(p.lair));

    let view = as_seen_by(p.keep);
    assert!(
        tier_of(view, p.lair).is_none(),
        "the Lair has no row at all"
    );
    let ruin = tier_of(view, p.ruin).unwrap();
    assert_eq!((ruin.container_id, ruin.tier), (None, None));
    assert!(!ruin.inferred);
    let gate = tier_of(view, p.gate).unwrap();
    assert_eq!(gate.container_id, Some(p.city));
}

#[test]
fn paging_the_unplaced_nodes_never_counts_the_hidden_ones() {
    let w = empty_world();
    let first = w.node("Silas Quint");
    let hidden: Vec<i64> = (0..3)
        .map(|i| w.secret_node(&format!("Relic {i}"), &[], &[]))
        .collect();
    bulk::seed(&w.path, |seed| {
        for i in 0..NODE_CAP {
            seed.node(&format!("Citizen {i}"));
        }
    });

    let view = as_seen_by(first);
    let mut seen = Vec::new();
    loop {
        let page = list_unplaced(&w.path, seen.len(), view).unwrap();
        assert_eq!(page.total, NODE_CAP + 1);
        seen.extend(page.nodes.iter().map(|n| n.id));
        if !page.truncated {
            break;
        }
    }
    assert_eq!(seen.len(), NODE_CAP + 1);
    assert!(hidden.iter().all(|id| !seen.contains(id)));
}

// ---- with the other filters --------------------------------------------------------------------

#[test]
fn past_and_rumored_edges_do_not_reveal_a_hidden_secret_node() {
    let s = scene();
    set_edge_time_state(&s.w.path, s.serves, TimeState::Past).unwrap();
    set_edge_certainty(&s.w.path, s.rules, Certainty::Rumor).unwrap();
    for include_past in [false, true] {
        for include_rumors in [false, true] {
            let view = EdgeFilter {
                include_past,
                include_rumors,
                ..as_seen_by(s.aldric)
            };
            s.w.assert_gone(s.cult, &[s.serves, s.leads, s.rules], view);
        }
    }
}

#[test]
fn a_date_and_an_audience_each_hide_their_own() {
    let s = scene();
    let day = |year| CalendarDate {
        year,
        month: 1,
        day: 1,
    };
    save_calendar(&s.w.path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    let rite = s.w.secret_node("The Rite", &["Event"], &[s.silas]);
    let start = DateEntry::Exact {
        year: Some(500),
        month: Some(1),
        day: Some(1),
        precision: DatePrecision::Day,
        about: false,
    };
    set_node_dates(&s.w.path, rite, Some(start), None).unwrap();
    let held = s.w.edge(rite, s.market, "held at");
    let at = |year, audience| EdgeFilter {
        as_of: Some(day(year)),
        audience: Some(audience),
        ..EdgeFilter::default()
    };

    // The date would show the Rite, and the Audience does not know it.
    s.w.assert_gone(rite, &[held], at(600, s.aldric));
    // The Audience knows it, and it has not happened yet.
    let early = s.w.hidden(at(400, s.silas));
    assert!(early.0.contains(&rite) && early.1.contains(&held));
    // Both show it.
    let late = s.w.hidden(at(600, s.silas));
    assert!(!late.0.contains(&rite) && !late.1.contains(&held));
    s.w.assert_gone(s.cult, &[s.serves], at(400, s.aldric));
}

#[test]
fn a_date_alone_hides_an_unreached_secret_node_as_it_does_a_public_one() {
    let w = empty_world();
    save_calendar(&w.path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    let start = DateEntry::Exact {
        year: Some(500),
        month: Some(1),
        day: Some(1),
        precision: DatePrecision::Day,
        about: false,
    };
    let rite = w.node("The Rite");
    w.set_labels(rite, &["Event"]);
    set_node_dates(&w.path, rite, Some(start), None).unwrap();
    // Each is linked only to an Event that has not happened yet.
    let public = w.node("The Hall");
    let secret = w.secret_node("The Crypt", &[], &[]);
    w.edge(rite, public, "held at");
    w.edge(rite, secret, "held at");
    let on = |year| EdgeFilter {
        as_of: Some(CalendarDate {
            year,
            month: 1,
            day: 1,
        }),
        ..EdgeFilter::default()
    };

    let early = w.hidden(on(400)).0;
    assert!(early.contains(&public) && early.contains(&secret));
    let late = w.hidden(on(600)).0;
    assert!(!late.contains(&public) && !late.contains(&secret));
}

#[test]
fn what_is_hidden_is_exactly_what_the_filtered_query_leaves_out() {
    // Ghosted mode asks for everything and fades the hidden set, so the two must agree.
    let s = scene();
    let everything = s.w.hood(s.aldric, EdgeFilter::default());
    for viewer in [s.aldric, s.market, s.silas, s.cult] {
        let view = as_seen_by(viewer);
        let (hidden_nodes, hidden_edges) = s.w.hidden(view);
        let shown = s.w.hood(s.aldric, view);
        let left: Vec<i64> = everything
            .nodes
            .iter()
            .map(|n| n.node.id)
            .filter(|id| !hidden_nodes.contains(id))
            .collect();
        let mut got: Vec<i64> = shown.nodes.iter().map(|n| n.node.id).collect();
        got.sort();
        let mut left = left;
        left.sort();
        assert_eq!(got, left, "Nodes as {viewer} sees them");
        let left: Vec<i64> = everything
            .edges
            .iter()
            .map(|e| e.id)
            .filter(|id| !hidden_edges.contains(id))
            .collect();
        let got: Vec<i64> = shown.edges.iter().map(|e| e.id).collect();
        assert_eq!(got, left, "Edges as {viewer} sees them");
    }
    assert!(s.w.hidden(as_seen_by(s.aldric)).1.len() < everything.edges.len());
    assert!(!s.w.hidden(as_seen_by(s.aldric)).1.contains(&s.trades));
}

// ---- changes show at once ----------------------------------------------------------------------

#[test]
fn every_change_of_who_knows_a_node_shows_in_the_next_query() {
    // The graph is cached by revision, and so are its filtered indexes. A stale one would keep showing the Node.
    let s = scene();
    let view = as_seen_by(s.aldric);
    let hidden = || s.w.hidden(view).0.contains(&s.cult);
    let shown = || s.w.reached(s.aldric, view).iter().any(|n| n.0 == s.cult);
    assert!(hidden() && !shown());

    // Whether they hide it is not asked: who knows it is.
    for knows in [only(&[s.aldric]), secret_to(&[s.aldric]), everyone()] {
        set_node_known_by(&s.w.path, s.cult, nobody()).unwrap();
        assert!(hidden() && !shown());
        set_node_known_by(&s.w.path, s.cult, knows).unwrap();
        assert!(!hidden() && shown());
    }
    set_node_known_by(&s.w.path, s.cult, only(&[s.silas])).unwrap();
    assert!(hidden() && !shown());
    undo(&s.w.path).unwrap();
    assert!(!hidden() && shown());
}

#[test]
fn deleting_the_only_knower_hides_the_node_from_everyone() {
    let s = scene();
    delete_node(&s.w.path, s.silas).unwrap();
    for viewer in [s.aldric, s.market, s.cult, s.silas] {
        s.w.assert_gone(s.cult, &[s.serves, s.rules], as_seen_by(viewer));
    }
}

// ---- what the shown Nodes carry ----------------------------------------------------------------

/// Every Node that a filtered query returns in full, with the query's name.
fn returned(w: &World, focus: i64, filter: EdgeFilter) -> Vec<(&'static str, Node)> {
    let hood = w.hood(focus, filter).nodes.into_iter();
    let tree = w.tree(filter).into_iter();
    let page = list_unplaced(&w.path, 0, filter).unwrap().nodes.into_iter();
    hood.map(|n| ("neighbourhood", n.node))
        .chain(tree.map(|n| ("tree_view", n.node)))
        .chain(page.map(|n| ("list_unplaced", n)))
        .collect()
}

/// The Duke in his City, and a Hermit in no place, each with a secret Silas knows and one nobody knows.
fn secret_holders() -> (World, [i64; 4]) {
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let duke = w.node("Duke Perrin");
    let city = w.node("The City");
    let hermit = w.node("A Hermit");
    w.within(duke, city);
    for holder in [duke, hermit] {
        add_secret(&w.path, holder, 0, "He is a changeling.", &[]);
        add_secret(&w.path, holder, 1, "He gambles.", &[silas, duke]);
    }
    (w, [silas, duke, city, hermit])
}

#[test]
fn view_as_hides_each_secret_the_audience_does_not_know() {
    let (w, [silas, duke, city, hermit]) = secret_holders();
    let texts = |audience: i64, id: i64| -> Vec<(&str, Vec<String>)> {
        returned(&w, duke, as_seen_by(audience))
            .into_iter()
            .filter(|(_, n)| n.id == id)
            .map(|(query, n)| (query, n.secrets.into_iter().map(|s| s.text).collect()))
            .collect()
    };
    let known = vec!["He gambles.".to_string()];

    assert_eq!(
        texts(silas, duke),
        [
            ("neighbourhood", known.clone()),
            ("tree_view", known.clone())
        ]
    );
    assert_eq!(texts(silas, hermit), [("list_unplaced", known)]);
    // The secret nobody knows is nobody's, and holding a secret is not knowing it.
    assert_eq!(
        texts(city, duke),
        [("neighbourhood", vec![]), ("tree_view", vec![])]
    );
    assert_eq!(texts(hermit, hermit), [("list_unplaced", vec![])]);
}

#[test]
fn view_as_never_says_who_knows_a_node_or_a_secret() {
    let (w, [silas, duke, _, _]) = secret_holders();
    let cult = w.secret_node("The Cult", &[], &[silas, duke]);
    w.edge(cult, duke, "owns");
    w.within(cult, duke);

    let seen = returned(&w, duke, as_seen_by(silas));
    assert!(
        seen.iter().any(|(_, n)| n.id == cult),
        "Silas knows the Cult"
    );
    for (query, node) in seen {
        assert_eq!(node.known_by, None, "{query} on {}", node.title);
        for secret in &node.secrets {
            assert_eq!(secret.known_by, None, "{query} says who knows a secret");
        }
    }
}

/// The level of this Node in each answer that carries whole Nodes, with the query's name.
fn levels(w: &World, focus: i64, id: i64, filter: EdgeFilter) -> Vec<(&'static str, KnownByLevel)> {
    returned(w, focus, filter)
        .into_iter()
        .filter(|(_, n)| n.id == id)
        .map(|(query, n)| (query, n.level))
        .collect()
}

#[test]
fn view_as_says_the_level_of_every_node_it_shows() {
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let city = w.node("The City");
    let cult = w.node("The Cult");
    let hermit = w.node("A Hermit");
    w.within(cult, city);
    for (sent, level) in [
        (everyone(), KnownByLevel::Public),
        (only(&[silas]), KnownByLevel::LittleKnown),
        (hidden_by(&[silas]), KnownByLevel::Secret),
    ] {
        for id in [cult, hermit] {
            set_node_known_by(&w.path, id, sent.clone()).unwrap();
        }
        // The DM and the Audience read the same level. The City beside it keeps its own.
        for filter in [as_seen_by(silas), EdgeFilter::default()] {
            assert_eq!(
                levels(&w, city, cult, filter),
                [("neighbourhood", level), ("tree_view", level)]
            );
            assert_eq!(levels(&w, city, hermit, filter), [("list_unplaced", level)]);
            assert_eq!(
                levels(&w, city, city, filter),
                [
                    ("neighbourhood", KnownByLevel::Public),
                    ("tree_view", KnownByLevel::Public)
                ]
            );
        }
    }
}

#[test]
fn an_unknown_node_is_in_no_audiences_answer_and_says_its_level_to_ghosted() {
    // Ghosted asks for the DM's answer and fades the hidden set.
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let city = w.node("The City");
    let cult = w.secret_node("The Cult", &[], &[]);
    let inside = w.within(cult, city);
    for viewer in [silas, city, cult] {
        w.assert_gone(cult, &[inside], as_seen_by(viewer));
        assert_eq!(levels(&w, city, cult, as_seen_by(viewer)), []);
    }
    assert_eq!(
        levels(&w, city, cult, EdgeFilter::default()),
        [
            ("neighbourhood", KnownByLevel::Unknown),
            ("tree_view", KnownByLevel::Unknown)
        ]
    );
}

#[test]
fn a_node_that_falls_to_nobody_says_unknown_on_its_own_too() {
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let cult = w.secret_node("The Cult", &[], &[silas]);
    assert_eq!(get_node(&w.path, cult).unwrap().level, KnownByLevel::Secret);
    delete_node(&w.path, silas).unwrap();
    let node = get_node(&w.path, cult).unwrap();
    assert_eq!(node.level, KnownByLevel::Unknown);
    assert_eq!(node.known_by.unwrap().level, node.level);
}

/// Every answer that View as gives this Audience, as the UI receives it.
fn on_the_wire(w: &World, focus: i64, audience: i64) -> Vec<String> {
    let view = as_seen_by(audience);
    let text = |value: serde_json::Value| value.to_string();
    vec![
        text(serde_json::to_value(w.hood(focus, view)).unwrap()),
        text(
            serde_json::to_value(tree_view(&w.path, None, HopLimit::All, 0, true, view).unwrap())
                .unwrap(),
        ),
        text(serde_json::to_value(list_unplaced(&w.path, 0, view).unwrap()).unwrap()),
        text(serde_json::to_value(resolve_tiers(&w.path, view).unwrap()).unwrap()),
        text(serde_json::to_value(hidden_in_view(&w.path, view).unwrap()).unwrap()),
    ]
}

#[test]
fn what_view_as_sends_is_the_same_whoever_else_knows_and_however_many() {
    // The same bytes with one knower and with three: so no id or title of another knower, and no count of them, is in
    // any answer. The level is the same in both, and is there.
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let duke = w.node("Duke Perrin");
    let city = w.node("The City");
    let cult = w.node("The Cult");
    let hermit = w.node("A Hermit");
    // Only who knows a fact could name these two: nobody knows them, and they touch no Edge.
    let ysra = w.secret_node("Lady Ysra", &[], &[]);
    let mill = w.secret_node("Old Mill", &[], &[]);
    let owns = w.edge(cult, duke, "owns");
    let inside = w.within(cult, city);
    let text = format!("He answers to @[The City](node:{city}).");
    let card = |known_by| CardContent {
        title: "Duke Perrin".into(),
        hook: String::new(),
        traits: Vec::new(),
        secrets: vec![new_entry(text.clone(), known_by)],
    };
    save_card(&w.path, duke, card(only(&[silas])), None).unwrap();
    for (being_hidden, level) in [(false, "littleKnown"), (true, "secret")] {
        let sent_with = |knowers: &[i64]| {
            let known_by = || {
                if being_hidden {
                    hidden_by(knowers)
                } else {
                    only(knowers)
                }
            };
            for id in [cult, hermit] {
                set_node_known_by(&w.path, id, known_by()).unwrap();
            }
            for id in [owns, inside] {
                set_edge_known_by(&w.path, id, known_by()).unwrap();
            }
            let id = get_node(&w.path, duke).unwrap().secrets[0].id;
            let mut content = card(known_by());
            content.secrets[0].id = Some(id);
            save_card(&w.path, duke, content, None).unwrap();
            on_the_wire(&w, duke, silas)
        };

        let alone = sent_with(&[silas]);
        assert_eq!(alone, sent_with(&[silas, ysra, mill]));

        let said = format!("\"level\":\"{level}\"");
        // The Cult, its two Edges and the Duke's secret link in the graph; the Hermit is unplaced.
        assert_eq!(alone[0].matches(&said).count(), 4, "{}", alone[0]);
        assert!(alone[1].contains(&said), "{}", alone[1]);
        assert!(alone[2].contains(&said), "{}", alone[2]);
        for answer in &alone {
            for word in ["Lady Ysra", "Old Mill", "knowers", "beingHidden", "scope"] {
                assert!(!answer.contains(word), "{word}: {answer}");
            }
        }
    }
}

#[test]
fn view_as_does_not_hint_at_a_secret_it_hides() {
    // A Node with a title and one secret is no Stub for the DM. An Audience that does not know the secret sees a Stub.
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let duke = w.node("Duke Perrin");
    w.edge(duke, silas, "employs");
    add_secret(&w.path, duke, 0, "He is a changeling.", &[silas]);
    let stub = |filter| {
        let found: Vec<bool> = returned(&w, duke, filter)
            .into_iter()
            .filter(|(_, n)| n.id == duke)
            .map(|(_, n)| n.stub)
            .collect();
        assert_eq!(found.len(), 2, "the neighbourhood and the unplaced list");
        found
    };
    assert_eq!(stub(EdgeFilter::default()), [false, false]);
    assert_eq!(stub(as_seen_by(silas)), [false, false]);
    assert_eq!(stub(as_seen_by(duke)), [true, true]);
}

#[test]
fn the_dms_view_carries_every_secret_and_every_known_by_list() {
    let (w, [silas, duke, _, _]) = secret_holders();
    let cult = w.secret_node("The Cult", &[], &[silas]);
    w.within(cult, duke);
    let seen = returned(&w, duke, EdgeFilter::default());
    assert!(seen.len() >= 8);
    for (query, node) in seen {
        assert_eq!(node, get_node(&w.path, node.id).unwrap(), "{query}");
    }
}

// ---- a known secret Node is shown whatever its Edges --------------------------------------------

#[test]
fn a_secret_node_its_audience_knows_is_shown_even_when_all_its_edges_are_hidden() {
    // The Cult's one Edge names the Harbour as its Audience, so Silas cannot see the Edge. The Cult is still his.
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let harbour = w.node("Harbour");
    let cult = w.secret_node("The Cult", &[], &[silas]);
    let rules = w.edge(cult, harbour, "rules");
    set_edge_audiences(&w.path, rules, &[harbour]).unwrap();
    let view = as_seen_by(silas);

    assert_eq!(w.hidden(view), (vec![harbour], vec![rules]));
    assert_eq!(w.reached(cult, view), [(cult, 0)]);
    let focus = tree_view(&w.path, Some(cult), HopLimit::All, 0, true, view).unwrap();
    assert_eq!(
        focus.nodes.iter().map(|n| n.node.id).collect::<Vec<_>>(),
        [cult]
    );
    assert!(w.unplaced(view).contains(&cult));

    // The Harbour is public and its only Edge is hidden, so it is hidden as before. The Harbour sees the Edge.
    w.assert_gone(cult, &[rules], as_seen_by(harbour));
}

#[test]
fn a_secret_node_nobody_on_its_list_is_shown_for_no_audience_at_all() {
    // Knowing the list is what shows a secret Node. A public Node with the same hidden Edge is still hidden.
    let w = empty_world();
    let silas = w.node("Silas Quint");
    let harbour = w.node("Harbour");
    let cult = w.secret_node("The Cult", &[], &[]);
    let rules = w.edge(cult, harbour, "rules");
    set_edge_audiences(&w.path, rules, &[harbour]).unwrap();
    let view = as_seen_by(silas);

    assert!(w.hidden(view).0.contains(&cult));
    assert!(!w.unplaced(view).contains(&cult));
    assert!(tree_view(&w.path, Some(cult), HopLimit::All, 0, true, view)
        .unwrap()
        .nodes
        .is_empty());
}
