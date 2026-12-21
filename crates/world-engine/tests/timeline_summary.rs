//! The timeline summary for the Lore Assistant (ADR 0031, ticket 13): present only with a calendar, names the Eras,
//! hooks, Epoch labels and date ranges and the present date, gives a secret Era's DM Secret only with secrets on,
//! and stays inside its token budget. Every test drives the public engine API against a real temporary World file.

use tempfile::tempdir;
use world_engine::{
    create_world, estimate_tokens, save_calendar, save_eras, timeline_summary, CalendarDate,
    CalendarInput, EpochInput, EraInput, EraStart, MonthInput, NotationKind,
};

fn new_world() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    (dir, path)
}

/// Two 10-day months, Frost and Thaw, in a 7-day week. The present date is 3 Thaw 1204.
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
                year: 1204,
                month: 2,
                day: 3,
            },
        },
    )
    .unwrap();
    (dir, path)
}

fn era(name: &str, start: Option<i64>) -> EraInput {
    EraInput {
        name: name.to_string(),
        start: start.map(|year| EraStart {
            year,
            month: Some(1),
            day: Some(1),
        }),
        epoch: None,
        primary: NotationKind::After,
        hook: None,
        secret: false,
        dm_secret: None,
    }
}

#[test]
fn a_world_without_a_calendar_gets_no_timeline_summary() {
    let (_dir, path) = new_world();

    let summary = timeline_summary(&path, true, 400).unwrap();

    assert_eq!(summary.text, "", "no calendar, no summary");
    assert_eq!(summary.tokens, 0);
}

#[test]
fn a_calendar_with_no_eras_still_gives_the_present_date() {
    let (_dir, path) = world_with_calendar();

    let summary = timeline_summary(&path, false, 400).unwrap();

    assert!(
        summary.text.contains("3 Thaw 1204"),
        "the present date in the calendar's month name: {}",
        summary.text
    );
}

#[test]
fn the_summary_names_each_era_its_hook_its_epoch_labels_and_its_date_range() {
    let (_dir, path) = world_with_calendar();
    let ashfall = EraInput {
        epoch: Some(EpochInput {
            before_label: None,
            after_label: None,
            year_zero: false,
        }),
        hook: Some("The sky burned for a year.".to_string()),
        ..era("Ashfall", Some(1000))
    };
    save_eras(
        &path,
        vec![
            era("Founding", None),
            ashfall,
            era("Quiet Years", Some(1100)),
        ],
    )
    .unwrap();

    let summary = timeline_summary(&path, false, 400).unwrap();

    let text = &summary.text;
    assert!(text.contains("Founding"), "the first Era: {text}");
    assert!(text.contains("Ashfall"), "a dated Era: {text}");
    assert!(
        text.contains("The sky burned for a year."),
        "its hook: {text}"
    );
    assert!(
        text.contains("AE1") && text.contains("BE1"),
        "its Epoch labels: {text}"
    );
    assert!(text.contains("1 Frost 1000"), "the date it starts: {text}");
    assert!(
        text.contains("1 Frost 1100"),
        "the next Era's start ends it: {text}"
    );
}

#[test]
fn a_secret_eras_dm_secret_is_left_out_unless_secrets_are_included() {
    let (_dir, path) = world_with_calendar();
    let lost = EraInput {
        secret: true,
        hook: Some("A century nobody remembers.".to_string()),
        dm_secret: Some("The gods slept through it.".to_string()),
        ..era("The Lost Century", Some(1100))
    };
    save_eras(&path, vec![era("Founding", None), lost]).unwrap();

    let public = timeline_summary(&path, false, 400).unwrap();
    assert!(
        public.text.contains("The Lost Century"),
        "the name stays visible"
    );
    assert!(public.text.contains("A century nobody remembers."));
    assert!(
        !public.text.contains("The gods slept through it."),
        "the DM Secret is not sent with secrets off: {}",
        public.text
    );

    let full = timeline_summary(&path, true, 400).unwrap();
    assert!(
        full.text.contains("The gods slept through it."),
        "the DM Secret is sent with secrets on: {}",
        full.text
    );
}

#[test]
fn the_summary_stays_inside_its_token_budget_and_says_what_it_left_out() {
    let (_dir, path) = world_with_calendar();
    let mut eras = vec![era("Founding", None)];
    for n in 0..40 {
        eras.push(EraInput {
            hook: Some(format!(
                "Era {n} had a long and tiresome hook about harvests and feuds."
            )),
            ..era(&format!("Age {n}"), Some(1000 + n * 10))
        });
    }
    save_eras(&path, eras).unwrap();

    let summary = timeline_summary(&path, false, 120).unwrap();

    assert!(
        summary.tokens <= 120,
        "within the budget: {} tokens",
        summary.tokens
    );
    assert_eq!(summary.tokens, estimate_tokens(&summary.text));
    assert_eq!(summary.budget_tokens, 120);
    assert!(
        summary.text.contains("Founding"),
        "the earliest Era is kept first"
    );
    assert!(
        summary.text.contains("not shown"),
        "the cut is named in the text: {}",
        summary.text
    );
}
