//! Repeating Events and Periods (ADR 0026, ticket 04). An Event or Period repeats every N years on its own month and
//! day, until an optional end date. Its own date is the first occurrence. Occurrences are computed on demand; a
//! day missing in a year (a leap day) is skipped.
mod support;

use support::use_temp_checkpoints;
use tempfile::tempdir;
use world_engine::{
    calendar_preset, create_node, create_world, list_dated, list_labels, repeat_occurrences,
    repeat_occurrences_in_range, save_calendar, set_node_dates, set_node_labels, set_node_repeat,
    CalendarDate, CalendarPreset, DateEntry, DatePrecision, DatedKind, Repeat,
};

/// Earth-style months (February gains a day in every fourth year). The present date is 1 January, year 1.
fn world_with_calendar() -> (tempfile::TempDir, std::path::PathBuf) {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    save_calendar(&path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    (dir, path)
}

fn label_id(path: &std::path::Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("no {name} Label"))
        .id
}

/// A Node carrying the built-in Label `name` and nothing else.
fn node_with_label(path: &std::path::Path, title: &str, name: &str) -> i64 {
    let id = create_node(path, title).unwrap().id;
    let label = label_id(path, name);
    set_node_labels(path, id, &[label]).unwrap();
    id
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

fn date(year: i64, month: u32, day: u32) -> CalendarDate {
    CalendarDate { year, month, day }
}

fn every(years: u32) -> Repeat {
    Repeat {
        every_years: years,
        until: None,
    }
}

#[test]
fn a_yearly_event_repeats_on_its_day_every_year_from_its_own_date() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Harvest Fair", "Event");
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();
    set_node_repeat(&path, id, Some(every(1))).unwrap();

    let found = repeat_occurrences(&path, id, date(1000, 1, 1), date(1002, 12, 31)).unwrap();

    let starts: Vec<CalendarDate> = found.iter().map(|o| o.start).collect();
    assert_eq!(
        starts,
        vec![date(1000, 3, 12), date(1001, 3, 12), date(1002, 3, 12)]
    );
    assert!(found.iter().all(|o| o.end.is_none()), "an Event has no end");
}

#[test]
fn a_repeat_every_n_years_skips_the_years_in_between() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Census", "Event");
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();
    set_node_repeat(&path, id, Some(every(3))).unwrap();

    let found = repeat_occurrences(&path, id, date(1000, 1, 1), date(1007, 12, 31)).unwrap();

    let starts: Vec<CalendarDate> = found.iter().map(|o| o.start).collect();
    assert_eq!(
        starts,
        vec![date(1000, 3, 12), date(1003, 3, 12), date(1006, 3, 12)]
    );
}

#[test]
fn a_repeat_stops_at_its_end_date_and_only_lists_days_in_the_window() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Abolished Fair", "Event");
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();
    set_node_repeat(
        &path,
        id,
        Some(Repeat {
            every_years: 1,
            until: Some(date(1002, 3, 12)),
        }),
    )
    .unwrap();

    let within = repeat_occurrences(&path, id, date(1000, 1, 1), date(1010, 12, 31)).unwrap();
    let later = repeat_occurrences(&path, id, date(1003, 1, 1), date(1010, 12, 31)).unwrap();

    let starts: Vec<CalendarDate> = within.iter().map(|o| o.start).collect();
    assert_eq!(
        starts,
        vec![date(1000, 3, 12), date(1001, 3, 12), date(1002, 3, 12)],
        "the end date is the last occurrence"
    );
    assert!(later.is_empty());
}

#[test]
fn a_six_day_period_repeats_with_its_length_across_a_year_boundary() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Winter Festival", "Period");
    set_node_dates(&path, id, Some(day(1000, 12, 29)), Some(day(1001, 1, 3))).unwrap();
    set_node_repeat(&path, id, Some(every(1))).unwrap();

    let found = repeat_occurrences(&path, id, date(1001, 1, 1), date(1001, 12, 31)).unwrap();

    assert_eq!(
        found.len(),
        2,
        "the first occurrence ends in 1001 and the second starts in 1001"
    );
    assert_eq!(found[0].start, date(1000, 12, 29));
    assert_eq!(found[0].end, Some(date(1001, 1, 3)));
    assert_eq!(found[1].start, date(1001, 12, 29));
    assert_eq!(
        found[1].end,
        Some(date(1002, 1, 3)),
        "six days, crossing the year"
    );
}

#[test]
fn a_leap_day_repeat_skips_the_years_without_february_29() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Leap Festival", "Event");
    set_node_dates(&path, id, Some(day(1000, 2, 29)), None).unwrap();
    set_node_repeat(&path, id, Some(every(1))).unwrap();

    let found = repeat_occurrences(&path, id, date(1000, 1, 1), date(1005, 12, 31)).unwrap();

    let starts: Vec<CalendarDate> = found.iter().map(|o| o.start).collect();
    assert_eq!(starts, vec![date(1000, 2, 29), date(1004, 2, 29)]);
}

#[test]
fn an_open_ended_period_cannot_repeat() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "The Long War", "Period");
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();

    let error = set_node_repeat(&path, id, Some(every(1))).unwrap_err();

    assert!(error.to_string().contains("no end"), "reason was: {error}");
    assert!(
        world_engine::node_dates(&path, id)
            .unwrap()
            .repeat
            .is_none(),
        "a refused repeat changes nothing"
    );
}

/// Earth-style month lengths with the leap rule of the fixture calendar: February gains a day in every fourth year.
fn days_in_month_reference(year: i64, month: u32) -> u32 {
    const LENGTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let base = LENGTHS[month as usize - 1];
    if month == 2 && year.rem_euclid(4) == 0 {
        base + 1
    } else {
        base
    }
}

/// A brute-force reference for the occurrences of a repeat: every year from the start's year on, one at a time, with
/// no jump. `end_after` is the end as (years after the start's year, month, day), or None for an Event. Returns the
/// occurrences in order that overlap `from` to `to`, as (start, end).
fn reference_occurrences(
    start: CalendarDate,
    every: i64,
    end_after: Option<(i64, u32, u32)>,
    from: CalendarDate,
    to: CalendarDate,
) -> Vec<(CalendarDate, Option<CalendarDate>)> {
    let mut found = Vec::new();
    let mut year = start.year;
    while year <= to.year {
        if start.day <= days_in_month_reference(year, start.month) {
            let begin = CalendarDate {
                year,
                month: start.month,
                day: start.day,
            };
            let end = end_after.map(|(years, month, day)| CalendarDate {
                year: year + years,
                month,
                day,
            });
            if begin <= to && end.unwrap_or(begin) >= from {
                found.push((begin, end));
            }
        }
        year += every;
    }
    found
}

fn as_pairs(found: &[world_engine::Occurrence]) -> Vec<(CalendarDate, Option<CalendarDate>)> {
    found.iter().map(|o| (o.start, o.end)).collect()
}

#[test]
fn a_far_target_finds_the_occurrences_a_reference_loop_finds() {
    let (_dir, path) = world_with_calendar();
    let event = node_with_label(&path, "Ancient Rite", "Event");
    set_node_dates(&path, event, Some(day(1, 1, 1)), None).unwrap();
    set_node_repeat(&path, event, Some(every(7))).unwrap();
    let (from, to) = (date(40000, 1, 1), date(40020, 12, 31));

    let found = repeat_occurrences(&path, event, from, to).unwrap();

    assert_eq!(
        as_pairs(&found),
        reference_occurrences(date(1, 1, 1), 7, None, from, to)
    );
    assert_eq!(
        found.len(),
        3,
        "years 40000, 40007 and 40014 are on the step of seven"
    );
}

#[test]
fn a_far_target_finds_the_period_that_began_the_year_before_and_crosses_into_the_target() {
    let (_dir, path) = world_with_calendar();
    let period = node_with_label(&path, "Midwinter", "Period");
    set_node_dates(&path, period, Some(day(1, 12, 30)), Some(day(2, 1, 2))).unwrap();
    set_node_repeat(&path, period, Some(every(1))).unwrap();
    let (from, to) = (date(40000, 1, 1), date(40000, 12, 31));

    let found = repeat_occurrences(&path, period, from, to).unwrap();

    assert_eq!(
        as_pairs(&found),
        reference_occurrences(date(1, 12, 30), 1, Some((1, 1, 2)), from, to),
    );
    assert_eq!(
        found.len(),
        2,
        "the one begun in 39999 ends on 2 January 40000, and the one begun in 40000 is in the year"
    );
}

#[test]
fn a_far_leap_day_repeat_finds_only_the_leap_years_a_reference_loop_finds() {
    let (_dir, path) = world_with_calendar();
    let festival = node_with_label(&path, "Leap Feast", "Event");
    set_node_dates(&path, festival, Some(day(4, 2, 29)), None).unwrap();
    set_node_repeat(&path, festival, Some(every(1))).unwrap();
    let (from, to) = (date(40000, 1, 1), date(40003, 12, 31));

    let found = repeat_occurrences(&path, festival, from, to).unwrap();

    assert_eq!(
        as_pairs(&found),
        reference_occurrences(date(4, 2, 29), 1, None, from, to)
    );
    assert_eq!(as_pairs(&found), vec![(date(40000, 2, 29), None)]);
}

#[test]
fn a_far_every_four_years_leap_day_repeat_matches_the_reference() {
    let (_dir, path) = world_with_calendar();
    let festival = node_with_label(&path, "Quadrennial Feast", "Event");
    set_node_dates(&path, festival, Some(day(4, 2, 29)), None).unwrap();
    set_node_repeat(&path, festival, Some(every(4))).unwrap();
    let (from, to) = (date(39990, 1, 1), date(40010, 12, 31));

    let found = repeat_occurrences(&path, festival, from, to).unwrap();

    assert_eq!(
        as_pairs(&found),
        reference_occurrences(date(4, 2, 29), 4, None, from, to)
    );
}

#[test]
fn the_bulk_read_gives_each_repeating_node_the_occurrences_of_its_single_read() {
    let (_dir, path) = world_with_calendar();
    let event = node_with_label(&path, "Ancient Rite", "Event");
    set_node_dates(&path, event, Some(day(1, 1, 1)), None).unwrap();
    set_node_repeat(&path, event, Some(every(7))).unwrap();
    let period = node_with_label(&path, "Midwinter", "Period");
    set_node_dates(&path, period, Some(day(1, 12, 30)), Some(day(2, 1, 2))).unwrap();
    set_node_repeat(&path, period, Some(every(1))).unwrap();
    let plain = node_with_label(&path, "Coronation", "Event");
    set_node_dates(&path, plain, Some(day(39995, 3, 3)), None).unwrap();
    let (from, to) = (date(39990, 1, 1), date(40010, 12, 31));

    let bulk = repeat_occurrences_in_range(&path, from, to).unwrap();

    let expected: Vec<(i64, Vec<world_engine::Occurrence>)> = [event, period]
        .into_iter()
        .map(|id| (id, repeat_occurrences(&path, id, from, to).unwrap()))
        .collect();
    let got: Vec<(i64, Vec<world_engine::Occurrence>)> = bulk
        .iter()
        .map(|n| (n.node_id, n.occurrences.clone()))
        .collect();
    assert_eq!(got, expected);
    assert!(
        bulk.iter().all(|n| n.node_id != plain),
        "a Node that does not repeat is not in the bulk answer"
    );
}

#[test]
fn list_dated_says_which_nodes_are_periods_and_which_repeat() {
    let (_dir, path) = world_with_calendar();
    let event = node_with_label(&path, "Harvest Fair", "Event");
    set_node_dates(&path, event, Some(day(1000, 3, 12)), None).unwrap();
    set_node_repeat(&path, event, Some(every(2))).unwrap();
    let period = node_with_label(&path, "The Long War", "Period");
    set_node_dates(&path, period, Some(day(1000, 4, 1)), Some(day(1001, 4, 1))).unwrap();

    let listed = list_dated(&path).unwrap();

    let fair = listed.iter().find(|n| n.node_id == event).unwrap();
    assert_eq!(fair.kind, DatedKind::Event);
    assert_eq!(fair.repeat, Some(every(2)));
    let war = listed.iter().find(|n| n.node_id == period).unwrap();
    assert_eq!(war.kind, DatedKind::Period);
    assert_eq!(war.repeat, None);
    assert!(war.end.is_some(), "a Period carries its end");
}
