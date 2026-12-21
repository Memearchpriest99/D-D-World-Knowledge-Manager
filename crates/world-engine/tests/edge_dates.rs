//! Since and until dates on Edges (ADR 0026, ticket 06). An Edge's dates are its own, never the Nodes' dates. They
//! use the same calendar and picker as Node dates. Time State stays manual; a warning says when it disagrees.
mod support;

use support::{frozen_world, open, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{
    calendar_preset, checkpoint_on_open, create_edge, create_node, create_world, edge_dates,
    edge_dates_of_node, get_edge, list_checkpoints, open_world, restore_checkpoint, reverse_edge,
    save_calendar, set_edge_dates, set_edge_time_state, undo, CalendarDate, CalendarInput,
    CalendarPreset, DateEntry, DatePrecision, EngineError, RestoreChats, TimeState,
};

/// Earth-style months, with the present date moved to 1 June, year 1000.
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

/// Two Nodes joined by a current, canon Edge `rules`. Returns (edge id, source, target).
fn edge_between(path: &std::path::Path) -> i64 {
    let a = create_node(path, "Aldric").unwrap().id;
    let b = create_node(path, "Eldermarch").unwrap().id;
    create_edge(path, a, b, "rules", false).unwrap().id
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

fn refusal<T: std::fmt::Debug>(result: Result<T, EngineError>) -> String {
    match result {
        Ok(value) => panic!("expected a refusal, got {value:?}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn an_edge_stores_and_clears_its_since_and_until_dates() {
    let (_dir, path) = world_with_calendar();
    let edge = edge_between(&path);

    let stored = set_edge_dates(&path, edge, Some(day(100, 3, 12)), Some(day(140, 4, 1))).unwrap();

    assert_eq!(stored.since.expect("a since date").display, "12 March 100");
    assert_eq!(stored.until.expect("an until date").display, "1 April 140");

    let cleared = set_edge_dates(&path, edge, None, None).unwrap();

    assert!(cleared.since.is_none());
    assert!(cleared.until.is_none());
    let read_back = edge_dates(&path, edge).unwrap();
    assert!(read_back.since.is_none() && read_back.until.is_none());
}

#[test]
fn a_current_edge_whose_until_has_passed_is_flagged_and_keeps_its_time_state() {
    let (_dir, path) = world_with_calendar();
    let edge = edge_between(&path);

    let dates = set_edge_dates(&path, edge, None, Some(day(990, 1, 1))).unwrap();

    assert!(
        dates.time_state_warning,
        "a current Edge past its until is flagged"
    );
    assert_eq!(
        get_edge(&path, edge).unwrap().time_state,
        TimeState::Current
    );

    set_edge_time_state(&path, edge, TimeState::Past).unwrap();

    let after = edge_dates(&path, edge).unwrap();
    assert!(
        !after.time_state_warning,
        "a past Edge keeps its until without a warning"
    );
    assert!(
        after.until.is_some(),
        "setting Time State leaves the dates alone"
    );
}

#[test]
fn a_current_edge_with_an_until_still_ahead_is_not_flagged() {
    let (_dir, path) = world_with_calendar();
    let edge = edge_between(&path);

    let dates = set_edge_dates(&path, edge, None, Some(day(2000, 1, 1))).unwrap();

    assert!(!dates.time_state_warning);
}

#[test]
fn an_until_before_the_since_is_refused_and_nothing_is_written() {
    let (_dir, path) = world_with_calendar();
    let edge = edge_between(&path);
    set_edge_dates(&path, edge, Some(day(100, 1, 1)), None).unwrap();

    let reason = refusal(set_edge_dates(
        &path,
        edge,
        Some(day(100, 1, 1)),
        Some(day(90, 1, 1)),
    ));

    assert!(reason.contains("before the since"), "reason was: {reason}");
    let kept = edge_dates(&path, edge).unwrap();
    assert_eq!(kept.since.unwrap().display, "1 January 100");
    assert!(kept.until.is_none());
}

#[test]
fn an_edge_cannot_be_dated_in_a_world_without_a_calendar() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("plain.world");
    create_world(&path, "Eldermarch").unwrap();
    let edge = edge_between(&path);

    let reason = refusal(set_edge_dates(&path, edge, Some(day(100, 1, 1)), None));

    assert!(reason.contains("calendar"), "reason was: {reason}");
}

#[test]
fn reversing_an_edge_keeps_its_since_and_until() {
    let (_dir, path) = world_with_calendar();
    let edge = edge_between(&path);
    set_edge_dates(&path, edge, Some(day(100, 3, 12)), Some(day(140, 4, 1))).unwrap();

    reverse_edge(&path, edge).unwrap();

    let dates = edge_dates(&path, edge).unwrap();
    assert_eq!(dates.since.unwrap().display, "12 March 100");
    assert_eq!(dates.until.unwrap().display, "1 April 140");
}

#[test]
fn undo_and_a_checkpoint_restore_bring_back_edge_dates() {
    use_temp_checkpoints();
    let (_dir, path) = world_with_calendar();
    let edge = edge_between(&path);
    set_edge_dates(&path, edge, Some(day(100, 3, 12)), None).unwrap();
    set_edge_dates(&path, edge, Some(day(101, 4, 1)), None).unwrap();

    undo(&path).unwrap();
    assert_eq!(
        edge_dates(&path, edge).unwrap().since.unwrap().display,
        "12 March 100"
    );

    checkpoint_on_open(&path);
    let checkpoint = list_checkpoints(&path).unwrap()[0].id.clone();
    set_edge_dates(&path, edge, None, None).unwrap();
    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(
        edge_dates(&path, edge).unwrap().since.unwrap().display,
        "12 March 100"
    );
}

#[test]
fn a_world_upgraded_from_schema_14_has_no_edge_dates_and_can_take_them() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 14);
    {
        let conn = open(&path);
        conn.execute_batch(
            "INSERT INTO nodes (title, hook, traits, secrets) VALUES ('Aldric', '', '', '');
             INSERT INTO nodes (title, hook, traits, secrets) VALUES ('Eldermarch', '', '', '');
             INSERT INTO edges (source, target, predicate) VALUES (1, 2, 'rules');",
        )
        .unwrap();
    }
    open_world(&path).unwrap();

    assert!(edge_dates(&path, 1).unwrap().since.is_none());
    let mut input = calendar_preset(CalendarPreset::EarthStyle);
    input.present = CalendarDate {
        year: 1000,
        month: 6,
        day: 1,
    };
    save_calendar(&path, input).unwrap();
    let stored = set_edge_dates(&path, 1, Some(day(100, 3, 12)), None).unwrap();
    assert_eq!(stored.since.unwrap().display, "12 March 100");
}

#[test]
fn a_node_reads_the_dates_of_all_its_edges_in_one_batch() {
    let (_dir, path) = world_with_calendar();
    let a = create_node(&path, "Aldric").unwrap().id;
    let b = create_node(&path, "Eldermarch").unwrap().id;
    let c = create_node(&path, "Harasia").unwrap().id;
    let outgoing = create_edge(&path, a, b, "rules", false).unwrap().id;
    let incoming = create_edge(&path, c, a, "allies", false).unwrap().id;
    let unrelated = create_edge(&path, b, c, "borders", false).unwrap().id;
    set_edge_dates(&path, outgoing, Some(day(100, 3, 12)), Some(day(140, 4, 1))).unwrap();
    // Current, and its until (990) is before the present (1000): flagged, like the single read.
    set_edge_dates(&path, incoming, None, Some(day(990, 1, 1))).unwrap();

    let batch = edge_dates_of_node(&path, a).unwrap();

    assert_eq!(batch.len(), 2, "only the Edges of Aldric are read");
    assert_eq!(batch[0], edge_dates(&path, outgoing).unwrap());
    assert_eq!(batch[1], edge_dates(&path, incoming).unwrap());
    assert!(batch[1].time_state_warning);
    assert!(batch.iter().all(|d| d.edge_id != unrelated));
}
