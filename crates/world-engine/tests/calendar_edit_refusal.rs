//! Calendar edits that would break stored dates are refused, and the refusal lists the Nodes, Edges and Eras that
//! hold them (ADR 0026, ticket 08). Renames always pass. Turning the calendar off is always allowed (ticket 15, see
//! calendar_off.rs). Every test drives the public engine API against a real temporary World.
mod support;

use support::{label_id, label_node};
use tempfile::tempdir;
use world_engine::{
    add_calendar_rename, calendar_preset, calendar_write_error, create_edge, create_node,
    create_world, list_eras, read_calendar, save_calendar, save_eras, set_edge_dates,
    set_node_dates, set_node_repeat, CalendarDate, CalendarInput, CalendarPreset, DateEntry,
    DatePrecision, EngineError, EraInput, EraStart, MonthInput, NotationKind, RenameInput,
    RenameKind, Repeat,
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

fn date(year: i64, month: u32, day: u32) -> CalendarDate {
    CalendarDate { year, month, day }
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

/// A World with the small calendar saved and an Event Node dated on the given day.
fn world_with_event_on(
    year: i64,
    month: u32,
    day: u32,
) -> (tempfile::TempDir, std::path::PathBuf, i64) {
    let (dir, path) = new_world();
    save_calendar(&path, small()).unwrap();
    let node = create_node(&path, "The Thaw Festival").unwrap().id;
    label_node(&path, node, label_id(&path, "Event"));
    set_node_dates(
        &path,
        node,
        Some(DateEntry::Exact {
            year: Some(year),
            month: Some(month),
            day: Some(day),
            precision: DatePrecision::Day,
            about: false,
        }),
        None,
    )
    .unwrap();
    (dir, path, node)
}

fn refused<T: std::fmt::Debug>(
    result: Result<T, EngineError>,
) -> (String, Vec<i64>, Vec<i64>, Vec<String>) {
    match result {
        Err(EngineError::CalendarInUse(block)) => (
            block.reason,
            block.node_ids,
            block.edge_ids,
            block.era_names,
        ),
        Err(other) => panic!("expected CalendarInUse, got {other:?}"),
        Ok(value) => panic!("expected the edit to be refused, got {value:?}"),
    }
}

// ---- refusals that list what breaks ---------------------------------------------------------------

#[test]
fn removing_a_month_that_a_node_date_uses_is_refused_and_lists_the_node() {
    let (_dir, path, node) = world_with_event_on(1, 2, 5);
    let mut without_thaw = small();
    without_thaw.months.truncate(1);

    let (_, node_ids, edge_ids, era_names) = refused(save_calendar(&path, without_thaw));

    assert_eq!(node_ids, vec![node]);
    assert!(edge_ids.is_empty());
    assert!(era_names.is_empty());
    assert_eq!(
        read_calendar(&path).unwrap().unwrap().months.len(),
        2,
        "nothing was saved"
    );
}

#[test]
fn removing_an_early_month_refuses_a_later_date_that_would_shift_into_another_month() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let mut three = small();
    three.months = vec![month("Frost", 10), month("Thaw", 20), month("Harvest", 30)];
    save_calendar(&path, three).unwrap();
    let thaw_day = create_node(&path, "The Thaw Festival").unwrap().id;
    label_node(&path, thaw_day, label_id(&path, "Event"));
    set_node_dates(
        &path,
        thaw_day,
        Some(DateEntry::Exact {
            year: Some(1),
            month: Some(2),
            day: Some(2),
            precision: DatePrecision::Day,
            about: false,
        }),
        None,
    )
    .unwrap();
    let mut without_frost = small();
    without_frost.months = vec![month("Thaw", 20), month("Harvest", 30)];

    let (_, node_ids, _, _) = refused(save_calendar(&path, without_frost));

    assert_eq!(
        node_ids,
        vec![thaw_day],
        "month 2 would silently become Harvest"
    );
}

#[test]
fn shortening_a_month_below_a_used_day_is_refused_and_lists_the_node() {
    let (_dir, path, node) = world_with_event_on(1, 2, 10);
    let mut shorter = small();
    shorter.months[1].days = 9;

    let (_, node_ids, _, _) = refused(save_calendar(&path, shorter));

    assert_eq!(node_ids, vec![node]);
}

#[test]
fn shrinking_the_leap_rule_refuses_a_leap_day_that_would_no_longer_exist() {
    let (_dir, path) = new_world();
    save_calendar(&path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    let node = create_node(&path, "The Leap Vigil").unwrap().id;
    label_node(&path, node, label_id(&path, "Event"));
    set_node_dates(
        &path,
        node,
        Some(DateEntry::Exact {
            year: Some(4),
            month: Some(2),
            day: Some(29),
            precision: DatePrecision::Day,
            about: false,
        }),
        None,
    )
    .unwrap();
    let mut rarer = calendar_preset(CalendarPreset::EarthStyle);
    rarer.leap.as_mut().unwrap().every = 8;

    let (_, node_ids, _, _) = refused(save_calendar(&path, rarer));

    assert_eq!(
        node_ids,
        vec![node],
        "year 4 is no longer a leap year under every 8"
    );
}

#[test]
fn an_edge_since_or_until_in_a_removed_month_is_refused_and_lists_the_edge() {
    let (_dir, path, _node) = world_with_event_on(1, 1, 2);
    let a = create_node(&path, "Aldric").unwrap().id;
    let b = create_node(&path, "Eldermarch").unwrap().id;
    let edge = create_edge(&path, a, b, "rules", false).unwrap().id;
    set_edge_dates(
        &path,
        edge,
        Some(DateEntry::Exact {
            year: Some(1),
            month: Some(2),
            day: Some(5),
            precision: DatePrecision::Day,
            about: false,
        }),
        None,
    )
    .unwrap();
    let mut without_thaw = small();
    without_thaw.months.truncate(1);

    let (_, _, edge_ids, _) = refused(save_calendar(&path, without_thaw));

    assert_eq!(edge_ids, vec![edge]);
}

#[test]
fn a_repeat_that_ends_in_a_removed_month_is_refused_and_lists_the_node() {
    let (_dir, path, node) = world_with_event_on(1, 1, 3);
    set_node_repeat(
        &path,
        node,
        Some(Repeat {
            every_years: 1,
            until: Some(date(9, 2, 1)),
        }),
    )
    .unwrap();
    let mut without_thaw = small();
    without_thaw.months.truncate(1);

    let (_, node_ids, _, _) = refused(save_calendar(&path, without_thaw));

    assert_eq!(node_ids, vec![node]);
}

#[test]
fn an_era_starting_in_a_removed_month_is_refused_and_named() {
    let (_dir, path, _node) = world_with_event_on(1, 1, 3);
    save_eras(
        &path,
        vec![
            EraInput {
                name: "Frost Age".into(),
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
                    year: 5,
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
    let mut without_thaw = small();
    without_thaw.months.truncate(1);

    let (_, _, _, era_names) = refused(save_calendar(&path, without_thaw));

    assert_eq!(era_names, vec!["Thaw Age".to_string()]);
    assert_eq!(list_eras(&path).unwrap().len(), 2, "the Eras are untouched");
}

#[test]
fn a_refusal_lists_every_kind_of_stored_date_that_breaks_together() {
    let (_dir, path, node) = world_with_event_on(1, 2, 3);
    let a = create_node(&path, "Aldric").unwrap().id;
    let b = create_node(&path, "Eldermarch").unwrap().id;
    let edge = create_edge(&path, a, b, "rules", false).unwrap().id;
    set_edge_dates(
        &path,
        edge,
        None,
        Some(DateEntry::Exact {
            year: Some(1),
            month: Some(2),
            day: Some(8),
            precision: DatePrecision::Day,
            about: false,
        }),
    )
    .unwrap();
    let mut without_thaw = small();
    without_thaw.months.truncate(1);

    let (reason, node_ids, edge_ids, _) = refused(save_calendar(&path, without_thaw));

    assert_eq!(node_ids, vec![node]);
    assert_eq!(edge_ids, vec![edge]);
    assert!(
        reason.contains("1 Node") && reason.contains("1 Edge"),
        "reason: {reason}"
    );
}

#[test]
fn a_refused_edit_writes_nothing_and_keeps_the_dates() {
    let (_dir, path, _node) = world_with_event_on(1, 2, 5);
    let before = read_calendar(&path).unwrap();
    let mut shorter = small();
    shorter.months[1].days = 4;

    refused(save_calendar(&path, shorter));

    assert_eq!(read_calendar(&path).unwrap(), before);
}

// ---- edits that pass --------------------------------------------------------------------------------

#[test]
fn renaming_a_month_and_a_weekday_always_passes() {
    let (_dir, path, _node) = world_with_event_on(1, 2, 5);
    let mut renamed = small();
    renamed.months[1].name = "Melt".into();
    renamed.weekdays = vec![];

    let saved = save_calendar(&path, renamed).unwrap();

    assert_eq!(saved.months[1].name, "Melt");
}

#[test]
fn removing_a_month_that_a_dated_rename_names_is_refused_and_lists_the_rename() {
    // Ticket 14 carry-over: a dated rename points at a month number, so removing that month strands it.
    let (_dir, path, _node) = world_with_event_on(1, 1, 5);
    add_calendar_rename(
        &path,
        RenameInput {
            kind: RenameKind::Month,
            number: 2,
            name: "Melt".into(),
            effective: date(1, 1, 1),
            note: None,
        },
    )
    .unwrap();
    let mut without_thaw = small();
    without_thaw.months.truncate(1);

    let wire = serde_json::to_value(calendar_write_error(
        save_calendar(&path, without_thaw).unwrap_err(),
    ))
    .unwrap();

    assert_eq!(wire["kind"], "calendar_in_use");
    assert_eq!(wire["rename_names"], serde_json::json!(["Melt"]));
    assert_eq!(read_calendar(&path).unwrap().unwrap().months.len(), 2);
}

/// Three months of the given lengths, Frost, Thaw and Harvest, saved in a new World.
fn world_with_three_months(lengths: [u32; 3]) -> (tempfile::TempDir, std::path::PathBuf) {
    let (dir, path) = new_world();
    let mut three = small();
    three.months = vec![
        month("Frost", lengths[0]),
        month("Thaw", lengths[1]),
        month("Harvest", lengths[2]),
    ];
    save_calendar(&path, three).unwrap();
    (dir, path)
}

fn rename_month(path: &std::path::Path, number: u32, name: &str, effective: CalendarDate) {
    add_calendar_rename(
        path,
        RenameInput {
            kind: RenameKind::Month,
            number,
            name: name.into(),
            effective,
            note: None,
        },
    )
    .unwrap();
}

/// The renames a refused save names.
fn blocked_renames(path: &std::path::Path, input: CalendarInput) -> serde_json::Value {
    let error = save_calendar(path, input).expect_err("expected the edit to be refused");
    serde_json::to_value(calendar_write_error(error)).unwrap()["rename_names"].clone()
}

#[test]
fn removing_an_early_month_refuses_a_rename_that_would_move_to_the_following_month() {
    let (_dir, path) = world_with_three_months([10, 20, 30]);
    rename_month(&path, 2, "Melt", date(1, 1, 1));
    let mut without_frost = small();
    without_frost.months = vec![month("Thaw", 20), month("Harvest", 30)];

    assert_eq!(
        blocked_renames(&path, without_frost),
        serde_json::json!(["Melt"])
    );
}

#[test]
fn removing_an_early_month_refuses_a_rename_that_takes_effect_in_a_shifted_month() {
    let (_dir, path) = world_with_three_months([10, 20, 30]);
    // The rename names month 1, which stays in place, but takes effect in month 2, which becomes Harvest.
    rename_month(&path, 1, "Rime", date(1, 2, 1));
    let mut without_thaw = small();
    without_thaw.months = vec![month("Frost", 10), month("Harvest", 30)];

    assert_eq!(
        blocked_renames(&path, without_thaw),
        serde_json::json!(["Rime"])
    );
}

#[test]
fn removing_one_of_several_equal_length_months_refuses_what_would_shift() {
    let (_dir, path) = world_with_three_months([30, 30, 30]);
    let node = create_node(&path, "The Thaw Festival").unwrap().id;
    label_node(&path, node, label_id(&path, "Event"));
    set_node_dates(
        &path,
        node,
        Some(DateEntry::Exact {
            year: Some(1),
            month: Some(2),
            day: Some(2),
            precision: DatePrecision::Day,
            about: false,
        }),
        None,
    )
    .unwrap();
    rename_month(&path, 2, "Melt", date(1, 1, 1));
    let mut without_frost = small();
    without_frost.months = vec![month("Thaw", 30), month("Harvest", 30)];

    let error = save_calendar(&path, without_frost).expect_err("expected a refusal");
    let wire = serde_json::to_value(calendar_write_error(error)).unwrap();

    assert_eq!(wire["node_ids"], serde_json::json!([node]));
    assert_eq!(wire["rename_names"], serde_json::json!(["Melt"]));
}

#[test]
fn removing_a_month_after_a_dated_rename_passes() {
    let (_dir, path) = world_with_three_months([30, 30, 30]);
    rename_month(&path, 1, "Rime", date(1, 2, 1));
    let mut without_harvest = small();
    without_harvest.months = vec![month("Frost", 30), month("Thaw", 30)];

    save_calendar(&path, without_harvest).unwrap();
}

#[test]
fn adding_a_month_while_renaming_another_passes() {
    let (_dir, path, _node) = world_with_event_on(1, 2, 5);
    let mut longer = small();
    longer.months = vec![month("Frost", 10), month("Melt", 10), month("Harvest", 30)];

    save_calendar(&path, longer).unwrap();
}

#[test]
fn a_dated_rename_always_passes() {
    let (_dir, path, _node) = world_with_event_on(1, 2, 5);

    add_calendar_rename(
        &path,
        RenameInput {
            kind: RenameKind::Month,
            number: 2,
            name: "Melt".into(),
            effective: date(1, 1, 1),
            note: None,
        },
    )
    .unwrap();
}

#[test]
fn lengthening_a_month_passes() {
    let (_dir, path, _node) = world_with_event_on(1, 2, 10);
    let mut longer = small();
    longer.months[1].days = 31;

    save_calendar(&path, longer).unwrap();
}

#[test]
fn removing_the_last_month_passes_when_no_date_uses_it() {
    let (_dir, path, _node) = world_with_event_on(1, 1, 4);
    let mut without_thaw = small();
    without_thaw.months.truncate(1);

    save_calendar(&path, without_thaw).unwrap();
}

// ---- the wire shape the UI reads ------------------------------------------------------------------

#[test]
fn a_calendar_refusal_is_sent_as_a_tagged_shape_with_the_blocking_ids() {
    let (_dir, path, node) = world_with_event_on(1, 2, 5);
    let mut without_thaw = small();
    without_thaw.months.truncate(1);
    let error = save_calendar(&path, without_thaw).unwrap_err();

    let wire = serde_json::to_value(calendar_write_error(error)).unwrap();

    assert_eq!(wire["kind"], "calendar_in_use");
    assert_eq!(wire["node_ids"], serde_json::json!([node]));
    assert!(wire["edge_ids"].as_array().unwrap().is_empty());
    assert!(wire["era_names"].as_array().unwrap().is_empty());
    assert_eq!(
        wire["reason"],
        "This calendar change would break dates on 1 Node."
    );
}

#[test]
fn an_ordinary_refusal_is_sent_as_a_message() {
    let (_dir, path) = new_world();
    let mut bad = small();
    bad.months.clear();
    let error = save_calendar(&path, bad).unwrap_err();

    let wire = serde_json::to_value(calendar_write_error(error)).unwrap();

    assert_eq!(wire["kind"], "message");
    assert!(wire["message"]
        .as_str()
        .unwrap()
        .contains("at least one month"));
}
