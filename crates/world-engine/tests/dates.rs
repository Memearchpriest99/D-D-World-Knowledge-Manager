//! In-world dates on Event and Period Nodes (ADR 0026, ticket 03). The built-in `Event` and `Period` Labels gate
//! the date fields; a custom Label of either name is adopted with its Nodes on upgrade; both are protected like
//! the other built-in Labels.
mod support;

use support::{frozen_world, meta, open, use_temp_checkpoints};
use tempfile::tempdir;
use world_engine::{
    calendar_preset, create_label, create_node, create_world, delete_label, list_dated,
    list_labels, open_world, rename_label, restore_checkpoint, save_calendar, set_node_dates,
    set_node_labels, undo, CalendarPreset, DateEntry, DatePrecision, EngineError, Label,
    RestoreChats, CURRENT_SCHEMA_VERSION,
};
use world_engine::{checkpoint_on_open, list_checkpoints};

fn label_named(path: &std::path::Path, name: &str) -> Option<Label> {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name.eq_ignore_ascii_case(name))
}

fn label_id(path: &std::path::Path, name: &str) -> i64 {
    label_named(path, name)
        .unwrap_or_else(|| panic!("no {name} Label"))
        .id
}

#[test]
fn a_new_world_has_the_built_in_event_and_period_labels() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");

    create_world(&path, "Eldermarch").unwrap();

    for name in ["Event", "Period"] {
        let label = label_named(&path, name).unwrap_or_else(|| panic!("no {name} Label"));
        assert!(label.builtin, "{name} is a built-in Label");
    }
}

#[test]
fn the_built_in_event_and_period_labels_cannot_be_renamed_or_deleted() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Eldermarch").unwrap();

    for name in ["Event", "Period"] {
        let id = label_id(&path, name);
        assert!(matches!(
            rename_label(&path, id, "Something else"),
            Err(EngineError::BuiltInLabel(_))
        ));
        assert!(matches!(
            delete_label(&path, id),
            Err(EngineError::BuiltInLabel(_))
        ));
        assert!(
            create_label(&path, &name.to_lowercase()).is_err(),
            "a custom Label cannot take the name {name} in another case"
        );
    }
}

#[test]
fn an_upgraded_world_adopts_custom_event_and_period_labels_with_their_nodes() {
    use_temp_checkpoints();
    let dir = tempdir().unwrap();
    let path = frozen_world(dir.path(), "campaign", 14);
    {
        let conn = open(&path);
        conn.execute("INSERT INTO labels (name, builtin) VALUES ('event', 0)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO labels (name, builtin) VALUES ('Period', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO nodes (title, hook, traits, secrets) VALUES ('Coronation', '', '', '')",
            [],
        )
        .unwrap();
        let node_id: i64 = conn
            .query_row("SELECT id FROM nodes WHERE title = 'Coronation'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let event_id: i64 = conn
            .query_row("SELECT id FROM labels WHERE name = 'event'", [], |r| {
                r.get(0)
            })
            .unwrap();
        conn.execute(
            "INSERT INTO node_labels (node_id, label_id) VALUES (?1, ?2)",
            rusqlite::params![node_id, event_id],
        )
        .unwrap();
    }

    let info = open_world(&path).unwrap();

    assert_eq!(info.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        meta(&path, "schema_version"),
        CURRENT_SCHEMA_VERSION.to_string()
    );
    let event = label_named(&path, "Event").expect("Event Label");
    assert!(event.builtin);
    assert_eq!(
        event.name, "Event",
        "the adopted Label takes the built-in spelling"
    );
    let period = label_named(&path, "Period").expect("Period Label");
    assert!(period.builtin);
    let nodes = world_engine::list_nodes_with_label(&path, event.id).unwrap();
    assert_eq!(nodes.len(), 1, "the adopted Event Label keeps its Node");
    assert_eq!(nodes[0].title, "Coronation");
}

/// Earth-style months (February gains a day in every fourth year) and no Eras. The present date is 1 January, year 1.
fn world_with_calendar() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    save_calendar(&path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    (dir, path)
}

/// A Node carrying the built-in Label `name` and nothing else.
fn node_with_label(path: &std::path::Path, title: &str, name: &str) -> i64 {
    let id = create_node(path, title).unwrap().id;
    let label = label_id(path, name);
    set_node_labels(path, id, &[label]).unwrap();
    id
}

fn exact(
    year: Option<i64>,
    month: Option<u32>,
    day: Option<u32>,
    precision: DatePrecision,
) -> DateEntry {
    DateEntry::Exact {
        year,
        month,
        day,
        precision,
        about: false,
    }
}

#[test]
fn an_event_takes_a_day_shown_with_the_month_name_in_force() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Coronation", "Event");

    let stored = set_node_dates(
        &path,
        id,
        Some(exact(Some(1000), Some(3), Some(12), DatePrecision::Day)),
        None,
    )
    .unwrap();

    assert_eq!(stored.start.expect("a start date").display, "12 March 1000");
}

fn day(year: i64, month: u32, day: u32) -> DateEntry {
    exact(Some(year), Some(month), Some(day), DatePrecision::Day)
}

fn refusal<T: std::fmt::Debug>(result: Result<T, EngineError>) -> String {
    match result {
        Ok(value) => panic!("expected a refusal, got {value:?}"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn a_node_without_the_event_or_period_label_takes_no_date() {
    let (_dir, path) = world_with_calendar();
    let id = create_node(&path, "Bob the Baker").unwrap().id;

    let error = set_node_dates(&path, id, Some(day(1000, 3, 12)), None);

    assert!(matches!(error, Err(EngineError::NotDatable(_))));
}

#[test]
fn a_date_needs_a_calendar_to_be_placed_on() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("plain.world");
    create_world(&path, "Eldermarch").unwrap();
    let id = node_with_label(&path, "Coronation", "Event");

    let reason = refusal(set_node_dates(&path, id, Some(day(1000, 3, 12)), None));

    assert!(reason.contains("calendar"), "reason was: {reason}");
}

#[test]
fn a_day_must_exist_in_its_month_and_the_leap_rule_adds_february_29_only_in_leap_years() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Storm", "Event");

    let reason = refusal(set_node_dates(&path, id, Some(day(1, 2, 29)), None));
    assert!(reason.contains("February"), "reason was: {reason}");

    let stored = set_node_dates(&path, id, Some(day(4, 2, 29)), None).unwrap();
    assert_eq!(stored.start.unwrap().display, "29 February 4");
}

#[test]
fn an_event_has_no_end_but_a_period_may_have_one() {
    let (_dir, path) = world_with_calendar();
    let event = node_with_label(&path, "Coronation", "Event");
    let period = node_with_label(&path, "The Long War", "Period");

    assert!(set_node_dates(&path, event, Some(day(1000, 3, 12)), Some(day(1000, 3, 14))).is_err());
    assert!(set_node_dates(
        &path,
        period,
        Some(day(1000, 3, 12)),
        Some(day(1000, 3, 14))
    )
    .is_ok());
}

#[test]
fn a_period_cannot_end_before_it_starts() {
    let (_dir, path) = world_with_calendar();
    let period = node_with_label(&path, "The Long War", "Period");

    let reason = refusal(set_node_dates(
        &path,
        period,
        Some(day(1000, 3, 12)),
        Some(day(1000, 3, 2)),
    ));

    assert!(reason.contains("end"), "reason was: {reason}");
}

#[test]
fn years_ago_is_stored_as_an_absolute_about_year_that_a_moved_present_date_does_not_shift() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Founding", "Event");

    let stored =
        set_node_dates(&path, id, Some(DateEntry::YearsAgo { years: 3000 }), None).unwrap();
    let start = stored.start.unwrap();
    assert_eq!(start.date.year, Some(-2999));
    assert_eq!(start.date.precision, DatePrecision::Year);
    assert!(start.date.about);
    assert_eq!(start.display, "about -2999");

    save_calendar(&path, {
        let mut moved = calendar_preset(CalendarPreset::EarthStyle);
        moved.present.year = 50;
        moved
    })
    .unwrap();
    let again = world_engine::node_dates(&path, id).unwrap();
    assert_eq!(again.start.unwrap().date, start.date);
}

#[test]
fn an_unknown_year_is_shown_as_unknown_and_sorts_after_every_dated_node() {
    let (_dir, path) = world_with_calendar();
    let unknown = node_with_label(&path, "Lost Age", "Period");
    let dated = node_with_label(&path, "Coronation", "Event");
    set_node_dates(
        &path,
        unknown,
        Some(exact(None, Some(6), Some(1), DatePrecision::Day)),
        None,
    )
    .unwrap();
    set_node_dates(&path, dated, Some(day(1000, 3, 12)), None).unwrap();

    let stored = world_engine::node_dates(&path, unknown).unwrap();

    assert_eq!(stored.start.unwrap().display, "1 June, year unknown");
    let titles: Vec<String> = list_dated(&path)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();
    assert_eq!(titles, ["Coronation", "Lost Age"]);
}

#[test]
fn dated_nodes_list_in_calendar_order_with_month_precision_at_its_first_day_and_ties_by_title() {
    let (_dir, path) = world_with_calendar();
    let late = node_with_label(&path, "Late", "Event");
    let month_only = node_with_label(&path, "Month Only", "Event");
    let year_only = node_with_label(&path, "Year Only", "Event");
    let tie_b = node_with_label(&path, "Bravo", "Event");
    let tie_a = node_with_label(&path, "Alpha", "Event");
    set_node_dates(&path, late, Some(day(1000, 5, 1)), None).unwrap();
    set_node_dates(
        &path,
        month_only,
        Some(exact(Some(1000), Some(3), None, DatePrecision::Month)),
        None,
    )
    .unwrap();
    set_node_dates(
        &path,
        year_only,
        Some(exact(Some(1000), None, None, DatePrecision::Year)),
        None,
    )
    .unwrap();
    set_node_dates(&path, tie_b, Some(day(1000, 3, 1)), None).unwrap();
    set_node_dates(&path, tie_a, Some(day(1000, 3, 1)), None).unwrap();

    let titles: Vec<String> = list_dated(&path)
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();

    assert_eq!(
        titles,
        ["Year Only", "Alpha", "Bravo", "Month Only", "Late"]
    );
}

#[test]
fn undo_takes_a_date_back_to_the_one_before() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Coronation", "Event");
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();
    set_node_dates(&path, id, Some(day(1000, 4, 1)), None).unwrap();

    undo(&path).unwrap();

    let start = world_engine::node_dates(&path, id).unwrap().start.unwrap();
    assert_eq!(start.display, "12 March 1000");
}

#[test]
fn a_checkpoint_restore_brings_back_the_dates_it_held() {
    use_temp_checkpoints();
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Coronation", "Event");
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();
    checkpoint_on_open(&path);
    let checkpoint = list_checkpoints(&path).unwrap()[0].id.clone();
    set_node_dates(&path, id, None, None).unwrap();

    restore_checkpoint(&path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    let start = world_engine::node_dates(&path, id).unwrap().start.unwrap();
    assert_eq!(start.display, "12 March 1000");
}

#[test]
fn an_upgraded_calendar_shows_a_year_in_the_primary_notation_of_its_era() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Coronation", "Event");
    world_engine::save_eras(
        &path,
        vec![
            world_engine::EraInput {
                name: "Age of Ash".to_string(),
                start: None,
                epoch: None,
                primary: world_engine::NotationKind::After,
                hook: None,
                secret: false,
                dm_secret: None,
            },
            world_engine::EraInput {
                name: "Reign".to_string(),
                start: Some(world_engine::EraStart {
                    year: 988,
                    month: None,
                    day: None,
                }),
                epoch: Some(world_engine::EpochInput {
                    before_label: None,
                    after_label: None,
                    year_zero: false,
                }),
                primary: world_engine::NotationKind::After,
                hook: None,
                secret: false,
                dm_secret: None,
            },
        ],
    )
    .unwrap();

    let start = set_node_dates(&path, id, Some(day(1000, 3, 12)), None)
        .unwrap()
        .start
        .unwrap();

    assert_eq!(start.display, "12 March 13 AE1");
}

#[test]
fn removing_the_event_label_hides_the_date_from_the_node_and_from_the_lists() {
    let (_dir, path) = world_with_calendar();
    let id = node_with_label(&path, "Coronation", "Event");
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();
    let ruin = create_label(&path, "Ruin").unwrap().id;

    set_node_labels(&path, id, &[ruin]).unwrap();

    assert!(world_engine::node_dates(&path, id).unwrap().start.is_none());
    assert!(list_dated(&path).unwrap().is_empty());
}
