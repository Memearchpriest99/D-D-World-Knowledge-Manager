//! The World calendar (ADR 0026, ticket 01): the months, the week, one optional leap rule and the present
//! date. A World has a calendar when the `calendar` table holds its one row; otherwise it has no calendar and
//! shows no date anywhere. Writes go through the shared write path (ADR 0020), so they undo and are part of
//! Checkpoints. Month and weekday numbers and the present date are validated here, never in the shell or UI.

use std::path::Path;

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::dates::{self, DatePrecision, InWorldDate};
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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
        // The stored calendar counts even when the calendar is off: its months are what the dates were written against.
        let old = read_stored_on(tx, path)?;
        let shift = old
            .as_ref()
            .and_then(|old| shifted_from(&old.months, &input.months));
        let blocked = blockers_of(tx, path, &as_calendar(&input), shift)?;
        if !blocked.is_empty() {
            let reason = format!(
                "This calendar change would break dates on {}.",
                blocked.describe()
            );
            return Err(blocked.refusal(&reason));
        }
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
                 present_year, present_month, present_day, enabled)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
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

/// Turns the calendar off (ticket 15, ADR 0026). Always allowed: the calendar row, its months, weekdays, renames, every
/// Era, date, repeat and Edge date stay exactly as they are. Only the flag changes, so the calendar reads as absent
/// and every date is hidden until it is turned on again. Turning off a World with no calendar changes nothing.
pub fn turn_off_calendar(path: &Path) -> Result<(), EngineError> {
    write_world(path, None, |tx| {
        tx.execute("UPDATE calendar SET enabled = 0 WHERE id = 1", [])
            .map_err(|e| classify(path, e))?;
        Ok(((), "Turn off the calendar".to_string()))
    })
}

/// Turns a switched-off calendar back on (ticket 15): the calendar, Eras and dates come back as they were. A World
/// that never had a calendar has nothing to turn on, and a calendar that is already on is returned unchanged. Dates
/// are checked against the stored calendar first, so a stored date that no longer fits is refused, not hidden.
pub fn turn_on_calendar(path: &Path) -> Result<Calendar, EngineError> {
    let conn = connect(path)?;
    if let Some(calendar) = read_on(&conn, path)? {
        return Ok(calendar);
    }
    drop(conn);
    write_world(path, None, |tx| {
        let Some(stored) = read_stored_on(tx, path)? else {
            return Err(refuse("There is no calendar to turn on."));
        };
        let blocked = blockers_of(tx, path, &stored, None)?;
        if !blocked.is_empty() {
            let reason = format!(
                "Turning the calendar on would leave dates on {} with no calendar to read them.",
                blocked.describe()
            );
            return Err(blocked.refusal(&reason));
        }
        tx.execute("UPDATE calendar SET enabled = 1 WHERE id = 1", [])
            .map_err(|e| classify(path, e))?;
        Ok((stored, "Turn on the calendar".to_string()))
    })
}

/// True when the World has a calendar that has been turned off (ticket 15). False for a World that has never had one.
pub fn calendar_is_off(path: &Path) -> Result<bool, EngineError> {
    let conn = connect(path)?;
    let enabled = conn
        .query_row("SELECT enabled FROM calendar WHERE id = 1", [], |r| {
            r.get::<_, i64>(0)
        })
        .optional()
        .map_err(|e| classify(path, e))?;
    Ok(enabled == Some(0))
}

/// The calendar in force: None when the World has none or has turned it off (ticket 15).
pub(crate) fn read_on(
    conn: &rusqlite::Connection,
    path: &Path,
) -> Result<Option<Calendar>, EngineError> {
    let enabled = conn
        .query_row("SELECT enabled FROM calendar WHERE id = 1", [], |r| {
            r.get::<_, i64>(0)
        })
        .optional()
        .map_err(|e| classify(path, e))?;
    if enabled != Some(1) {
        return Ok(None);
    }
    read_stored_on(conn, path)
}

/// The calendar as stored, even when it is turned off (ticket 15). None only when the World has no calendar row.
pub(crate) fn read_stored_on(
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

/// The stored dates a calendar change would break, by the Nodes, Edges and Eras that hold them (ADR 0026, ticket 08).
#[derive(Debug, Default)]
struct Blockers {
    node_ids: Vec<i64>,
    edge_ids: Vec<i64>,
    edge_names: Vec<String>,
    era_names: Vec<String>,
    rename_names: Vec<String>,
}

impl Blockers {
    fn is_empty(&self) -> bool {
        self.node_ids.is_empty()
            && self.edge_ids.is_empty()
            && self.era_names.is_empty()
            && self.rename_names.is_empty()
    }

    /// "2 Nodes, 1 Edge and 1 Era", the parts that are not empty.
    fn describe(&self) -> String {
        let counted =
            |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let mut parts = Vec::new();
        if !self.node_ids.is_empty() {
            parts.push(counted(self.node_ids.len(), "Node", "Nodes"));
        }
        if !self.edge_ids.is_empty() {
            parts.push(counted(self.edge_ids.len(), "Edge", "Edges"));
        }
        if !self.era_names.is_empty() {
            parts.push(counted(self.era_names.len(), "Era", "Eras"));
        }
        if !self.rename_names.is_empty() {
            parts.push(counted(self.rename_names.len(), "rename", "renames"));
        }
        match parts.len() {
            0 => String::new(),
            1 => parts.remove(0),
            _ => {
                let last = parts.pop().unwrap_or_default();
                format!("{} and {last}", parts.join(", "))
            }
        }
    }

    fn refusal(self, reason: &str) -> EngineError {
        EngineError::CalendarInUse(Box::new(CalendarBlock {
            reason: reason.to_string(),
            node_ids: self.node_ids,
            edge_ids: self.edge_ids,
            edge_names: self.edge_names,
            era_names: self.era_names,
            rename_names: self.rename_names,
        }))
    }
}

/// The calendar as it would be after a save, for checking the stored dates against it.
fn as_calendar(input: &CalendarInput) -> Calendar {
    Calendar {
        months: input
            .months
            .iter()
            .enumerate()
            .map(|(index, month)| CalendarMonth {
                number: index as u32 + 1,
                name: month.name.clone(),
                days: month.days,
                outside_week: month.outside_week,
                weeks: month.days / input.days_per_week,
                leftover_days: month.days % input.days_per_week,
            })
            .collect(),
        weekdays: input.weekdays.clone(),
        days_per_week: input.days_per_week,
        leap: input.leap,
        present: input.present,
    }
}

/// When months are added or removed, the month numbers after the first changed position refer to other months, so
/// the dates in them would silently change meaning. Returns that first 0-based position; None when the count holds.
/// Months of equal length are told apart by name: another old month's name at a position means it moved there.
fn shifted_from(old: &[CalendarMonth], new: &[MonthInput]) -> Option<usize> {
    if old.len() == new.len() {
        return None;
    }
    let first_change = old.iter().zip(new).position(|(o, n)| {
        o.days != n.days
            || o.outside_week != n.outside_week
            || (o.name != n.name && old.iter().any(|other| other.name == n.name))
    });
    Some(first_change.unwrap_or(old.len().min(new.len())))
}

/// Every stored date and dated month rename that would not survive a calendar change to `new`. Turning the calendar off never calls this: it is always allowed (ticket 15).
fn blockers_of(
    conn: &rusqlite::Connection,
    path: &Path,
    new: &Calendar,
    shift: Option<usize>,
) -> Result<Blockers, EngineError> {
    let shifted = |month: u32| shift.is_some_and(|from| (month as usize).saturating_sub(1) >= from);
    let breaks = |date: &InWorldDate| -> bool {
        date.month.is_some_and(shifted) || dates::check(new, date).is_err()
    };
    let any = |dates: &[Option<InWorldDate>]| dates.iter().flatten().any(breaks);
    let mut blockers = Blockers::default();

    let mut stmt = conn
        .prepare(
            "SELECT node_id, start_year, start_month, start_day, start_precision, start_about,
                    end_year, end_month, end_day, end_precision, end_about,
                    repeat_every, repeat_until_year, repeat_until_month, repeat_until_day
             FROM node_dates ORDER BY node_id",
        )
        .map_err(|e| classify(path, e))?;
    let node_rows = stmt
        .query_map([], |r| {
            let start = dates::stored(r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
            let end = dates::stored(r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?);
            let repeat_until = match (r.get::<_, Option<i64>>(12)?, r.get(13)?, r.get(14)?) {
                (Some(year), Some(month), Some(day)) => Some(InWorldDate {
                    year: Some(year),
                    month: Some(month),
                    day: Some(day),
                    precision: DatePrecision::Day,
                    about: false,
                }),
                _ => None,
            };
            Ok((r.get::<_, i64>(0)?, [start, end, repeat_until]))
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    for (node_id, dated) in node_rows {
        if any(&dated) {
            blockers.node_ids.push(node_id);
        }
    }

    let mut stmt = conn
        .prepare(
            "SELECT e.id, e.since_year, e.since_month, e.since_day, e.since_precision, e.since_about,
                    e.until_year, e.until_month, e.until_day, e.until_precision, e.until_about,
                    s.title, e.predicate, t.title
             FROM edges e
             JOIN nodes s ON s.id = e.source
             JOIN nodes t ON t.id = e.target
             WHERE e.since_precision IS NOT NULL OR e.until_precision IS NOT NULL
             ORDER BY e.id",
        )
        .map_err(|e| classify(path, e))?;
    let edge_rows = stmt
        .query_map([], |r| {
            let since = dates::stored(r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
            let until = dates::stored(r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?);
            let name = format!(
                "{} —{}→ {}",
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, String>(13)?
            );
            Ok((r.get::<_, i64>(0)?, [since, until], name))
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    for (edge_id, dated, name) in edge_rows {
        if any(&dated) {
            blockers.edge_ids.push(edge_id);
            blockers.edge_names.push(name);
        }
    }

    // A month rename names a month by its number and takes effect on a date, so a removed or shifted month (or a
    // date the new calendar cannot hold) strands it (ticket 14).
    let mut stmt = conn
        .prepare(
            "SELECT name, number, effective_year, effective_month, effective_day
             FROM calendar_renames WHERE kind = 'month' ORDER BY id",
        )
        .map_err(|e| classify(path, e))?;
    let renames = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)? as u32,
                InWorldDate {
                    year: Some(r.get(2)?),
                    month: Some(r.get::<_, i64>(3)? as u32),
                    day: Some(r.get::<_, i64>(4)? as u32),
                    precision: DatePrecision::Day,
                    about: false,
                },
            ))
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    for (name, number, effective) in renames {
        if number as usize > new.months.len() || shifted(number) || breaks(&effective) {
            blockers.rename_names.push(name);
        }
    }

    for era in crate::eras::read_on(conn, path)? {
        let start = era.start.map(|s| InWorldDate {
            year: Some(s.year),
            month: Some(s.month),
            day: Some(s.day),
            precision: DatePrecision::Day,
            about: false,
        });
        if any(&[start]) {
            blockers.era_names.push(era.name);
        }
    }
    Ok(blockers)
}

/// The stored dates a calendar edit would break, as an engine refusal carries them. Boxed inside `EngineError`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarBlock {
    pub reason: String,
    pub node_ids: Vec<i64>,
    pub edge_ids: Vec<i64>,
    /// Each blocking Edge as "Source —predicate→ Target", in the same order as `edge_ids`.
    pub edge_names: Vec<String>,
    pub era_names: Vec<String>,
    /// Each dated month rename that names a month the edit would remove (ticket 14).
    pub rename_names: Vec<String>,
}

/// What a calendar command sends the UI when it is refused: the blocking Nodes, Edges and Eras, or a message. The
/// same shape as the Label-delete refusal (`label_in_use` or `message`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CalendarWriteError {
    CalendarInUse(Box<CalendarBlock>),
    Message { message: String },
}

/// The wire form of an error from a calendar command. A refused edit keeps its blocking list; any other error is
/// its message.
pub fn calendar_write_error(error: EngineError) -> CalendarWriteError {
    match error {
        EngineError::CalendarInUse(block) => CalendarWriteError::CalendarInUse(block),
        other => CalendarWriteError::Message {
            message: other.to_string(),
        },
    }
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

/// Whether a dated rename changes a month's name or a weekday's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RenameKind {
    Month,
    Weekday,
}

/// "From this date, month 8 is called August." The effective date is a calendar date; the name in force on a date is
/// the latest rename at or before it, or the calendar's own name when none applies yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameInput {
    pub kind: RenameKind,
    /// The month number, or the weekday's position in the week (the first is 1).
    pub number: u32,
    pub name: String,
    pub effective: CalendarDate,
    pub note: Option<String>,
}

/// A saved dated rename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatedRename {
    pub id: i64,
    pub kind: RenameKind,
    pub number: u32,
    pub name: String,
    pub effective: CalendarDate,
    pub note: Option<String>,
}

/// The dated renames of this World, in order of kind, number and effective date.
pub fn list_calendar_renames(path: &Path) -> Result<Vec<DatedRename>, EngineError> {
    let conn = connect(path)?;
    read_renames_on(&conn, path)
}

/// Records a dated rename. Refused, and nothing written, when the World has no calendar, the month or weekday does not
/// exist, the name is empty or already used by another month or weekday, or the effective date is not a day of the
/// calendar. Two renames of one month cannot share an effective date.
pub fn add_calendar_rename(path: &Path, input: RenameInput) -> Result<DatedRename, EngineError> {
    let calendar = read_calendar(path)?
        .ok_or_else(|| refuse("This World has no calendar, so nothing can be renamed."))?;
    let renames = list_calendar_renames(path)?;
    let input = RenameInput {
        name: input.name.trim().to_string(),
        note: input
            .note
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty()),
        ..input
    };
    if input.name.is_empty() {
        return Err(refuse("A rename needs a name."));
    }
    let key = input.name.to_lowercase();
    let (count, base_names, kind_word) = match input.kind {
        RenameKind::Month => (
            calendar.months.len() as u32,
            calendar
                .months
                .iter()
                .map(|m| m.name.clone())
                .collect::<Vec<_>>(),
            "month",
        ),
        RenameKind::Weekday => (
            calendar.weekdays.len() as u32,
            calendar.weekdays.clone(),
            "weekday",
        ),
    };
    if input.number == 0 || input.number > count {
        return Err(refuse(format!(
            "The calendar has no {kind_word} {}.",
            input.number
        )));
    }
    let effective = input.effective;
    if input.kind == RenameKind::Month {
        if effective.month == 0 || effective.month > calendar.months.len() as u32 {
            return Err(refuse(format!(
                "The rename's date names month {}, which the calendar does not have.",
                effective.month
            )));
        }
        let longest = days_in_month(&calendar, effective.year, effective.month);
        if effective.day == 0 || effective.day > longest {
            return Err(refuse(format!(
                "The rename's date must have a day between 1 and {longest} for that month."
            )));
        }
    }
    let taken = |name: &String| name.to_lowercase() == key;
    let same_kind_other: Vec<&DatedRename> = renames
        .iter()
        .filter(|r| r.kind == input.kind && r.number != input.number)
        .collect();
    let used_by_base = base_names
        .iter()
        .enumerate()
        .any(|(i, name)| i as u32 + 1 != input.number && taken(name));
    let used_by_rename = same_kind_other.iter().any(|r| taken(&r.name));
    if used_by_base || used_by_rename {
        return Err(refuse(format!(
            "Another {kind_word} is already called {}.",
            input.name
        )));
    }
    if renames
        .iter()
        .any(|r| r.kind == input.kind && r.number == input.number && r.effective == effective)
    {
        return Err(refuse(format!(
            "That {kind_word} already has a rename on that date."
        )));
    }
    let label = format!("Rename {kind_word} {} to {}", input.number, input.name);
    let kind_text = match input.kind {
        RenameKind::Month => "month",
        RenameKind::Weekday => "weekday",
    };
    let id = write_world(path, None, |tx| {
        tx.execute(
            "INSERT INTO calendar_renames (kind, number, name, effective_year, effective_month,
                 effective_day, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                kind_text,
                input.number as i64,
                input.name,
                effective.year,
                effective.month as i64,
                effective.day as i64,
                input.note,
            ],
        )
        .map_err(|e| classify(path, e))?;
        Ok((tx.last_insert_rowid(), label))
    })?;
    list_calendar_renames(path)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| refuse("The rename was not saved."))
}

/// Removes a dated rename. Stored dates are unaffected: they keep their month numbers.
pub fn delete_calendar_rename(path: &Path, id: i64) -> Result<(), EngineError> {
    write_world(path, None, |tx| {
        let removed = tx
            .execute("DELETE FROM calendar_renames WHERE id = ?1", params![id])
            .map_err(|e| classify(path, e))?;
        if removed == 0 {
            return Err(refuse("That rename no longer exists."));
        }
        Ok(((), "Remove a rename".to_string()))
    })
}

pub(crate) fn read_renames_on(
    conn: &rusqlite::Connection,
    path: &Path,
) -> Result<Vec<DatedRename>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, kind, number, name, effective_year, effective_month, effective_day, note
             FROM calendar_renames ORDER BY kind, number, effective_year, effective_month, effective_day, id",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |r| {
            let kind: String = r.get(1)?;
            Ok(DatedRename {
                id: r.get(0)?,
                kind: if kind == "weekday" {
                    RenameKind::Weekday
                } else {
                    RenameKind::Month
                },
                number: r.get::<_, i64>(2)? as u32,
                name: r.get(3)?,
                effective: CalendarDate {
                    year: r.get(4)?,
                    month: r.get::<_, i64>(5)? as u32,
                    day: r.get::<_, i64>(6)? as u32,
                },
                note: r.get(7)?,
            })
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    Ok(rows)
}

/// The name a month or weekday has on a date: the latest rename effective on or before it, else the calendar's own
/// name. A date with no year has no date to compare with, so it shows the calendar's own name.
pub(crate) fn name_in_force(
    calendar: &Calendar,
    renames: &[DatedRename],
    kind: RenameKind,
    number: u32,
    on: Option<CalendarDate>,
) -> Option<String> {
    let base = match kind {
        RenameKind::Month => calendar
            .months
            .get(number.wrapping_sub(1) as usize)
            .map(|m| m.name.clone()),
        RenameKind::Weekday => calendar
            .weekdays
            .get(number.wrapping_sub(1) as usize)
            .cloned(),
    };
    let Some(on) = on else {
        return base;
    };
    renames
        .iter()
        .filter(|r| r.kind == kind && r.number == number && r.effective <= on)
        .max_by_key(|r| r.effective)
        .map(|r| r.name.clone())
        .or(base)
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
             present_day INTEGER NOT NULL,
             enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1))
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
         );
         CREATE TABLE IF NOT EXISTS calendar_renames (
             id INTEGER PRIMARY KEY,
             kind TEXT NOT NULL CHECK (kind IN ('month', 'weekday')),
             number INTEGER NOT NULL CHECK (number >= 1),
             name TEXT NOT NULL,
             effective_year INTEGER NOT NULL,
             effective_month INTEGER NOT NULL CHECK (effective_month >= 1),
             effective_day INTEGER NOT NULL CHECK (effective_day >= 1),
             note TEXT
         );",
    )
    .map_err(|e| classify(path, e))
}
