//! The World calendar (ADR 0026, ticket 01): the months, the week, one optional leap rule and the present
//! date. A World has a calendar when the `calendar` table holds its one row; otherwise it has no calendar and
//! shows no date anywhere. Writes go through the shared write path (ADR 0020), so they undo and are part of
//! Checkpoints. Month and weekday numbers and the present date are validated here, never in the shell or UI.

use std::path::Path;

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::undo::write_world;
use crate::{classify, connect, EngineError};

/// A starting point the DM edits in Settings. Presets are data here so the UI does not hold calendar rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CalendarPreset {
    /// Twelve named months of Earth's lengths, a seven-day week named Monday to Sunday, and a leap day in
    /// February every four years.
    EarthStyle,
    /// Twelve months of thirty days in a six-day week, with no names for the days and no leap rule.
    Simple12x30,
    /// One thirty-day month in a seven-day week. Nothing else is set.
    Blank,
}

/// A month as the DM enters it. Its number is its place in the list (the first month is 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthInput {
    pub name: String,
    pub days: u32,
    /// A festival month that takes no weekday.
    pub outside_week: bool,
}

/// "Every `every` years, month `month` gains `days` days." At most one per calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeapRule {
    pub every: u32,
    /// The month number the extra days are added to.
    pub month: u32,
    pub days: u32,
}

/// A date on the calendar: a year (one continuous count, possibly negative), a month number and a day. Dates order
/// by year, then month, then day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDate {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}

/// Everything needed to save a calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInput {
    pub months: Vec<MonthInput>,
    /// Optional weekday names. Empty for none; otherwise exactly one per day of the week.
    pub weekdays: Vec<String>,
    pub days_per_week: u32,
    pub leap: Option<LeapRule>,
    pub present: CalendarDate,
}

/// A month as saved, with the weeks it holds derived from its length and the week length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarMonth {
    pub number: u32,
    pub name: String,
    pub days: u32,
    pub outside_week: bool,
    /// Whole weeks in the month (days divided by the week length).
    pub weeks: u32,
    /// Days left after the whole weeks.
    pub leftover_days: u32,
}

/// A saved calendar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calendar {
    pub months: Vec<CalendarMonth>,
    pub weekdays: Vec<String>,
    pub days_per_week: u32,
    pub leap: Option<LeapRule>,
    pub present: CalendarDate,
}

/// The starting calendar for a preset, ready to save or edit. The present date is 1 January, year 1.
pub fn calendar_preset(preset: CalendarPreset) -> CalendarInput {
    let present = CalendarDate {
        year: 1,
        month: 1,
        day: 1,
    };
    match preset {
        CalendarPreset::EarthStyle => {
            let names = [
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
                "December",
            ];
            let lengths = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
            CalendarInput {
                months: names
                    .iter()
                    .zip(lengths)
                    .map(|(name, days)| MonthInput {
                        name: (*name).to_string(),
                        days,
                        outside_week: false,
                    })
                    .collect(),
                weekdays: [
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday",
                ]
                .map(str::to_string)
                .to_vec(),
                days_per_week: 7,
                leap: Some(LeapRule {
                    every: 4,
                    month: 2,
                    days: 1,
                }),
                present,
            }
        }
        CalendarPreset::Simple12x30 => CalendarInput {
            months: (1..=12)
                .map(|n| MonthInput {
                    name: format!("Month {n}"),
                    days: 30,
                    outside_week: false,
                })
                .collect(),
            weekdays: Vec::new(),
            days_per_week: 6,
            leap: None,
            present,
        },
        CalendarPreset::Blank => CalendarInput {
            months: vec![MonthInput {
                name: "Month 1".to_string(),
                days: 30,
                outside_week: false,
            }],
            weekdays: Vec::new(),
            days_per_week: 7,
            leap: None,
            present,
        },
    }
}

/// The calendar this World has, or `None` when it has none.
pub fn read_calendar(path: &Path) -> Result<Option<Calendar>, EngineError> {
    let conn = connect(path)?;
    read_on(&conn, path)
}

/// Saves the whole calendar, replacing any earlier one. A calendar that is not valid is refused and nothing
/// is written. Returns the calendar as saved.
pub fn save_calendar(path: &Path, input: CalendarInput) -> Result<Calendar, EngineError> {
    validate(&input)?;
    let input = normalise(input);
    write_world(path, None, |tx| {
        tx.execute("DELETE FROM calendar_months", [])
            .map_err(|e| classify(path, e))?;
        tx.execute("DELETE FROM calendar_weekdays", [])
            .map_err(|e| classify(path, e))?;
        tx.execute("DELETE FROM calendar", [])
            .map_err(|e| classify(path, e))?;
        let (leap_every, leap_month, leap_days) = match input.leap {
            Some(rule) => (
                Some(rule.every as i64),
                Some(rule.month as i64),
                Some(rule.days as i64),
            ),
            None => (None, None, None),
        };
        tx.execute(
            "INSERT INTO calendar (id, days_per_week, leap_every, leap_month, leap_days,
                 present_year, present_month, present_day)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                input.days_per_week as i64,
                leap_every,
                leap_month,
                leap_days,
                input.present.year,
                input.present.month as i64,
                input.present.day as i64,
            ],
        )
        .map_err(|e| classify(path, e))?;
        for (index, month) in input.months.iter().enumerate() {
            tx.execute(
                "INSERT INTO calendar_months (number, name, days, outside_week) VALUES (?1, ?2, ?3, ?4)",
                params![
                    index as i64 + 1,
                    month.name,
                    month.days as i64,
                    month.outside_week as i64
                ],
            )
            .map_err(|e| classify(path, e))?;
        }
        for (index, name) in input.weekdays.iter().enumerate() {
            tx.execute(
                "INSERT INTO calendar_weekdays (position, name) VALUES (?1, ?2)",
                params![index as i64 + 1, name],
            )
            .map_err(|e| classify(path, e))?;
        }
        let saved = read_on(tx, path)?.expect("the calendar was just written");
        Ok((saved, "Set the calendar".to_string()))
    })
}

/// Turns the calendar off: the World has no months, no weekdays and no present date afterwards.
pub fn turn_off_calendar(path: &Path) -> Result<(), EngineError> {
    write_world(path, None, |tx| {
        tx.execute("DELETE FROM calendar_months", [])
            .map_err(|e| classify(path, e))?;
        tx.execute("DELETE FROM calendar_weekdays", [])
            .map_err(|e| classify(path, e))?;
        tx.execute("DELETE FROM calendar", [])
            .map_err(|e| classify(path, e))?;
        Ok(((), "Turn off the calendar".to_string()))
    })
}

pub(crate) fn read_on(
    conn: &rusqlite::Connection,
    path: &Path,
) -> Result<Option<Calendar>, EngineError> {
    let row = conn
        .query_row(
            "SELECT days_per_week, leap_every, leap_month, leap_days,
                    present_year, present_month, present_day
             FROM calendar WHERE id = 1",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            },
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    let Some((days_per_week, leap_every, leap_month, leap_days, year, month, day)) = row else {
        return Ok(None);
    };
    let days_per_week = days_per_week as u32;

    let mut stmt = conn
        .prepare("SELECT number, name, days, outside_week FROM calendar_months ORDER BY number")
        .map_err(|e| classify(path, e))?;
    let months = stmt
        .query_map([], |r| {
            let days = r.get::<_, i64>(2)? as u32;
            Ok(CalendarMonth {
                number: r.get::<_, i64>(0)? as u32,
                name: r.get(1)?,
                days,
                outside_week: r.get::<_, i64>(3)? != 0,
                weeks: days / days_per_week,
                leftover_days: days % days_per_week,
            })
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;

    let mut stmt = conn
        .prepare("SELECT name FROM calendar_weekdays ORDER BY position")
        .map_err(|e| classify(path, e))?;
    let weekdays = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;

    let leap = match (leap_every, leap_month, leap_days) {
        (Some(every), Some(month), Some(days)) => Some(LeapRule {
            every: every as u32,
            month: month as u32,
            days: days as u32,
        }),
        _ => None,
    };
    Ok(Some(Calendar {
        months,
        weekdays,
        days_per_week,
        leap,
        present: CalendarDate {
            year,
            month: month as u32,
            day: day as u32,
        },
    }))
}

fn refuse(reason: impl Into<String>) -> EngineError {
    EngineError::InvalidCalendar(reason.into())
}

/// Length of `month` in `year`, with the leap rule applied.
fn length_in(input: &CalendarInput, year: i64, month: u32) -> u32 {
    let base = input.months[month as usize - 1].days;
    match input.leap {
        Some(rule) if rule.month == month && year.rem_euclid(rule.every as i64) == 0 => {
            base + rule.days
        }
        _ => base,
    }
}

/// Days in `month` of `year` on `calendar`, with the leap rule applied. A month number the calendar lacks has none.
pub(crate) fn days_in_month(calendar: &Calendar, year: i64, month: u32) -> u32 {
    let Some(base) = calendar.months.get(month.wrapping_sub(1) as usize) else {
        return 0;
    };
    match calendar.leap {
        Some(rule) if rule.month == month && year.rem_euclid(rule.every as i64) == 0 => {
            base.days + rule.days
        }
        _ => base.days,
    }
}

/// Checks the whole calendar. Nothing is written when this fails.
fn validate(input: &CalendarInput) -> Result<(), EngineError> {
    if input.months.is_empty() {
        return Err(refuse("A calendar needs at least one month."));
    }
    let mut names: Vec<String> = Vec::new();
    for (index, month) in input.months.iter().enumerate() {
        let name = month.name.trim();
        if name.is_empty() {
            return Err(refuse(format!("Month {} needs a name.", index + 1)));
        }
        if month.days == 0 {
            return Err(refuse(format!("{name} needs at least one day.")));
        }
        let key = name.to_lowercase();
        if names.contains(&key) {
            return Err(refuse(format!("Two months are named {name}.")));
        }
        names.push(key);
    }
    if input.days_per_week == 0 {
        return Err(refuse("A week needs at least one day."));
    }
    if !input.weekdays.is_empty() {
        if input.weekdays.len() != input.days_per_week as usize {
            return Err(refuse(format!(
                "Give a name for every day of the week ({}), or for none.",
                input.days_per_week
            )));
        }
        let mut seen: Vec<String> = Vec::new();
        for weekday in &input.weekdays {
            let name = weekday.trim();
            if name.is_empty() {
                return Err(refuse("A weekday needs a name."));
            }
            let key = name.to_lowercase();
            if seen.contains(&key) {
                return Err(refuse(format!("Two weekdays are named {name}.")));
            }
            seen.push(key);
        }
    }
    let month_count = input.months.len() as u32;
    if let Some(rule) = input.leap {
        if rule.every == 0 {
            return Err(refuse(
                "A leap rule needs an interval of at least one year.",
            ));
        }
        if rule.days == 0 {
            return Err(refuse("A leap rule needs at least one extra day."));
        }
        if rule.month == 0 || rule.month > month_count {
            return Err(refuse(format!(
                "The leap rule names month {}, which the calendar does not have.",
                rule.month
            )));
        }
    }
    let present = input.present;
    if present.month == 0 || present.month > month_count {
        return Err(refuse(format!(
            "The present date names month {}, which the calendar does not have.",
            present.month
        )));
    }
    let longest = length_in(input, present.year, present.month);
    if present.day == 0 || present.day > longest {
        return Err(refuse(format!(
            "The present date's day must be between 1 and {longest} for that month."
        )));
    }
    Ok(())
}

/// Trims names so the stored and the checked values are the same.
fn normalise(mut input: CalendarInput) -> CalendarInput {
    for month in &mut input.months {
        month.name = month.name.trim().to_string();
    }
    for weekday in &mut input.weekdays {
        *weekday = weekday.trim().to_string();
    }
    input
}

/// Schema version 15: the calendar tables (empty; a World has no calendar until the DM saves one).
pub(crate) fn upgrade_14_to_15(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    crate::eras::create_tables(tx, path)?;
    crate::dates::upgrade_14_to_15(tx, path)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS calendar (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             days_per_week INTEGER NOT NULL CHECK (days_per_week >= 1),
             leap_every INTEGER,
             leap_month INTEGER,
             leap_days INTEGER,
             present_year INTEGER NOT NULL,
             present_month INTEGER NOT NULL,
             present_day INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS calendar_months (
             number INTEGER PRIMARY KEY CHECK (number >= 1),
             name TEXT NOT NULL,
             days INTEGER NOT NULL CHECK (days >= 1),
             outside_week INTEGER NOT NULL DEFAULT 0 CHECK (outside_week IN (0, 1))
         );
         CREATE TABLE IF NOT EXISTS calendar_weekdays (
             position INTEGER PRIMARY KEY CHECK (position >= 1),
             name TEXT NOT NULL
         );",
    )
    .map_err(|e| classify(path, e))
}
