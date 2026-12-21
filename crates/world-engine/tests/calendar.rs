//! The World calendar (ADR 0026, ticket 01): presets, validation of months, week and leap rule, the present
//! date, undo and Checkpoint restore. Every test drives the public engine API against a real temporary World.
mod support;

use support::{frozen_world, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{
    calendar_preset, checkpoint_on_open, create_node, create_world, list_checkpoints, list_nodes,
    open_world, read_calendar, restore_checkpoint, save_calendar, turn_off_calendar, undo,
    CalendarDate, CalendarInput, CalendarPreset, EngineError, LeapRule, MonthInput, RestoreChats,
};

fn new_world() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    (dir, path)
}

fn month(name: &str, days: u32) -> MonthInput {
    MonthInput {
        name: name.to_string(),
        days,
        outside_week: false,
    }
}

/// A valid small calendar to edit from: two 10-day months, a 7-day week, no leap rule, present date 1/1/1.
fn small() -> CalendarInput {
    CalendarInput {
        months: vec![month("Frost", 10), month("Thaw", 10)],
        weekdays: vec![],
        days_per_week: 7,
        leap: None,
        present: CalendarDate {
            year: 1,
            month: 1,
            day: 1,
        },
    }
}

fn refused(result: Result<world_engine::Calendar, EngineError>) -> String {
    match result {
        Err(EngineError::InvalidCalendar(reason)) => reason,
        Err(other) => panic!("expected InvalidCalendar, got {other:?}"),
        Ok(_) => panic!("expected the calendar to be refused"),
    }
}

// ---- presets -------------------------------------------------------------------------------------

#[test]
fn a_new_world_has_no_calendar() {
    let (_dir, path) = new_world();

    assert!(read_calendar(&path).unwrap().is_none());
}

#[test]
fn the_earth_style_preset_saves_twelve_named_months_and_a_leap_day_in_february() {
    let (_dir, path) = new_world();

    let saved = save_calendar(&path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();

    let names: Vec<&str> = saved.months.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December"
        ]
    );
    let lengths: Vec<u32> = saved.months.iter().map(|m| m.days).collect();
    assert_eq!(lengths, [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]);
    assert_eq!(
        saved.leap,
        Some(LeapRule {
            every: 4,
            month: 2,
            days: 1
        })
    );
    assert_eq!(saved.days_per_week, 7);
    assert_eq!(read_calendar(&path).unwrap(), Some(saved));
}

#[test]
fn the_simple_preset_is_twelve_months_of_thirty_days_in_a_six_day_week() {
    let (_dir, path) = new_world();

    let saved = save_calendar(&path, calendar_preset(CalendarPreset::Simple12x30)).unwrap();

    assert_eq!(saved.months.len(), 12);
    assert!(saved.months.iter().all(|m| m.days == 30));
    assert_eq!(saved.days_per_week, 6);
    assert!(saved.leap.is_none());
}

#[test]
fn the_blank_preset_is_one_month_and_saves() {
    let (_dir, path) = new_world();

    let saved = save_calendar(&path, calendar_preset(CalendarPreset::Blank)).unwrap();

    assert_eq!(saved.months.len(), 1);
    assert!(saved.leap.is_none());
}

#[test]
fn turning_the_calendar_off_removes_it_and_the_world_has_no_calendar_again() {
    let (_dir, path) = new_world();
    save_calendar(&path, small()).unwrap();

    turn_off_calendar(&path).unwrap();

    assert!(read_calendar(&path).unwrap().is_none());
}

// ---- months, weeks and the derived weeks -----------------------------------------------------------

#[test]
fn a_month_can_end_mid_week_and_its_weeks_are_derived() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        months: vec![month("Short", 10), month("Festival", 1)],
        ..small()
    };

    let saved = save_calendar(&path, input).unwrap();

    // Ten days in a seven-day week: one week and three days, no error.
    assert_eq!(saved.months[0].weeks, 1);
    assert_eq!(saved.months[0].leftover_days, 3);
    // A one-day festival month: no full week, one day left over.
    assert_eq!(saved.months[1].weeks, 0);
    assert_eq!(saved.months[1].leftover_days, 1);
}

#[test]
fn a_one_day_month_flagged_outside_the_week_is_kept() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        months: vec![
            month("Frost", 10),
            MonthInput {
                name: "Midwinter".to_string(),
                days: 1,
                outside_week: true,
            },
        ],
        ..small()
    };

    let saved = save_calendar(&path, input).unwrap();

    assert!(saved.months[1].outside_week);
    assert!(!saved.months[0].outside_week);
}

#[test]
fn a_renamed_month_with_the_same_length_is_saved_without_error() {
    let (_dir, path) = new_world();
    save_calendar(&path, small()).unwrap();
    let renamed = CalendarInput {
        months: vec![month("Hoarfrost", 10), month("Thaw", 10)],
        ..small()
    };

    let saved = save_calendar(&path, renamed).unwrap();

    assert_eq!(saved.months[0].name, "Hoarfrost");
}

#[test]
fn a_calendar_with_weekday_names_keeps_them_in_order() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        days_per_week: 3,
        weekdays: vec!["Ash".into(), "Bone".into(), "Cinder".into()],
        ..small()
    };

    let saved = save_calendar(&path, input).unwrap();

    assert_eq!(saved.weekdays, ["Ash", "Bone", "Cinder"]);
}

// ---- validation: a refused calendar changes nothing ------------------------------------------------

#[test]
fn a_month_with_no_days_is_refused() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        months: vec![month("Frost", 0)],
        ..small()
    };

    let reason = refused(save_calendar(&path, input));

    assert!(
        reason.contains("Frost"),
        "the reason names the month: {reason}"
    );
}

#[test]
fn a_calendar_with_no_months_is_refused() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        months: vec![],
        ..small()
    };

    refused(save_calendar(&path, input));
}

#[test]
fn two_months_with_the_same_name_ignoring_case_are_refused() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        months: vec![month("Frost", 10), month("frost", 10)],
        ..small()
    };

    refused(save_calendar(&path, input));
}

#[test]
fn a_week_of_no_days_is_refused() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        days_per_week: 0,
        ..small()
    };

    refused(save_calendar(&path, input));
}

#[test]
fn weekday_names_must_be_one_per_day_of_the_week() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        days_per_week: 3,
        weekdays: vec!["Ash".into(), "Bone".into()],
        ..small()
    };

    refused(save_calendar(&path, input));
}

#[test]
fn a_leap_rule_must_name_a_month_of_the_calendar() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        leap: Some(LeapRule {
            every: 4,
            month: 3,
            days: 1,
        }),
        ..small()
    };

    refused(save_calendar(&path, input));
}

#[test]
fn a_leap_rule_needs_a_positive_interval_and_extra_days() {
    let (_dir, path) = new_world();
    let no_interval = CalendarInput {
        leap: Some(LeapRule {
            every: 0,
            month: 1,
            days: 1,
        }),
        ..small()
    };
    let no_days = CalendarInput {
        leap: Some(LeapRule {
            every: 4,
            month: 1,
            days: 0,
        }),
        ..small()
    };

    refused(save_calendar(&path, no_interval));
    refused(save_calendar(&path, no_days));
}

#[test]
fn a_refused_calendar_leaves_the_saved_one_unchanged() {
    let (_dir, path) = new_world();
    let before = save_calendar(&path, calendar_preset(CalendarPreset::Simple12x30)).unwrap();

    refused(save_calendar(
        &path,
        CalendarInput {
            months: vec![],
            ..small()
        },
    ));

    assert_eq!(read_calendar(&path).unwrap(), Some(before));
}

// ---- the present date -------------------------------------------------------------------------

#[test]
fn the_present_date_is_set_by_hand_and_may_be_before_year_one() {
    let (_dir, path) = new_world();
    let input = CalendarInput {
        present: CalendarDate {
            year: -3,
            month: 2,
            day: 7,
        },
        ..small()
    };

    let saved = save_calendar(&path, input).unwrap();

    assert_eq!(
        saved.present,
        CalendarDate {
            year: -3,
            month: 2,
            day: 7
        }
    );
}

#[test]
fn a_present_date_outside_the_calendar_is_refused() {
    let (_dir, path) = new_world();
    let no_such_month = CalendarInput {
        present: CalendarDate {
            year: 1,
            month: 3,
            day: 1,
        },
        ..small()
    };
    let past_month_end = CalendarInput {
        present: CalendarDate {
            year: 1,
            month: 1,
            day: 11,
        },
        ..small()
    };

    refused(save_calendar(&path, no_such_month));
    refused(save_calendar(&path, past_month_end));
}

#[test]
fn the_leap_day_is_a_valid_present_date_only_in_a_leap_year() {
    let (_dir, path) = new_world();
    let feb = |year: i64| CalendarInput {
        months: vec![month("January", 31), month("February", 28)],
        leap: Some(LeapRule {
            every: 4,
            month: 2,
            days: 1,
        }),
        present: CalendarDate {
            year,
            month: 2,
            day: 29,
        },
        ..small()
    };

    // Leap years are the years divisible by the interval (year 8 here), so 29 February only exists in year 8.
    assert!(save_calendar(&path, feb(8)).is_ok());
    refused(save_calendar(&path, feb(9)));
}

// ---- undo and Checkpoint restore ------------------------------------------------------------------

#[test]
fn undo_takes_a_saved_calendar_back_to_the_one_before() {
    let (_dir, path) = new_world();
    let first = save_calendar(&path, small()).unwrap();
    save_calendar(&path, calendar_preset(CalendarPreset::Simple12x30)).unwrap();

    undo(&path).unwrap();
    assert_eq!(read_calendar(&path).unwrap(), Some(first));
    undo(&path).unwrap();
    assert!(read_calendar(&path).unwrap().is_none());
}

#[test]
fn turning_the_calendar_off_can_be_undone() {
    let (_dir, path) = new_world();
    save_calendar(&path, small()).unwrap();
    turn_off_calendar(&path).unwrap();

    undo(&path).unwrap();

    assert!(read_calendar(&path).unwrap().is_some());
}

#[test]
fn a_checkpoint_restore_brings_back_the_calendar_it_held() {
    use_temp_checkpoints();
    let (_dir, path) = new_world();
    let kept = save_calendar(&path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    checkpoint_on_open(&path);
    let id = list_checkpoints(&path).unwrap()[0].id.clone();
    turn_off_calendar(&path).unwrap();
    assert!(read_calendar(&path).unwrap().is_none());

    restore_checkpoint(&path, &id, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(read_calendar(&path).unwrap(), Some(kept));
}

// ---- schema upgrade -----------------------------------------------------------------------------

#[test]
fn a_version_fourteen_world_upgrades_with_no_calendar_and_keeps_its_nodes() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 14);
    create_node(&path, "Harasia").unwrap();

    open_world(&path).unwrap();

    assert!(read_calendar(&path).unwrap().is_none());
    let titles: Vec<String> = list_nodes(&path)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();
    assert!(titles.contains(&"Harasia".to_string()));
}
