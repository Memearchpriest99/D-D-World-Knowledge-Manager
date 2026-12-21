//! The "as of a date" view (ADR 0031, ticket 12). A query-time filter: an Edge shows when its since is on or before the
//! date and its until on or after it (open ends are open, undated Edges always show); an Event after the date and a
//! Period not covering it are hidden; every other Node shows. It composes with the Edge filters and never changes
//! Time State.
mod support;

use support::{label_id, label_node};
use tempfile::tempdir;
use world_engine::{
    calendar_preset, create_edge, create_node, create_world, edge_dates, get_edge, hidden_in_view,
    neighbourhood_page, save_calendar, set_edge_dates, set_edge_time_state, set_node_dates,
    set_node_repeat, tree_view, CalendarDate, CalendarInput, CalendarPreset, DateEntry,
    DatePrecision, EdgeFilter, HopLimit, Repeat, TimeState,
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

fn at(year: i64, month: u32, day_of_month: u32) -> CalendarDate {
    CalendarDate {
        year,
        month,
        day: day_of_month,
    }
}

/// The filter at a date, with the Edge filters at their defaults (past hidden, rumors shown).
fn as_of(date: CalendarDate) -> EdgeFilter {
    EdgeFilter {
        as_of: Some(date),
        audience: None,
        ..EdgeFilter::default()
    }
}

/// The Node ids in the neighbourhood of `focus` within `hops`, under `filter`.
fn reach(path: &std::path::Path, focus: i64, hops: u32, filter: EdgeFilter) -> Vec<i64> {
    let mut ids: Vec<i64> = neighbourhood_page(path, focus, HopLimit::Hops(hops), 0, filter)
        .unwrap()
        .nodes
        .into_iter()
        .map(|n| n.node.id)
        .collect();
    ids.sort();
    ids
}

/// A focus Node joined to a neighbour by an Edge. Returns (focus, neighbour, edge).
fn pair_with_edge(path: &std::path::Path, predicate: &str) -> (i64, i64, i64) {
    let focus = create_node(path, "Aldric").unwrap().id;
    let other = create_node(path, "Eldermarch").unwrap().id;
    let edge = create_edge(path, focus, other, predicate, false)
        .unwrap()
        .id;
    (focus, other, edge)
}

#[test]
fn an_edge_shows_only_between_its_since_and_until() {
    let (_dir, path) = world_with_calendar();
    let (focus, other, edge) = pair_with_edge(&path, "rules");
    set_edge_dates(&path, edge, Some(day(100, 1, 1)), Some(day(140, 12, 31))).unwrap();

    assert_eq!(
        reach(&path, focus, 1, as_of(at(120, 5, 5))),
        vec![focus, other]
    );
    assert_eq!(reach(&path, focus, 1, as_of(at(99, 12, 31))), vec![focus]);
    assert_eq!(reach(&path, focus, 1, as_of(at(141, 1, 1))), vec![focus]);
    // The ends themselves are on the line: on or before, on or after.
    assert_eq!(
        reach(&path, focus, 1, as_of(at(100, 1, 1))),
        vec![focus, other]
    );
    assert_eq!(
        reach(&path, focus, 1, as_of(at(140, 12, 31))),
        vec![focus, other]
    );
}

#[test]
fn an_open_end_counts_as_open() {
    let (_dir, path) = world_with_calendar();
    let (focus, other, edge) = pair_with_edge(&path, "rules");
    set_edge_dates(&path, edge, Some(day(100, 1, 1)), None).unwrap();

    assert_eq!(
        reach(&path, focus, 1, as_of(at(9000, 1, 1))),
        vec![focus, other]
    );
    assert_eq!(reach(&path, focus, 1, as_of(at(99, 1, 1))), vec![focus]);

    let (focus2, other2, edge2) = pair_with_edge(&path, "guards");
    set_edge_dates(&path, edge2, None, Some(day(140, 1, 1))).unwrap();
    assert_eq!(
        reach(&path, focus2, 1, as_of(at(1, 1, 1))),
        vec![focus2, other2]
    );
    assert_eq!(reach(&path, focus2, 1, as_of(at(141, 1, 1))), vec![focus2]);
}

#[test]
fn an_undated_edge_always_shows() {
    let (_dir, path) = world_with_calendar();
    let (focus, other, _edge) = pair_with_edge(&path, "rules");

    assert_eq!(
        reach(&path, focus, 1, as_of(at(1, 1, 1))),
        vec![focus, other]
    );
    assert_eq!(
        reach(&path, focus, 1, as_of(at(5000, 1, 1))),
        vec![focus, other]
    );
}

#[test]
fn an_event_after_the_date_is_hidden_and_one_on_or_before_it_shows() {
    let (_dir, path) = world_with_calendar();
    let (focus, other, _edge) = pair_with_edge(&path, "rules");
    let event = create_node(&path, "Coronation").unwrap().id;
    label_node(&path, event, label_id(&path, "Event"));
    create_edge(&path, focus, event, "held", false).unwrap();
    set_node_dates(&path, event, Some(day(500, 3, 2)), None).unwrap();

    assert_eq!(
        reach(&path, focus, 1, as_of(at(499, 12, 31))),
        vec![focus, other],
        "the Event is hidden, and so is its Edge"
    );
    let mut on_the_day = vec![focus, other, event];
    on_the_day.sort();
    assert_eq!(
        reach(&path, focus, 1, as_of(at(500, 3, 2))),
        on_the_day,
        "on the day, the Event shows"
    );
}

#[test]
fn a_period_shows_only_while_it_covers_the_date() {
    let (_dir, path) = world_with_calendar();
    let (focus, _other, _edge) = pair_with_edge(&path, "rules");
    let war = create_node(&path, "Long War").unwrap().id;
    label_node(&path, war, label_id(&path, "Period"));
    create_edge(&path, focus, war, "fought", false).unwrap();
    set_node_dates(&path, war, Some(day(200, 1, 1)), Some(day(210, 12, 31))).unwrap();

    assert!(!reach(&path, focus, 1, as_of(at(199, 6, 1))).contains(&war));
    assert!(reach(&path, focus, 1, as_of(at(205, 6, 1))).contains(&war));
    assert!(!reach(&path, focus, 1, as_of(at(211, 1, 1))).contains(&war));
}

#[test]
fn a_period_with_no_end_is_ongoing_from_its_start() {
    let (_dir, path) = world_with_calendar();
    let (focus, _other, _edge) = pair_with_edge(&path, "rules");
    let reign = create_node(&path, "Queen Ysolde").unwrap().id;
    label_node(&path, reign, label_id(&path, "Period"));
    create_edge(&path, focus, reign, "reigns", false).unwrap();
    set_node_dates(&path, reign, Some(day(300, 1, 1)), None).unwrap();

    assert!(!reach(&path, focus, 1, as_of(at(299, 12, 31))).contains(&reign));
    assert!(reach(&path, focus, 1, as_of(at(4000, 1, 1))).contains(&reign));
}

#[test]
fn a_node_without_the_date_labels_always_shows() {
    let (_dir, path) = world_with_calendar();
    let (focus, other, _edge) = pair_with_edge(&path, "rules");

    assert_eq!(
        reach(&path, focus, 1, as_of(at(1, 1, 1))),
        vec![focus, other]
    );
}

#[test]
fn the_date_filter_composes_with_the_past_edge_filter() {
    let (_dir, path) = world_with_calendar();
    let (focus, other, edge) = pair_with_edge(&path, "rules");
    set_edge_dates(&path, edge, Some(day(100, 1, 1)), Some(day(140, 1, 1))).unwrap();
    set_edge_time_state(&path, edge, TimeState::Past).unwrap();

    let showing_past = EdgeFilter {
        include_past: true,
        ..as_of(at(120, 1, 1))
    };
    assert_eq!(reach(&path, focus, 1, showing_past), vec![focus, other]);
    assert_eq!(
        reach(&path, focus, 1, as_of(at(120, 1, 1))),
        vec![focus],
        "a past Edge stays hidden by the Edge filter even inside its dates"
    );
}

#[test]
fn the_date_filter_does_not_change_time_state() {
    let (_dir, path) = world_with_calendar();
    let (focus, _other, edge) = pair_with_edge(&path, "rules");
    set_edge_dates(&path, edge, Some(day(100, 1, 1)), Some(day(140, 1, 1))).unwrap();
    let before = get_edge(&path, edge).unwrap();
    let warning_before = edge_dates(&path, edge).unwrap().time_state_warning;

    let _ = reach(&path, focus, 1, as_of(at(500, 1, 1)));

    assert_eq!(get_edge(&path, edge).unwrap().time_state, before.time_state);
    assert_eq!(
        edge_dates(&path, edge).unwrap().time_state_warning,
        warning_before
    );
}

#[test]
fn the_tree_view_applies_the_date_filter_to_containment() {
    let (_dir, path) = world_with_calendar();
    let realm = create_node(&path, "Eldermarch").unwrap().id;
    let city = create_node(&path, "Harbour").unwrap().id;
    let contain = create_edge(&path, city, realm, "located in", true)
        .unwrap()
        .id;
    set_edge_dates(&path, contain, Some(day(400, 1, 1)), None).unwrap();

    let early = tree_view(
        &path,
        Some(realm),
        HopLimit::All,
        0,
        false,
        as_of(at(300, 1, 1)),
    )
    .unwrap();
    assert_eq!(
        early.nodes.iter().map(|n| n.node.id).collect::<Vec<_>>(),
        vec![realm]
    );

    let unfiltered = tree_view(
        &path,
        Some(realm),
        HopLimit::All,
        0,
        false,
        EdgeFilter::default(),
    )
    .unwrap();
    assert_eq!(
        unfiltered.nodes.len(),
        2,
        "the containment Edge places the city without a date filter"
    );
    let late = tree_view(
        &path,
        Some(realm),
        HopLimit::All,
        0,
        false,
        as_of(at(500, 1, 1)),
    )
    .unwrap();
    assert_eq!(late.nodes.len(), 2);
}

#[test]
fn hidden_in_view_lists_the_nodes_and_edges_the_date_filter_leaves_out() {
    let (_dir, path) = world_with_calendar();
    let (focus, other, edge) = pair_with_edge(&path, "rules");
    set_edge_dates(&path, edge, Some(day(100, 1, 1)), Some(day(140, 1, 1))).unwrap();
    let event = create_node(&path, "Coronation").unwrap().id;
    label_node(&path, event, label_id(&path, "Event"));
    set_node_dates(&path, event, Some(day(500, 1, 1)), None).unwrap();

    let hidden = hidden_in_view(
        &path,
        EdgeFilter {
            as_of: Some(at(200, 1, 1)),
            ..EdgeFilter::default()
        },
    )
    .unwrap();

    // The shared hidden set (ticket 02): the Edge's two Nodes have no other Edge the date shows, so they are left out too.
    assert_eq!(hidden.edge_ids, vec![edge]);
    assert_eq!(hidden.node_ids, vec![focus, other, event]);
}

#[test]
fn without_a_calendar_the_date_filter_hides_nothing() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("plain.world");
    create_world(&path, "Plain").unwrap();
    let (focus, other, edge) = pair_with_edge(&path, "rules");
    let _ = edge;

    assert_eq!(
        reach(&path, focus, 1, as_of(at(1, 1, 1))),
        vec![focus, other]
    );
}

#[test]
fn a_repeating_period_shows_in_every_year_it_covers_the_date() {
    let (_dir, path) = world_with_calendar();
    let (focus, _other, _edge) = pair_with_edge(&path, "rules");
    let festival = create_node(&path, "Harvest Week").unwrap().id;
    label_node(&path, festival, label_id(&path, "Period"));
    create_edge(&path, focus, festival, "held at", false).unwrap();
    set_node_dates(&path, festival, Some(day(100, 9, 1)), Some(day(100, 9, 6))).unwrap();
    set_node_repeat(
        &path,
        festival,
        Some(Repeat {
            every_years: 1,
            until: None,
        }),
    )
    .unwrap();

    assert!(
        reach(&path, focus, 1, as_of(at(500, 9, 3))).contains(&festival),
        "a later year's six days cover the date"
    );
    assert!(
        !reach(&path, focus, 1, as_of(at(500, 9, 10))).contains(&festival),
        "the day after the six days is not covered"
    );
    assert!(
        !reach(&path, focus, 1, as_of(at(99, 9, 3))).contains(&festival),
        "before the first occurrence it is hidden"
    );
}

/// Whether a Period of 1 to 3 January, repeating every `every` years from `first`, covers `at`: a brute-force loop
/// over the occurrence years, with no jump.
fn january_period_covers_reference(first: i64, every: i64, at: CalendarDate) -> bool {
    let mut year = first;
    while year <= at.year {
        if year == at.year && at.month == 1 && (1..=3).contains(&at.day) {
            return true;
        }
        year += every;
    }
    false
}

#[test]
fn a_repeating_period_far_from_its_origin_shows_exactly_where_a_reference_loop_covers_the_date() {
    let (_dir, path) = world_with_calendar();
    let (focus, _other, _edge) = pair_with_edge(&path, "rules");
    let festival = create_node(&path, "Old Festival").unwrap().id;
    label_node(&path, festival, label_id(&path, "Period"));
    create_edge(&path, focus, festival, "held at", false).unwrap();
    set_node_dates(&path, festival, Some(day(1, 1, 1)), Some(day(1, 1, 3))).unwrap();
    set_node_repeat(
        &path,
        festival,
        Some(Repeat {
            every_years: 7,
            until: None,
        }),
    )
    .unwrap();

    for year in [39997, 39998, 39999, 40000, 40001, 40006] {
        for month in [1, 6] {
            let when = at(year, month, 2);
            let shown = reach(&path, focus, 1, as_of(when)).contains(&festival);
            assert_eq!(
                shown,
                january_period_covers_reference(1, 7, when),
                "the festival on {year}-{month}-2"
            );
        }
    }
    assert!(
        reach(&path, focus, 1, as_of(at(39999, 1, 2))).contains(&festival),
        "39999 is on the step of seven from year 1"
    );
    assert!(
        !reach(&path, focus, 1, as_of(at(40000, 1, 2))).contains(&festival),
        "40000 is not on the step, so nothing covers it"
    );
}
