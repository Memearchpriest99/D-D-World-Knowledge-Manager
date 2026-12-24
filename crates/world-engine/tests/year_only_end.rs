//! A Period that ends on a year-only date ends on the last day of the calendar's last month, whatever the number of
//! months (ADR 0026). Every test drives the public engine API against a real temporary World.
mod support;

use support::label_id;
use tempfile::tempdir;
use world_engine::{
    create_node, create_world, repeat_occurrences, save_calendar, set_node_dates, set_node_labels,
    set_node_repeat, CalendarDate, CalendarInput, DateEntry, DatePrecision, MonthInput, Occurrence,
    Repeat,
};

/// A calendar of `months` months, each `days` days long, with no weekdays and no leap rule.
fn calendar_of(months: u32, days: u32) -> CalendarInput {
    CalendarInput {
        months: (1..=months)
            .map(|number| MonthInput {
                name: format!("Month {number}"),
                days,
                outside_week: false,
            })
            .collect(),
        weekdays: Vec::new(),
        days_per_week: 7,
        leap: None,
        present: CalendarDate {
            year: 1,
            month: 1,
            day: 1,
        },
    }
}

/// A World with the given calendar and one Period Node, returned with the World's folder and the Node's id.
fn world_with_period(calendar: CalendarInput) -> (tempfile::TempDir, std::path::PathBuf, i64) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    save_calendar(&path, calendar).unwrap();
    let id = create_node(&path, "The Long War").unwrap().id;
    let period = label_id(&path, "Period");
    set_node_labels(&path, id, &[period]).unwrap();
    (dir, path, id)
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

fn year_only(year: i64) -> DateEntry {
    DateEntry::Exact {
        year: Some(year),
        month: None,
        day: None,
        precision: DatePrecision::Year,
        about: false,
    }
}

fn date(year: i64, month: u32, day: u32) -> CalendarDate {
    CalendarDate { year, month, day }
}

#[test]
fn a_year_only_end_accepts_a_start_in_month_thirteen_of_a_thirteen_month_calendar() {
    let (_dir, path, id) = world_with_period(calendar_of(13, 28));

    let stored = set_node_dates(&path, id, Some(day(1000, 13, 1)), Some(year_only(1000)));

    assert!(
        stored.is_ok(),
        "a Period from month 13 to the year 1000 is valid, got {stored:?}"
    );
}

#[test]
fn a_repeating_period_with_a_year_only_end_spans_to_the_last_day_of_a_thirteen_month_calendar() {
    let (_dir, path, id) = world_with_period(calendar_of(13, 28));
    set_node_dates(&path, id, Some(day(1000, 13, 1)), Some(year_only(1000))).unwrap();
    set_node_repeat(
        &path,
        id,
        Some(Repeat {
            every_years: 1,
            until: None,
        }),
    )
    .unwrap();

    let found = repeat_occurrences(&path, id, date(1000, 13, 1), date(1000, 13, 28)).unwrap();

    assert_eq!(
        found,
        vec![Occurrence {
            start: date(1000, 13, 1),
            end: Some(date(1000, 13, 28)),
        }]
    );
}

#[test]
fn a_repeating_period_with_a_year_only_end_spans_to_the_last_day_of_a_ten_month_calendar() {
    let (_dir, path, id) = world_with_period(calendar_of(10, 30));
    set_node_dates(&path, id, Some(day(1000, 3, 1)), Some(year_only(1000))).unwrap();
    set_node_repeat(
        &path,
        id,
        Some(Repeat {
            every_years: 1,
            until: None,
        }),
    )
    .unwrap();

    let found = repeat_occurrences(&path, id, date(1000, 3, 1), date(1000, 10, 30)).unwrap();

    assert_eq!(
        found,
        vec![Occurrence {
            start: date(1000, 3, 1),
            end: Some(date(1000, 10, 30)),
        }]
    );
}
