//! Eras and Epochs (ADR 0026, ticket 02): the Era list, derivation of an Era from a date, deletion handover,
//! notations, year zero and negative years. Every test drives the public engine API against a real temporary World.
mod support;

use support::use_temp_checkpoints;
use tempfile::tempdir;
use world_engine::{
    checkpoint_on_open, create_world, delete_era, era_of, list_checkpoints, list_eras,
    notations_for_date, restore_checkpoint, save_calendar, save_eras, undo, CalendarDate,
    CalendarInput, EpochInput, EraInput, EraStart, MonthInput, NotationKind, RestoreChats,
};

fn new_world() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    (dir, path)
}

/// Two 10-day months in a 7-day week: enough room for boundaries and a present date.
fn small_calendar() -> CalendarInput {
    CalendarInput {
        months: vec![
            MonthInput {
                name: "Frost".to_string(),
                days: 10,
                outside_week: false,
            },
            MonthInput {
                name: "Thaw".to_string(),
                days: 10,
                outside_week: false,
            },
        ],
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

fn world_with_calendar() -> (tempfile::TempDir, std::path::PathBuf) {
    let (dir, path) = new_world();
    save_calendar(&path, small_calendar()).unwrap();
    (dir, path)
}

fn open_era(name: &str) -> EraInput {
    EraInput {
        name: name.to_string(),
        start: None,
        epoch: None,
        primary: world_engine::NotationKind::After,
        hook: None,
        secret: false,
        dm_secret: None,
    }
}

fn date(year: i64, month: u32, day: u32) -> CalendarDate {
    CalendarDate { year, month, day }
}

#[test]
fn a_single_open_era_holds_every_date() {
    let (_dir, path) = world_with_calendar();

    save_eras(&path, vec![open_era("Age of Ash")]).unwrap();

    let era = era_of(&path, date(1, 1, 1))
        .unwrap()
        .expect("one Era covers every date");
    assert_eq!(era.name, "Age of Ash");
    assert_eq!(era.position, 1);
    assert_eq!(list_eras(&path).unwrap().len(), 1);
}

fn refused(result: Result<Vec<world_engine::Era>, world_engine::EngineError>) -> String {
    match result {
        Err(world_engine::EngineError::InvalidEra(reason)) => reason,
        Err(other) => panic!("expected InvalidEra, got {other:?}"),
        Ok(_) => panic!("expected the Eras to be refused"),
    }
}

#[test]
fn the_first_era_is_open_at_the_start_so_it_takes_no_start_date() {
    let (_dir, path) = world_with_calendar();
    let first = EraInput {
        start: Some(EraStart {
            year: 1,
            month: None,
            day: None,
        }),
        ..open_era("Age of Ash")
    };

    let reason = refused(save_eras(&path, vec![first]));

    assert!(reason.contains("first Era"), "reason was: {reason}");
    assert!(list_eras(&path).unwrap().is_empty());
}

fn starting(name: &str, year: i64) -> EraInput {
    EraInput {
        start: Some(EraStart {
            year,
            month: None,
            day: None,
        }),
        ..open_era(name)
    }
}

#[test]
fn each_era_must_start_after_the_one_before_it() {
    let (_dir, path) = world_with_calendar();
    let eras = vec![
        open_era("Age of Ash"),
        starting("Reign of Iron", 100),
        starting("Long Quiet", 100),
    ];

    let reason = refused(save_eras(&path, eras));

    assert!(reason.contains("Long Quiet"), "reason was: {reason}");
    assert!(list_eras(&path).unwrap().is_empty());
}

#[test]
fn a_boundary_given_only_as_a_year_starts_on_that_years_first_day() {
    let (_dir, path) = world_with_calendar();
    save_eras(
        &path,
        vec![open_era("Age of Ash"), starting("Reign of Iron", 5)],
    )
    .unwrap();

    let last_day_before = era_of(&path, date(4, 2, 10)).unwrap().unwrap();
    let first_day_of = era_of(&path, date(5, 1, 1)).unwrap().unwrap();

    assert_eq!(last_day_before.name, "Age of Ash");
    assert_eq!(first_day_of.name, "Reign of Iron");
    assert_eq!(first_day_of.start, Some(date(5, 1, 1)));
}

#[test]
fn a_boundary_must_be_a_day_the_calendar_has() {
    let (_dir, path) = world_with_calendar();
    let no_such_month = EraInput {
        start: Some(EraStart {
            year: 5,
            month: Some(3),
            day: Some(1),
        }),
        ..open_era("Reign of Iron")
    };
    let no_such_day = EraInput {
        start: Some(EraStart {
            year: 5,
            month: Some(2),
            day: Some(11),
        }),
        ..open_era("Reign of Iron")
    };

    let month_reason = refused(save_eras(
        &path,
        vec![open_era("Age of Ash"), no_such_month],
    ));
    let day_reason = refused(save_eras(&path, vec![open_era("Age of Ash"), no_such_day]));

    assert!(
        month_reason.contains("month 3"),
        "reason was: {month_reason}"
    );
    assert!(day_reason.contains("11"), "reason was: {day_reason}");
    assert!(list_eras(&path).unwrap().is_empty());
}

#[test]
fn deleting_a_middle_era_hands_its_span_to_the_era_before_it() {
    let (_dir, path) = world_with_calendar();
    save_eras(
        &path,
        vec![
            open_era("Age of Ash"),
            starting("Reign of Iron", 5),
            starting("Long Quiet", 8),
        ],
    )
    .unwrap();

    let left = delete_era(&path, 2).unwrap();

    let names: Vec<&str> = left.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Age of Ash", "Long Quiet"]);
    assert_eq!(left[1].position, 2);
    assert_eq!(
        era_of(&path, date(6, 1, 1)).unwrap().unwrap().name,
        "Age of Ash"
    );
    assert_eq!(
        era_of(&path, date(8, 1, 1)).unwrap().unwrap().name,
        "Long Quiet"
    );
}

#[test]
fn deleting_the_first_era_makes_the_next_one_open_at_the_start() {
    let (_dir, path) = world_with_calendar();
    save_eras(
        &path,
        vec![open_era("Age of Ash"), starting("Reign of Iron", 5)],
    )
    .unwrap();

    let left = delete_era(&path, 1).unwrap();

    assert_eq!(left.len(), 1);
    assert_eq!(left[0].name, "Reign of Iron");
    assert_eq!(left[0].position, 1);
    assert_eq!(left[0].start, None);
    assert_eq!(
        era_of(&path, date(-3, 1, 1)).unwrap().unwrap().name,
        "Reign of Iron"
    );
}

#[test]
fn the_last_era_cannot_be_deleted_because_every_date_needs_one() {
    let (_dir, path) = world_with_calendar();
    save_eras(&path, vec![open_era("Age of Ash")]).unwrap();

    let err = delete_era(&path, 1).unwrap_err();

    match err {
        world_engine::EngineError::InvalidEra(reason) => {
            assert!(reason.contains("last Era"), "reason was: {reason}")
        }
        other => panic!("expected InvalidEra, got {other:?}"),
    }
    assert_eq!(list_eras(&path).unwrap().len(), 1);
}

fn epoch(year_zero: bool) -> Option<EpochInput> {
    Some(EpochInput {
        before_label: None,
        after_label: None,
        year_zero,
    })
}

/// Age of Ash (open), then Reign of Iron from year 1 and Long Quiet from year 1000, each starting on an Epoch.
fn two_epochs() -> Vec<EraInput> {
    vec![
        open_era("Age of Ash"),
        EraInput {
            epoch: epoch(false),
            ..starting("Reign of Iron", 1)
        },
        EraInput {
            epoch: epoch(false),
            ..starting("Long Quiet", 1000)
        },
    ]
}

#[test]
fn an_era_between_two_epochs_shows_both_notations_with_the_primary_first() {
    let (_dir, path) = world_with_calendar();
    save_eras(&path, two_epochs()).unwrap();

    let after_leads = notations_for_date(&path, date(12, 5, 1)).unwrap();
    let texts: Vec<&str> = after_leads.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["12 AE1", "988 BE2"]);

    let mut eras = two_epochs();
    eras[1].primary = NotationKind::Before;
    save_eras(&path, eras).unwrap();
    let before_leads = notations_for_date(&path, date(12, 5, 1)).unwrap();
    let texts: Vec<&str> = before_leads.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["988 BE2", "12 AE1"]);
}

#[test]
fn the_first_era_shows_only_the_notation_counted_back_from_the_next_epoch() {
    let (_dir, path) = world_with_calendar();
    save_eras(&path, two_epochs()).unwrap();

    let texts: Vec<String> = notations_for_date(&path, date(-3, 1, 1))
        .unwrap()
        .into_iter()
        .map(|n| n.text)
        .collect();

    assert_eq!(texts, ["4 BE1"]);
}

#[test]
fn the_last_era_shows_only_the_notation_counted_after_its_epoch() {
    let (_dir, path) = world_with_calendar();
    save_eras(&path, two_epochs()).unwrap();

    let texts: Vec<String> = notations_for_date(&path, date(1500, 3, 2))
        .unwrap()
        .into_iter()
        .map(|n| n.text)
        .collect();

    assert_eq!(texts, ["501 AE2"]);
}

#[test]
fn year_zero_is_off_by_default_and_on_per_epoch() {
    let (_dir, path) = world_with_calendar();
    save_eras(&path, two_epochs()).unwrap();
    let without = notations_for_date(&path, date(1, 6, 1)).unwrap();
    assert_eq!(without[0].text, "1 AE1");

    let mut eras = two_epochs();
    eras[1].epoch = epoch(true);
    save_eras(&path, eras).unwrap();
    let with = notations_for_date(&path, date(1, 6, 1)).unwrap();
    assert_eq!(with[0].text, "0 AE1");
    assert_eq!(
        notations_for_date(&path, date(2, 6, 1)).unwrap()[0].text,
        "1 AE1"
    );
}

#[test]
fn years_before_the_first_boundary_may_be_negative() {
    let (_dir, path) = world_with_calendar();
    save_eras(&path, two_epochs()).unwrap();

    let era = era_of(&path, date(-300, 1, 1)).unwrap().unwrap();
    let notations = notations_for_date(&path, date(-300, 1, 1)).unwrap();

    assert_eq!(era.name, "Age of Ash");
    assert_eq!(notations[0].text, "301 BE1");
}

#[test]
fn an_epoch_label_left_blank_is_refused() {
    let (_dir, path) = world_with_calendar();
    let mut eras = two_epochs();
    eras[1].epoch = Some(EpochInput {
        before_label: Some("   ".to_string()),
        after_label: None,
        year_zero: false,
    });

    let reason = refused(save_eras(&path, eras));

    assert!(reason.contains("label"), "reason was: {reason}");
    assert!(list_eras(&path).unwrap().is_empty());
}

#[test]
fn the_first_era_cannot_be_an_epoch_because_it_has_no_boundary() {
    let (_dir, path) = world_with_calendar();
    let mut eras = two_epochs();
    eras[0].epoch = epoch(false);

    let reason = refused(save_eras(&path, eras));

    assert!(reason.contains("first Era"), "reason was: {reason}");
    assert!(list_eras(&path).unwrap().is_empty());
}

#[test]
fn undo_takes_a_saved_era_list_back_to_the_one_before() {
    let (_dir, path) = world_with_calendar();
    save_eras(&path, vec![open_era("Age of Ash")]).unwrap();
    save_eras(&path, two_epochs()).unwrap();

    undo(&path).unwrap();

    let names: Vec<String> = list_eras(&path)
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["Age of Ash"]);
}

#[test]
fn a_checkpoint_restore_brings_back_the_eras_it_held() {
    use_temp_checkpoints();
    let (_dir, path) = world_with_calendar();
    let kept = save_eras(&path, two_epochs()).unwrap();
    checkpoint_on_open(&path);
    let id = list_checkpoints(&path).unwrap()[0].id.clone();
    save_eras(&path, vec![open_era("Something Else")]).unwrap();

    restore_checkpoint(&path, &id, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(list_eras(&path).unwrap(), kept);
}

#[test]
fn dated_eras_need_a_calendar_to_be_dated_on() {
    let (_dir, path) = new_world();

    let reason = refused(save_eras(
        &path,
        vec![open_era("Age of Ash"), starting("Reign of Iron", 5)],
    ));

    assert!(reason.contains("calendar"), "reason was: {reason}");
}
