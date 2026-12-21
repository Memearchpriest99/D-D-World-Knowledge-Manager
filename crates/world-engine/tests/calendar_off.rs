//! Turning the calendar off is always allowed and keeps every stored Era, date, repeat, Edge date and rename; turning it
//! on again restores the same calendar and data (ADR 0026, ticket 15). Writes that need a calendar are refused while it
//! is off. Every test drives the public engine API against a real temporary World.
mod support;

use support::{label_id, label_node, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{
    add_calendar_rename, calendar_is_off, checkpoint_on_open, create_edge, create_node,
    create_world, edge_dates, list_calendar_renames, list_checkpoints, list_eras, node_dates,
    read_calendar, restore_checkpoint, save_calendar, save_eras, set_edge_dates, set_node_dates,
    set_node_repeat, timeline_summary, turn_off_calendar, turn_on_calendar, undo, CalendarDate,
    CalendarInput, DateEntry, DatePrecision, EngineError, EraInput, EraStart, MonthInput,
    NotationKind, RenameInput, RenameKind, Repeat, RestoreChats,
};

fn new_world() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    (dir, path)
}

fn date(year: i64, month: u32, day: u32) -> CalendarDate {
    CalendarDate { year, month, day }
}

fn month(name: &str, days: u32) -> MonthInput {
    MonthInput {
        name: name.to_string(),
        days,
        outside_week: false,
    }
}

/// Two 10-day months, Frost and Thaw, in a 7-day week, with no leap rule.
fn small() -> CalendarInput {
    CalendarInput {
        months: vec![month("Frost", 10), month("Thaw", 10)],
        weekdays: vec![],
        days_per_week: 7,
        leap: None,
        present: date(1, 1, 1),
    }
}

fn exact(year: i64, month: u32, day: u32) -> DateEntry {
    DateEntry::Exact {
        year: Some(year),
        month: Some(month),
        day: Some(day),
        precision: DatePrecision::Day,
        about: false,
    }
}

/// A calendar with every kind of dated data: two Eras (the second starting on day 1 of Thaw, year 1), an Event
/// dated on Thaw 2 that repeats yearly, a second Node joined to it by a dated Edge, and a dated month rename.
/// Returns the World, the path, the Event node id and the Edge id.
fn world_with_everything() -> (tempfile::TempDir, std::path::PathBuf, i64, i64) {
    let (dir, path) = new_world();
    save_calendar(&path, small()).unwrap();
    save_eras(
        &path,
        vec![
            EraInput {
                name: "Dawn".into(),
                start: None,
                epoch: None,
                primary: NotationKind::After,
                hook: None,
                secret: false,
                dm_secret: None,
            },
            EraInput {
                name: "Thaw Age".into(),
                start: Some(EraStart {
                    year: 1,
                    month: Some(2),
                    day: Some(1),
                }),
                epoch: None,
                primary: NotationKind::After,
                hook: None,
                secret: false,
                dm_secret: None,
            },
        ],
    )
    .unwrap();
    let event = create_node(&path, "The Thaw Festival").unwrap().id;
    label_node(&path, event, label_id(&path, "Event"));
    set_node_dates(&path, event, Some(exact(1, 2, 2)), None).unwrap();
    set_node_repeat(
        &path,
        event,
        Some(Repeat {
            every_years: 1,
            until: None,
        }),
    )
    .unwrap();
    let other = create_node(&path, "Harasia").unwrap().id;
    let edge = create_edge(&path, event, other, "founded", false)
        .unwrap()
        .id;
    set_edge_dates(&path, edge, Some(exact(1, 1, 3)), None).unwrap();
    add_calendar_rename(
        &path,
        RenameInput {
            kind: RenameKind::Month,
            number: 2,
            name: "Sprout".into(),
            effective: date(1, 1, 1),
            note: None,
        },
    )
    .unwrap();
    (dir, path, event, edge)
}

// ---- turning off keeps everything ---------------------------------------------------------------

#[test]
fn turning_the_calendar_off_succeeds_and_changes_no_stored_data() {
    let (_dir, path, event, edge) = world_with_everything();
    let eras = list_eras(&path).unwrap();
    let renames = list_calendar_renames(&path).unwrap();
    let repeat = node_dates(&path, event).unwrap().repeat;

    turn_off_calendar(&path).unwrap();

    assert!(read_calendar(&path).unwrap().is_none());
    assert!(calendar_is_off(&path).unwrap());
    assert_eq!(list_eras(&path).unwrap(), eras);
    assert_eq!(list_calendar_renames(&path).unwrap(), renames);
    // The dates are hidden while the calendar is off: the Node reads as undated, but its stored repeat is kept.
    let hidden = node_dates(&path, event).unwrap();
    assert!(hidden.start.is_none());
    assert_eq!(hidden.repeat, repeat);
    assert!(edge_dates(&path, edge).unwrap().since.is_none());
}

#[test]
fn turning_the_calendar_off_is_allowed_with_dates_present() {
    let (_dir, path, _event, _edge) = world_with_everything();

    assert!(turn_off_calendar(&path).is_ok());
}

#[test]
fn a_world_that_has_never_had_a_calendar_is_not_off() {
    let (_dir, path) = new_world();

    assert!(!calendar_is_off(&path).unwrap());
}

// ---- turning on again restores the same data --------------------------------------------------------

#[test]
fn turning_the_calendar_back_on_returns_the_same_calendar_and_data() {
    let (_dir, path, event, edge) = world_with_everything();
    let calendar = read_calendar(&path).unwrap();
    let eras = list_eras(&path).unwrap();
    let event_dates = node_dates(&path, event).unwrap();
    let edge_dates_before = edge_dates(&path, edge).unwrap();
    turn_off_calendar(&path).unwrap();

    let restored = turn_on_calendar(&path).unwrap();

    assert_eq!(Some(restored.clone()), calendar);
    assert_eq!(read_calendar(&path).unwrap(), calendar);
    assert!(!calendar_is_off(&path).unwrap());
    assert_eq!(list_eras(&path).unwrap(), eras);
    assert_eq!(node_dates(&path, event).unwrap(), event_dates);
    assert_eq!(edge_dates(&path, edge).unwrap(), edge_dates_before);
}

#[test]
fn turning_on_a_calendar_that_was_never_set_is_refused() {
    let (_dir, path) = new_world();

    let error = turn_on_calendar(&path).unwrap_err();

    assert!(
        matches!(error, EngineError::InvalidCalendar(_)),
        "got {error:?}"
    );
    assert!(read_calendar(&path).unwrap().is_none());
}

#[test]
fn turning_on_a_calendar_that_is_already_on_changes_nothing() {
    let (_dir, path, _event, _edge) = world_with_everything();
    let calendar = read_calendar(&path).unwrap();

    turn_on_calendar(&path).unwrap();

    assert_eq!(read_calendar(&path).unwrap(), calendar);
}

#[test]
fn the_assistant_timeline_summary_is_absent_while_the_calendar_is_off_and_back_when_on() {
    let (_dir, path, _event, _edge) = world_with_everything();
    assert!(!timeline_summary(&path, true, 400).unwrap().text.is_empty());

    turn_off_calendar(&path).unwrap();
    assert!(timeline_summary(&path, true, 400).unwrap().text.is_empty());

    turn_on_calendar(&path).unwrap();
    assert!(!timeline_summary(&path, true, 400).unwrap().text.is_empty());
}

// ---- writes that need a calendar are refused while it is off ----------------------------------------

#[test]
fn dating_a_node_is_refused_while_the_calendar_is_off() {
    let (_dir, path, _event, _edge) = world_with_everything();
    turn_off_calendar(&path).unwrap();
    let other = create_node(&path, "Sapphire Empire").unwrap().id;

    assert!(set_node_dates(&path, other, Some(exact(1, 1, 1)), None).is_err());
}

#[test]
fn a_repeat_and_an_edge_date_are_refused_while_the_calendar_is_off() {
    let (_dir, path, event, edge) = world_with_everything();
    turn_off_calendar(&path).unwrap();

    assert!(set_node_repeat(&path, event, None).is_err());
    assert!(set_edge_dates(&path, edge, None, None).is_err());
}

// ---- undo and Checkpoints ----------------------------------------------------------------------------

#[test]
fn undo_of_turning_the_calendar_off_brings_the_calendar_back() {
    let (_dir, path, _event, _edge) = world_with_everything();
    let calendar = read_calendar(&path).unwrap();
    turn_off_calendar(&path).unwrap();

    undo(&path).unwrap();

    assert_eq!(read_calendar(&path).unwrap(), calendar);
    assert!(!calendar_is_off(&path).unwrap());
}

#[test]
fn undo_of_turning_the_calendar_on_turns_it_off_again() {
    let (_dir, path, _event, _edge) = world_with_everything();
    turn_off_calendar(&path).unwrap();
    turn_on_calendar(&path).unwrap();

    undo(&path).unwrap();

    assert!(calendar_is_off(&path).unwrap());
}

#[test]
fn a_checkpoint_taken_while_off_restores_the_calendar_off_with_its_data() {
    use_temp_checkpoints();
    let (_dir, path, event, _edge) = world_with_everything();
    turn_off_calendar(&path).unwrap();
    let event_dates = node_dates(&path, event).unwrap();
    checkpoint_on_open(&path);
    let id = list_checkpoints(&path).unwrap()[0].id.clone();
    turn_on_calendar(&path).unwrap();

    restore_checkpoint(&path, &id, RestoreChats::KeepCurrent).unwrap();

    assert!(calendar_is_off(&path).unwrap());
    assert_eq!(node_dates(&path, event).unwrap(), event_dates);
}
