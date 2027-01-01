//! "View as" (ADR 0028, ticket 02): the Nodes and Edges the view leaves out, for ghosting them, and how the audience
//! filter combines with the "as of a date" filter (ADR 0031). Tests call the public engine API on real temporary
//! World files. The hidden set and the neighbourhood must agree: what a filter hides is exactly what the filtered
//! query leaves out of the unfiltered one.
mod support;

use std::path::Path;

use support::links::only;
use support::{label_id, label_node};
use tempfile::tempdir;
use world_engine::{
    calendar_preset, create_edge, create_node, create_world, hidden_in_view, neighbourhood_page,
    save_calendar, set_edge_dates, set_edge_known_by, set_node_dates, set_node_text, CalendarDate,
    CalendarInput, CalendarPreset, DateEntry, DatePrecision, EdgeFilter, HopLimit, TextField,
};

fn world_with_calendar() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let mut input: CalendarInput = calendar_preset(CalendarPreset::EarthStyle);
    input.present = CalendarDate {
        year: 1000,
        month: 6,
        day: 1,
    };
    save_calendar(&path, input).unwrap();
    (dir, path)
}

fn day(year: i64, month: u32, day: u32) -> DateEntry {
    DateEntry::Exact {
        year: Some(year),
        month: Some(month),
        day: Some(day),
        precision: DatePrecision::Day,
        about: false,
    }
}

fn at(year: i64) -> CalendarDate {
    CalendarDate {
        year,
        month: 1,
        day: 1,
    }
}

fn view(date: Option<CalendarDate>, audience: Option<i64>) -> EdgeFilter {
    EdgeFilter {
        as_of: date,
        audience,
        ..EdgeFilter::default()
    }
}

/// The Node ids of the neighbourhood of `focus` (every hop), sorted.
fn shown(path: &Path, focus: i64, filter: EdgeFilter) -> Vec<i64> {
    let mut ids: Vec<i64> = neighbourhood_page(path, focus, HopLimit::All, 0, filter)
        .unwrap()
        .nodes
        .into_iter()
        .map(|n| n.node.id)
        .collect();
    ids.sort();
    ids
}

struct Scene {
    harasia: i64,
    sapphire: i64,
    cult: i64,
    guard: i64,
    relic: i64,
    coronation: i64,
    rules: i64,
    guards: i64,
    secret: i64,
    crowns: i64,
    path: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

/// A focus Node with four Edges, one of them to a dated Event. Known to the cult: `rules` and `secret`.
/// `guards` is dated from year 300, `secret` runs 100 to 150, `crowns` ends at the Event (dated 500).
fn scene() -> Scene {
    let (dir, path) = world_with_calendar();
    let harasia = create_node(&path, "Harasia").unwrap().id;
    let sapphire = create_node(&path, "Sapphire Empire").unwrap().id;
    let cult = create_node(&path, "Cult of the Seven").unwrap().id;
    let guard = create_node(&path, "Guard").unwrap().id;
    let relic = create_node(&path, "Relic").unwrap().id;
    let coronation = create_node(&path, "Coronation").unwrap().id;
    label_node(&path, coronation, label_id(&path, "Event"));
    set_node_dates(&path, coronation, Some(day(500, 1, 1)), None).unwrap();

    let rules = create_edge(&path, harasia, sapphire, "rules", false)
        .unwrap()
        .id;
    set_edge_known_by(&path, rules, only(&[cult])).unwrap();
    let guards = create_edge(&path, harasia, guard, "guards", false)
        .unwrap()
        .id;
    set_edge_dates(&path, guards, Some(day(300, 1, 1)), None).unwrap();
    let secret = create_edge(&path, harasia, relic, "hides", false)
        .unwrap()
        .id;
    set_edge_known_by(&path, secret, only(&[cult])).unwrap();
    set_edge_dates(&path, secret, Some(day(100, 1, 1)), Some(day(150, 12, 31))).unwrap();
    let crowns = create_edge(&path, harasia, coronation, "crowns", false)
        .unwrap()
        .id;

    Scene {
        harasia,
        sapphire,
        cult,
        guard,
        relic,
        coronation,
        rules,
        guards,
        secret,
        crowns,
        path,
        _dir: dir,
    }
}

fn sorted(mut ids: Vec<i64>) -> Vec<i64> {
    ids.sort();
    ids
}

#[test]
fn an_audience_hides_the_edges_and_the_nodes_it_does_not_know() {
    let s = scene();
    let hidden = hidden_in_view(&s.path, view(None, Some(s.sapphire))).unwrap();

    // `rules` and `secret` are known only by the cult, so Sapphire does not know them. Their far ends then have no
    // Edge Sapphire knows, so they are hidden too. Node text is not audience-scoped, but Nodes still follow their Edges.
    assert_eq!(hidden.edge_ids, sorted(vec![s.rules, s.secret]));
    assert_eq!(hidden.node_ids, sorted(vec![s.sapphire, s.relic]));
}

#[test]
fn a_date_hides_what_it_leaves_out_whatever_the_audience() {
    let s = scene();
    let hidden = hidden_in_view(&s.path, view(Some(at(200)), None)).unwrap();

    // At year 200: `guards` is not yet, `secret` has ended at 150, and `crowns` reaches the Event, which is dated 500.
    assert_eq!(hidden.edge_ids, sorted(vec![s.guards, s.secret, s.crowns]));
    assert_eq!(
        hidden.node_ids,
        sorted(vec![s.guard, s.relic, s.coronation])
    );
}

#[test]
fn the_as_of_and_audience_filters_combine_into_one_hidden_set() {
    let s = scene();

    // At year 120 the date keeps `secret` (it runs 100 to 150) and drops `guards` and `crowns`. The cult knows `secret`,
    // so it stays visible to the cult and is hidden only for the Sapphire Empire.
    let cult = hidden_in_view(&s.path, view(Some(at(120)), Some(s.cult))).unwrap();
    assert_eq!(cult.edge_ids, sorted(vec![s.guards, s.crowns]));
    assert_eq!(cult.node_ids, sorted(vec![s.guard, s.coronation]));

    // For the Sapphire Empire the same date hides everything the audience and the date each leave out. The focus has
    // Edges and none of them is known to Sapphire, so it is hidden too (a Node appears as known to X only if X knows
    // one of its Edges, or it has none).
    let sapphire = hidden_in_view(&s.path, view(Some(at(120)), Some(s.sapphire))).unwrap();
    assert_eq!(
        sapphire.edge_ids,
        sorted(vec![s.rules, s.guards, s.secret, s.crowns])
    );
    assert_eq!(
        sapphire.node_ids,
        sorted(vec![s.harasia, s.sapphire, s.guard, s.relic, s.coronation])
    );
}

#[test]
fn the_combined_view_shows_what_the_unfiltered_neighbourhood_shows_minus_the_hidden_set() {
    let s = scene();
    let filter = view(Some(at(200)), Some(s.cult));
    let hidden = hidden_in_view(&s.path, filter).unwrap();

    let everything = shown(&s.path, s.harasia, EdgeFilter::default());
    let expected: Vec<i64> = everything
        .into_iter()
        .filter(|id| !hidden.node_ids.contains(id))
        .collect();

    assert_eq!(shown(&s.path, s.harasia, filter), expected);
    assert_eq!(expected, vec![s.harasia, s.sapphire]);
}

#[test]
fn with_neither_filter_or_an_audience_that_knows_every_edge_nothing_is_hidden() {
    let s = scene();
    let none = hidden_in_view(&s.path, view(None, None)).unwrap();
    assert!(none.edge_ids.is_empty());
    assert!(none.node_ids.is_empty());

    // The cult knows every Edge of the focus while no date is set.
    let cult = hidden_in_view(&s.path, view(None, Some(s.cult))).unwrap();
    assert!(cult.edge_ids.is_empty());
    assert!(cult.node_ids.is_empty());
}

// --- Node text is shown as it is saved in View as: a viewed Node keeps its hook and traits, unchanged ---

#[test]
fn a_node_shown_in_view_as_keeps_its_hook_and_traits_exactly() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let aldric = create_node(&path, "Aldric").unwrap().id;
    let market = create_node(&path, "Market").unwrap().id;
    create_edge(&path, aldric, market, "trades at", false).unwrap();
    let hook = "A grey-eyed smith — who *never* forgets a debt";
    let trait_text = "Sworn to the Cult; hums when nervous (see \"Ledger\")";
    set_node_text(&path, aldric, TextField::Hook, hook, None).unwrap();
    set_node_text(&path, aldric, TextField::Trait(0), trait_text, None).unwrap();

    let as_dm = neighbourhood_page(&path, aldric, HopLimit::All, 0, EdgeFilter::default()).unwrap();
    let as_aldric =
        neighbourhood_page(&path, aldric, HopLimit::All, 0, view(None, Some(aldric))).unwrap();

    let dm_focus = as_dm.nodes.iter().find(|n| n.node.id == aldric).unwrap();
    let viewed = as_aldric
        .nodes
        .iter()
        .find(|n| n.node.id == aldric)
        .unwrap();
    assert_eq!(viewed.node.hook, hook, "the hook is shown as saved");
    assert_eq!(
        viewed.node.traits,
        vec![trait_text.to_string()],
        "the trait is shown as saved"
    );
    assert_eq!(
        viewed.node.hook, dm_focus.node.hook,
        "the view changes what is shown, not the text"
    );
    assert_eq!(viewed.node.traits, dm_focus.node.traits);
}
