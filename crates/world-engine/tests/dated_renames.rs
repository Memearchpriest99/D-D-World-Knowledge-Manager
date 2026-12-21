//! Dated month and weekday renames (ADR 0026, ticket 07). A date shows the name in force on that date; a stored
//! date keeps its month number; either name is accepted on entry.
mod support;

use support::use_temp_checkpoints;
use tempfile::tempdir;
use world_engine::{
    add_calendar_rename, calendar_preset, checkpoint_on_open, create_node, create_world,
    delete_calendar_rename, list_calendar_renames, list_checkpoints, list_labels, node_dates,
    restore_checkpoint, save_calendar, set_node_dates, set_node_labels, undo, CalendarDate,
    CalendarPreset, DateEntry, DatePrecision, RenameInput, RenameKind, RestoreChats,
};

/// Earth-style months: month 8 is "August" in the base calendar.
fn world_with_calendar() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    save_calendar(&path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    (dir, path)
}

fn event_node(path: &std::path::Path, title: &str) -> i64 {
    let id = create_node(path, title).unwrap().id;
    let label = list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Event")
        .unwrap()
        .id;
    set_node_labels(path, id, &[label]).unwrap();
    id
}

fn rename(
    kind: RenameKind,
    number: u32,
    name: &str,
    year: i64,
    month: u32,
    day: u32,
) -> RenameInput {
    RenameInput {
        kind,
        number,
        name: name.to_string(),
        effective: CalendarDate { year, month, day },
        note: None,
    }
}

fn day_entry(year: i64, month: u32, day: u32) -> DateEntry {
    DateEntry::Exact {
        year: Some(year),
        month: Some(month),
        day: Some(day),
        precision: DatePrecision::Day,
        about: false,
    }
}

#[test]
fn a_date_shows_the_month_name_in_force_on_that_date() {
    let (_dir, path) = world_with_calendar();
    let event = event_node(&path, "Coronation");
    add_calendar_rename(&path, rename(RenameKind::Month, 8, "Augustus", 60, 1, 1)).unwrap();

    set_node_dates(&path, event, Some(day_entry(50, 8, 15)), None).unwrap();
    let before = node_dates(&path, event).unwrap().start.unwrap().display;
    assert_eq!(before, "15 August 50");

    set_node_dates(&path, event, Some(day_entry(60, 8, 15)), None).unwrap();
    let after = node_dates(&path, event).unwrap().start.unwrap().display;
    assert_eq!(after, "15 Augustus 60");

    assert_eq!(list_calendar_renames(&path).unwrap().len(), 1);
}

#[test]
fn either_the_old_or_the_new_name_is_accepted_on_entry_and_the_date_stores_the_month_number() {
    let (_dir, path) = world_with_calendar();
    let event = event_node(&path, "Coronation");
    add_calendar_rename(&path, rename(RenameKind::Month, 8, "Augustus", 60, 1, 1)).unwrap();

    // Year 50 is before the rename, so "August" is the name in force; year 60 takes the new name.
    let typed_old = DateEntry::Named {
        year: Some(60),
        month_name: "August".to_string(),
        day: Some(15),
        precision: DatePrecision::Day,
        about: false,
    };
    let stored = set_node_dates(&path, event, Some(typed_old), None).unwrap();
    let start = stored.start.unwrap();
    assert_eq!(
        start.date.month,
        Some(8),
        "the stored date keeps the month number"
    );
    assert_eq!(start.display, "15 Augustus 60");

    let typed_new = DateEntry::Named {
        year: Some(50),
        month_name: "augustus".to_string(),
        day: Some(15),
        precision: DatePrecision::Day,
        about: false,
    };
    let stored = set_node_dates(&path, event, Some(typed_new), None).unwrap();
    let start = stored.start.unwrap();
    assert_eq!(start.date.month, Some(8));
    assert_eq!(start.display, "15 August 50");
}

#[test]
fn a_rename_that_clashes_or_points_nowhere_is_refused_and_nothing_is_written() {
    let (_dir, path) = world_with_calendar();
    add_calendar_rename(&path, rename(RenameKind::Month, 8, "Augustus", 60, 1, 1)).unwrap();

    // Another month already has the name "Augustus" in force.
    assert!(
        add_calendar_rename(&path, rename(RenameKind::Month, 9, "augustus", 70, 1, 1)).is_err()
    );
    // A name of the calendar's own is also taken by another month.
    assert!(add_calendar_rename(&path, rename(RenameKind::Month, 9, "August", 70, 1, 1)).is_err());
    // The calendar has no month 13.
    assert!(
        add_calendar_rename(&path, rename(RenameKind::Month, 13, "Lastmonth", 70, 1, 1)).is_err()
    );
    // The effective date is not a day of the calendar (August has 31 days).
    assert!(
        add_calendar_rename(&path, rename(RenameKind::Month, 8, "Sextilis", 70, 8, 32)).is_err()
    );
    // Two renames of one month cannot share an effective date.
    assert!(add_calendar_rename(&path, rename(RenameKind::Month, 8, "Other", 60, 1, 1)).is_err());

    let renames = list_calendar_renames(&path).unwrap();
    assert_eq!(renames.len(), 1, "only the first rename was saved");
    assert_eq!(renames[0].name, "Augustus");
}

#[test]
fn a_rename_is_undone_and_a_stored_date_keeps_its_month_number() {
    let (_dir, path) = world_with_calendar();
    let event = event_node(&path, "Coronation");
    set_node_dates(&path, event, Some(day_entry(50, 8, 15)), None).unwrap();
    add_calendar_rename(&path, rename(RenameKind::Month, 8, "Augustus", 60, 1, 1)).unwrap();

    let stored = node_dates(&path, event).unwrap().start.unwrap();
    assert_eq!(
        stored.date.month,
        Some(8),
        "a rename never changes a stored date"
    );

    undo(&path).unwrap();
    assert!(list_calendar_renames(&path).unwrap().is_empty());
    let after_undo = node_dates(&path, event).unwrap().start.unwrap();
    assert_eq!(after_undo.display, "15 August 50");
}

#[test]
fn a_checkpoint_restore_brings_back_the_renames_it_held() {
    use_temp_checkpoints();
    let (_dir, path) = world_with_calendar();
    add_calendar_rename(&path, rename(RenameKind::Month, 8, "Augustus", 60, 1, 1)).unwrap();
    checkpoint_on_open(&path);
    let checkpoint = list_checkpoints(&path).unwrap()[0].id.clone();
    let id = list_calendar_renames(&path).unwrap()[0].id;
    delete_calendar_rename(&path, id).unwrap();

    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    let renames = list_calendar_renames(&path).unwrap();
    assert_eq!(renames.len(), 1);
    assert_eq!(renames[0].name, "Augustus");
}
