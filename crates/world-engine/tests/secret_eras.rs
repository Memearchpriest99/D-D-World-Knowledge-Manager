//! Secret Eras (ADR 0026, ADR 0012, ticket 05): an Era's hook and DM Secret are stored, the DM Secret stays out of
//! public retrieval text unless secrets are included, and the Nodes dated inside a secret Era are unaffected.
//! Every test drives the public engine API against a real temporary World file.
mod support;

use support::use_temp_checkpoints;
use tempfile::tempdir;
use world_engine::{
    checkpoint_on_open, create_node, create_world, era_of, era_retrieval_text, list_checkpoints,
    list_eras, restore_checkpoint, save_calendar, save_eras, search_nodes, undo, CalendarDate,
    CalendarInput, EngineError, Era, EraInput, EraStart, MonthInput, NotationKind, RestoreChats,
    HOOK_LIMIT,
};

fn new_world() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    (dir, path)
}

/// Two 10-day months in a 7-day week: enough room for boundaries.
fn world_with_calendar() -> (tempfile::TempDir, std::path::PathBuf) {
    let (dir, path) = new_world();
    save_calendar(
        &path,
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
        },
    )
    .unwrap();
    (dir, path)
}

fn open_era(name: &str) -> EraInput {
    EraInput {
        name: name.to_string(),
        start: None,
        epoch: None,
        primary: NotationKind::After,
        hook: None,
        secret: false,
        dm_secret: None,
    }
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
fn a_secret_era_stores_its_hook_secret_flag_and_dm_secret() {
    let (_dir, path) = world_with_calendar();
    let lost = EraInput {
        hook: Some("A century nobody wrote down".to_string()),
        secret: true,
        dm_secret: Some("The empire fell in its third winter.".to_string()),
        ..starting("The Lost Century", 5)
    };

    save_eras(&path, vec![open_era("Age of Ash"), lost]).unwrap();

    let saved = list_eras(&path).unwrap();
    let era = &saved[1];
    assert_eq!(era.name, "The Lost Century");
    assert_eq!(era.start.map(|s| s.year), Some(5));
    assert_eq!(era.hook.as_deref(), Some("A century nobody wrote down"));
    assert!(era.secret);
    assert_eq!(
        era.dm_secret.as_deref(),
        Some("The empire fell in its third winter.")
    );
    assert!(!saved[0].secret);
    assert_eq!(saved[0].dm_secret, None);
}

fn lost_era() -> EraInput {
    EraInput {
        hook: Some("A century nobody wrote down".to_string()),
        secret: true,
        dm_secret: Some("The empire fell in its third winter.".to_string()),
        ..starting("The Lost Century", 5)
    }
}

fn secret_era_saved(path: &std::path::Path) -> Era {
    save_eras(path, vec![open_era("Age of Ash"), lost_era()]).unwrap();
    list_eras(path).unwrap().remove(1)
}

#[test]
fn the_dm_secret_stays_out_of_public_retrieval_text_and_is_included_only_with_secrets() {
    let (_dir, path) = world_with_calendar();
    let era = secret_era_saved(&path);

    let public = era_retrieval_text(&era, false);
    assert!(public.contains("The Lost Century"), "text was: {public}");
    assert!(
        public.contains("A century nobody wrote down"),
        "text was: {public}"
    );
    assert!(!public.contains("third winter"), "text was: {public}");

    let full = era_retrieval_text(&era, true);
    assert!(full.contains("third winter"), "text was: {full}");
}

#[test]
fn a_node_dated_inside_a_secret_era_is_not_hidden_by_it() {
    let (_dir, path) = world_with_calendar();
    secret_era_saved(&path);
    let node = create_node(&path, "The Frozen Harbour").unwrap();

    let hits = search_nodes(&path, "Frozen Harbour", None).unwrap();

    assert!(
        hits.iter().any(|hit| hit.id == node.id),
        "hits were: {hits:?}"
    );
    let inside = era_of(
        &path,
        CalendarDate {
            year: 5,
            month: 1,
            day: 3,
        },
    )
    .unwrap()
    .expect("the year 5 date is in the secret Era");
    assert_eq!(inside.name, "The Lost Century");
    assert!(inside.secret);
}

fn refused(result: Result<Vec<Era>, EngineError>) -> String {
    match result {
        Err(EngineError::InvalidEra(reason)) => reason,
        Err(other) => panic!("expected InvalidEra, got {other:?}"),
        Ok(_) => panic!("expected the Eras to be refused"),
    }
}

#[test]
fn a_hook_must_be_one_line_and_within_the_hook_limit() {
    let (_dir, path) = world_with_calendar();
    let two_lines = EraInput {
        hook: Some("First line\nSecond line".to_string()),
        ..starting("Reign of Iron", 5)
    };
    let reason = refused(save_eras(&path, vec![open_era("Age of Ash"), two_lines]));
    assert!(reason.contains("one line"), "reason was: {reason}");
    assert!(list_eras(&path).unwrap().is_empty());

    let too_long = EraInput {
        hook: Some("x".repeat(HOOK_LIMIT + 1)),
        ..starting("Reign of Iron", 5)
    };
    let reason = refused(save_eras(&path, vec![open_era("Age of Ash"), too_long]));
    assert!(reason.contains("Reign of Iron"), "reason was: {reason}");
    assert!(list_eras(&path).unwrap().is_empty());
}

#[test]
fn undo_takes_a_secret_era_back_to_its_earlier_secret_fields() {
    let (_dir, path) = world_with_calendar();
    secret_era_saved(&path);
    let revised = EraInput {
        hook: None,
        secret: false,
        dm_secret: None,
        ..lost_era()
    };
    save_eras(&path, vec![open_era("Age of Ash"), revised]).unwrap();
    assert!(!list_eras(&path).unwrap()[1].secret);

    undo(&path).unwrap();

    let back = &list_eras(&path).unwrap()[1];
    assert!(back.secret);
    assert_eq!(
        back.dm_secret.as_deref(),
        Some("The empire fell in its third winter.")
    );
}

#[test]
fn a_checkpoint_restore_brings_back_a_secret_era_as_it_was() {
    use_temp_checkpoints();
    let (_dir, path) = world_with_calendar();
    let kept = secret_era_saved(&path);
    checkpoint_on_open(&path);
    let id = list_checkpoints(&path).unwrap()[0].id.clone();
    save_eras(&path, vec![open_era("Something Else")]).unwrap();

    restore_checkpoint(&path, &id, RestoreChats::KeepCurrent).unwrap();

    assert_eq!(list_eras(&path).unwrap()[1], kept);
}
