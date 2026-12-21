//! Repeating Events and Periods (ADR 0026, ticket 04). An Event or Period repeats every N years on its own month and
//! day, until an optional end date. Its own date is the first occurrence. Occurrences are computed on demand; a
//! day missing in a year (a leap day) is skipped.
mod support;

use support::use_temp_checkpoints;
use tempfile::tempdir;
use world_engine::{
    calendar_preset, create_node, create_world, list_labels, repeat_occurrences, save_calendar,
    set_node_dates, set_node_labels, set_node_repeat, CalendarDate, CalendarPreset, DateEntry,
    DatePrecision, Repeat,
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
