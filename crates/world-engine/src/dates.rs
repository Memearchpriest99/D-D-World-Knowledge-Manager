//! In-world dates on Event and Period Nodes (ADR 0026, ticket 03). The built-in `Event` and `Period` Labels gate
//! the date fields: only a Node carrying one of them has a date. A date is stored as absolute parts (never as real
//! time), so moving the present date never changes it. Writes go through the shared write path (ADR 0020).

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use crate::calendar::{self, Calendar, CalendarDate};
use crate::eras;
use crate::undo::write_world;
use crate::{classify, connect, EngineError};

/// The built-in Label of a Node that happens on one day (ADR 0026).
pub const EVENT_LABEL: &str = "Event";
/// The built-in Label of a Node that spans a start and an optional end (ADR 0026).
pub const PERIOD_LABEL: &str = "Period";

/// How much of a date is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DatePrecision {
    Day,
    Month,
    Year,
}

/// A date as stored: a year (`None` when the year is unknown), and the month and day the precision asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InWorldDate {
    pub year: Option<i64>,
    pub month: Option<u32>,
    pub day: Option<u32>,
    pub precision: DatePrecision,
    pub about: bool,
}

/// A date as the DM enters it. "N years ago" is resolved by the engine against the present date into an absolute
/// "about" year, so the stored date never depends on the present date afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DateEntry {
    Exact {
        year: Option<i64>,
        month: Option<u32>,
        day: Option<u32>,
        precision: DatePrecision,
        about: bool,
    },
    YearsAgo {
        years: i64,
    },
    /// A month given by its name: either the name it has from the start or any name a dated rename gives it. The
    /// stored date keeps the month number.
    Named {
        year: Option<i64>,
        month_name: String,
        day: Option<u32>,
        precision: DatePrecision,
        about: bool,
    },
}

/// A stored date with its display text, in the Era's notation and the month name in force.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatedView {
    pub date: InWorldDate,
    pub display: String,
}

/// The dates of one Node. `start` is absent when the Node is undated; `end` only exists on a Period; `repeat` only
/// exists on a dated Node that repeats (ADR 0026).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDates {
    pub node_id: i64,
    pub start: Option<DatedView>,
    pub end: Option<DatedView>,
    pub repeat: Option<Repeat>,
}

/// How a dated Node repeats (ADR 0026): every `every_years` years on the month and day of its own date, up to an
/// optional `until` (inclusive). The interval is at least one year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repeat {
    pub every_years: u32,
    pub until: Option<CalendarDate>,
}

/// One occurrence of a repeating (or one-off) Node: its first day and, for a Period, its last day. Computed on
/// demand from the stored date, never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    pub start: CalendarDate,
    pub end: Option<CalendarDate>,
}

/// A dated Node in the order its start falls in the calendar, for lists and the timeline: each start is its first
/// day (a month-precision start sorts at the month's first day), unknown years come after the dated ones, and ties
/// keep a stable order by title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatedNode {
    pub node_id: i64,
    pub title: String,
    /// Whether the Node is an Event (one day) or a Period (spans to its end). Read from its date Label.
    pub kind: DatedKind,
    pub start: DatedView,
    pub end: Option<DatedView>,
    /// The Node's repeat rule, when it repeats (ADR 0026). The Timeline asks for occurrences of repeating Nodes only.
    pub repeat: Option<Repeat>,
}

/// The date Label a dated Node carries (ADR 0026): an Event happens on one day, a Period spans a start and an end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DatedKind {
    Event,
    Period,
}

/// Every Event and Period Node with a start date, in calendar order. The calendar, the renames and the Eras are read
/// once for the whole list.
pub fn list_dated(path: &Path) -> Result<Vec<DatedNode>, EngineError> {
    let conn = connect(path)?;
    let rows: Vec<DatedRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT n.id, n.title,
                        d.start_year, d.start_month, d.start_day, d.start_precision, d.start_about,
                        d.end_year, d.end_month, d.end_day, d.end_precision, d.end_about,
                        d.repeat_every, d.repeat_until_year, d.repeat_until_month, d.repeat_until_day,
                        (SELECT MIN(l.name) FROM node_labels nl JOIN labels l ON l.id = nl.label_id
                         WHERE nl.node_id = n.id AND l.name IN ('Event', 'Period') COLLATE NOCASE)
                 FROM nodes n
                 JOIN node_dates d ON d.node_id = n.id
                 WHERE d.start_precision IS NOT NULL
                   AND EXISTS (SELECT 1 FROM node_labels nl JOIN labels l ON l.id = nl.label_id
                               WHERE nl.node_id = n.id AND l.name IN ('Event', 'Period') COLLATE NOCASE)
                 ORDER BY n.id",
            )
            .map_err(|e| classify(path, e))?;
        let mapped = stmt
            .query_map([], |r| {
                Ok(DatedRow {
                    node_id: r.get(0)?,
                    title: r.get(1)?,
                    start: stored(r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?),
                    end: stored(r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?),
                    repeat: repeat_of(r.get(12)?, r.get(13)?, r.get(14)?, r.get(15)?),
                    label: r.get(16)?,
                })
            })
            .map_err(|e| classify(path, e))?;
        mapped
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| classify(path, e))?
    };
    let context = DateContext::load(&conn, path)?;
    let mut nodes = Vec::new();
    for row in rows {
        // Without a calendar a date has no text, so the Node is left out (as node_dates leaves its date out).
        let Some(start) = row.start.and_then(|date| context.view(date)) else {
            continue;
        };
        let kind = match row.label.as_deref() {
            Some(name) if name.eq_ignore_ascii_case(PERIOD_LABEL) => DatedKind::Period,
            _ => DatedKind::Event,
        };
        nodes.push(DatedNode {
            node_id: row.node_id,
            title: row.title,
            kind,
            start,
            end: row.end.and_then(|date| context.view(date)),
            repeat: row.repeat,
        });
    }
    nodes.sort_by(|a, b| {
        first_key(&a.start.date)
            .cmp(&first_key(&b.start.date))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.node_id.cmp(&b.node_id))
    });
    Ok(nodes)
}

/// Sets the dates of an Event or Period Node. Passing neither clears them. The write is refused, and nothing is
/// written, when the Node carries neither Label, the World has no calendar, or a date does not fit the calendar.
pub fn set_node_dates(
    path: &Path,
    node_id: i64,
    start: Option<DateEntry>,
    end: Option<DateEntry>,
) -> Result<NodeDates, EngineError> {
    let calendar = calendar::read_calendar(path)?
        .ok_or_else(|| refuse("This World has no calendar, so a Node cannot be dated."))?;
    let renames = calendar::read_renames_on(&connect(path)?, path)?;
    let start = start
        .map(|entry| resolve(&calendar, &renames, entry))
        .transpose()?;
    let end = end
        .map(|entry| resolve(&calendar, &renames, entry))
        .transpose()?;
    if let (Some(start), Some(end)) = (start.as_ref(), end.as_ref()) {
        if let (Some(last), Some(first)) = (
            last_day(&calendar, end),
            start.year.map(|_| first_key(start)),
        ) {
            if (last.0, last.1, last.2) < (first.1, first.2, first.3) {
                return Err(refuse("The end is before the start."));
            }
        }
    }
    write_world(path, None, |tx| {
        let (title, label) = dated_label(tx, path, node_id)?;
        if end.is_some() && label != PERIOD_LABEL {
            return Err(refuse(format!(
                "{title} is an Event, which is one day, so it has no end."
            )));
        }
        let row = |date: Option<InWorldDate>| {
            (
                date.and_then(|d| d.year),
                date.and_then(|d| d.month),
                date.and_then(|d| d.day),
                date.map(|d| precision_word(d.precision)),
                date.map_or(0, |d| d.about as i64),
            )
        };
        if start.is_some() && end.is_none() && label == PERIOD_LABEL {
            let repeating: Option<i64> = tx
                .query_row(
                    "SELECT repeat_every FROM node_dates WHERE node_id = ?1",
                    params![node_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| classify(path, e))?
                .flatten();
            if repeating.is_some() {
                return Err(refuse(format!(
                    "{title} repeats, and a repeating Period needs an end. Clear the repeat first."
                )));
            }
        }
        let (sy, sm, sd, sp, sa) = row(start);
        let (ey, em, ed, ep, ea) = row(end);
        tx.execute(
            "INSERT INTO node_dates (node_id, start_year, start_month, start_day, start_precision, start_about,
                 end_year, end_month, end_day, end_precision, end_about)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (node_id) DO UPDATE SET
                 start_year = ?2, start_month = ?3, start_day = ?4, start_precision = ?5, start_about = ?6,
                 end_year = ?7, end_month = ?8, end_day = ?9, end_precision = ?10, end_about = ?11",
            params![node_id, sy, sm, sd, sp, sa, ey, em, ed, ep, ea],
        )
        .map_err(|e| classify(path, e))?;
        if start.is_none() {
            // A Node without a start cannot repeat, so removing the date removes the repeat too.
            tx.execute(
                "UPDATE node_dates SET repeat_every = NULL, repeat_until_year = NULL,
                     repeat_until_month = NULL, repeat_until_day = NULL WHERE node_id = ?1",
                params![node_id],
            )
            .map_err(|e| classify(path, e))?;
        }
        Ok(((), format!("Set the date of {title}")))
    })?;
    node_dates(path, node_id)
}

/// The dates of a Node. Empty when it has none, or when it carries neither Event nor Period.
pub fn node_dates(path: &Path, node_id: i64) -> Result<NodeDates, EngineError> {
    let conn = connect(path)?;
    let row = conn
        .query_row(
            "SELECT start_year, start_month, start_day, start_precision, start_about,
                    end_year, end_month, end_day, end_precision, end_about,
                    repeat_every, repeat_until_year, repeat_until_month, repeat_until_day
             FROM node_dates WHERE node_id = ?1 AND EXISTS (SELECT 1 FROM node_labels nl
                 JOIN labels l ON l.id = nl.label_id
                 WHERE nl.node_id = ?1 AND l.name IN ('Event', 'Period') COLLATE NOCASE)",
            params![node_id],
            |r| {
                Ok((
                    stored(r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?),
                    stored(r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?),
                    repeat_of(r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?),
                ))
            },
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    let (start, end, repeat) = row.unwrap_or((None, None, None));
    let context = DateContext::load(&conn, path)?;
    Ok(NodeDates {
        node_id,
        start: start.and_then(|date| context.view(date)),
        end: end.and_then(|date| context.view(date)),
        repeat,
    })
}

/// The calendar, the renames and the Eras that a date's text reads, loaded once on one connection. A list of dates
/// shares one of these, so it costs one read of each rather than several connections per date.
pub(crate) struct DateContext {
    calendar: Option<Calendar>,
    renames: Vec<calendar::DatedRename>,
    eras: Vec<eras::Era>,
}

impl DateContext {
    /// Reads the calendar, and when there is one, its renames and Eras, all on `conn`.
    pub(crate) fn load(conn: &rusqlite::Connection, path: &Path) -> Result<Self, EngineError> {
        let Some(calendar) = calendar::read_on(conn, path)? else {
            return Ok(DateContext {
                calendar: None,
                renames: Vec::new(),
                eras: Vec::new(),
            });
        };
        Ok(DateContext {
            renames: calendar::read_renames_on(conn, path)?,
            eras: eras::read_on(conn, path)?,
            calendar: Some(calendar),
        })
    }

    /// The stored date with its display text. None when the World has no calendar, as a date has no text without one.
    pub(crate) fn view(&self, date: InWorldDate) -> Option<DatedView> {
        let calendar = self.calendar.as_ref()?;
        Some(DatedView {
            date,
            display: display_text(calendar, &self.renames, &self.eras, date),
        })
    }
}

/// Sets how a dated Node repeats, or stops it when `repeat` is `None`. The Node needs a day-precision start with a
/// known year. A Period repeats only with an end; the repeat's `until` is not before the start. Refused writes
/// change nothing.
pub fn set_node_repeat(
    path: &Path,
    node_id: i64,
    repeat: Option<Repeat>,
) -> Result<NodeDates, EngineError> {
    let calendar = calendar::read_calendar(path)?
        .ok_or_else(|| refuse("This World has no calendar, so a Node cannot repeat."))?;
    if let Some(rule) = repeat {
        if rule.every_years == 0 {
            return Err(refuse(
                "A repeat needs at least one year between occurrences.",
            ));
        }
        if let Some(until) = rule.until {
            check(&calendar, &whole_day(until))?;
        }
    }
    write_world(path, None, |tx| {
        let (title, label) = dated_label(tx, path, node_id)?;
        let (start, end) = stored_dates_in(tx, path, node_id)?;
        let Some(rule) = repeat else {
            tx.execute(
                "UPDATE node_dates SET repeat_every = NULL, repeat_until_year = NULL,
                     repeat_until_month = NULL, repeat_until_day = NULL WHERE node_id = ?1",
                params![node_id],
            )
            .map_err(|e| classify(path, e))?;
            return Ok(((), format!("Stopped the repeat of {title}")));
        };
        let first = match start {
            Some(date) if date.precision == DatePrecision::Day && date.year.is_some() => {
                CalendarDate {
                    year: date.year.unwrap_or_default(),
                    month: date.month.unwrap_or_default(),
                    day: date.day.unwrap_or_default(),
                }
            }
            _ => {
                return Err(refuse(format!(
                    "{title} needs a day-precision date with a year before it can repeat."
                )))
            }
        };
        if label == PERIOD_LABEL && end.is_none() {
            return Err(refuse(format!(
                "{title} is a Period with no end, so it cannot repeat."
            )));
        }
        if rule.until.is_some_and(|until| until < first) {
            return Err(refuse("The repeat ends before the first occurrence."));
        }
        let (uy, um, ud) = match rule.until {
            Some(until) => (Some(until.year), Some(until.month), Some(until.day)),
            None => (None, None, None),
        };
        tx.execute(
            "UPDATE node_dates SET repeat_every = ?2, repeat_until_year = ?3,
                 repeat_until_month = ?4, repeat_until_day = ?5 WHERE node_id = ?1",
            params![node_id, rule.every_years as i64, uy, um, ud],
        )
        .map_err(|e| classify(path, e))?;
        Ok(((), format!("Set the repeat of {title}")))
    })?;
    node_dates(path, node_id)
}

/// The occurrences of a dated Node that overlap the days from `from` to `to` (both inclusive), in calendar order.
/// A repeat is computed from the stored date: every N years on its month and day, skipping a year that has no such
/// day (a leap day), stopping at its `until`. A Period keeps its length, so an occurrence may cross a year boundary.
/// A Node that does not repeat has its own date as its only occurrence, when that date is a day.
pub fn repeat_occurrences(
    path: &Path,
    node_id: i64,
    from: CalendarDate,
    to: CalendarDate,
) -> Result<Vec<Occurrence>, EngineError> {
    let calendar = calendar::read_calendar(path)?
        .ok_or_else(|| refuse("This World has no calendar, so a Node cannot repeat."))?;
    check(&calendar, &whole_day(from))?;
    check(&calendar, &whole_day(to))?;
    let dates = node_dates(path, node_id)?;
    let Some(start) = dates.start.as_ref().map(|v| v.date) else {
        return Ok(Vec::new());
    };
    occurrences_of(
        &calendar,
        start,
        dates.end.as_ref().map(|v| v.date),
        dates.repeat,
        from,
        to,
    )
}

/// The occurrences of every repeating dated Node that overlap the days from `from` to `to`, in one read: the calendar
/// and the stored dates are loaded once. Each entry holds the occurrences of one Node, in calendar order; a Node with
/// none in the range is left out. The same occurrences `repeat_occurrences` gives for each of those Nodes.
pub fn repeat_occurrences_in_range(
    path: &Path,
    from: CalendarDate,
    to: CalendarDate,
) -> Result<Vec<NodeOccurrences>, EngineError> {
    let conn = connect(path)?;
    let calendar = calendar::read_on(&conn, path)?
        .ok_or_else(|| refuse("This World has no calendar, so a Node cannot repeat."))?;
    check(&calendar, &whole_day(from))?;
    check(&calendar, &whole_day(to))?;
    /// A repeating row: its Node, its start and end, and its repeat.
    type RepeatRow = (
        i64,
        Option<InWorldDate>,
        Option<InWorldDate>,
        Option<Repeat>,
    );
    let rows: Vec<RepeatRow> = {
        let mut stmt = conn
            .prepare(
                "SELECT d.node_id, d.start_year, d.start_month, d.start_day, d.start_precision, d.start_about,
                        d.end_year, d.end_month, d.end_day, d.end_precision, d.end_about,
                        d.repeat_every, d.repeat_until_year, d.repeat_until_month, d.repeat_until_day
                 FROM node_dates d WHERE d.start_precision IS NOT NULL AND d.repeat_every IS NOT NULL
                   AND EXISTS (SELECT 1 FROM node_labels nl JOIN labels l ON l.id = nl.label_id
                               WHERE nl.node_id = d.node_id AND l.name IN ('Event', 'Period') COLLATE NOCASE)
                 ORDER BY d.node_id",
            )
            .map_err(|e| classify(path, e))?;
        let mapped = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    stored(r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?),
                    stored(r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?),
                    repeat_of(r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?),
                ))
            })
            .map_err(|e| classify(path, e))?;
        mapped
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| classify(path, e))?
    };
    let mut found = Vec::new();
    for (node_id, start, end, repeat) in rows {
        let Some(start) = start else {
            continue;
        };
        let occurrences = occurrences_of(&calendar, start, end, repeat, from, to)?;
        if !occurrences.is_empty() {
            found.push(NodeOccurrences {
                node_id,
                occurrences,
            });
        }
    }
    Ok(found)
}

/// The occurrences of one dated Node from its stored start and end and its repeat (none for a Node that does not
/// repeat, whose own date is its only occurrence). Pure: the calendar is read by the caller.
fn occurrences_of(
    calendar: &Calendar,
    start: InWorldDate,
    end: Option<InWorldDate>,
    repeat: Option<Repeat>,
    from: CalendarDate,
    to: CalendarDate,
) -> Result<Vec<Occurrence>, EngineError> {
    let (Some(year), Some(month), Some(day)) = (start.year, start.month, start.day) else {
        return Ok(Vec::new());
    };
    if start.precision != DatePrecision::Day {
        return Ok(Vec::new());
    }
    let first = CalendarDate { year, month, day };
    let span = match end {
        Some(end) => {
            let last = last_day(calendar, &end)
                .map(|(y, m, d)| CalendarDate {
                    year: y,
                    month: m,
                    day: d,
                })
                .ok_or_else(|| refuse("The end of a Period needs a known year."))?;
            Some(days_between(calendar, first, last) + 1)
        }
        None => None,
    };
    let every = repeat.map_or(1, |r| r.every_years as i64);
    let until = repeat.and_then(|r| r.until);
    // An occurrence starting before `from.year - span_years` ends before `from`, so the steps before it are skipped.
    // A Node that does not repeat has one step only.
    let mut step = match repeat {
        Some(_) => first_step(first.year, every, from.year, span_years(calendar, span)),
        None => 0,
    };
    let mut found = Vec::new();
    loop {
        let occurrence_year = first.year + step * every;
        if occurrence_year > to.year || (repeat.is_none() && step > 0) {
            break;
        }
        step += 1;
        if day > calendar::days_in_month(calendar, occurrence_year, month) {
            continue;
        }
        let start = CalendarDate {
            year: occurrence_year,
            month,
            day,
        };
        if until.is_some_and(|until| start > until) || start > to {
            break;
        }
        let end = span.map(|days| advance(calendar, start, days - 1));
        if end.unwrap_or(start) < from {
            continue;
        }
        found.push(Occurrence { start, end });
    }
    Ok(found)
}

/// The first step of a repeat (step 0 is the Node's own year) whose occurrence can still reach `target_year`: an
/// occurrence that starts before `target_year - span_years` ends before the target. Integer arithmetic, so a target
/// far from the origin costs no more than a near one.
fn first_step(first_year: i64, every: i64, target_year: i64, span_years: i64) -> i64 {
    let gap = target_year - span_years - first_year;
    if gap <= 0 {
        0
    } else {
        (gap + every - 1) / every
    }
}

/// How many years after its start year an occurrence of `span` days can end, at most. The shortest year sets the
/// bound: a span crosses the most years when those years are the shortest, so `ceil(days / shortest) + 1` covers every
/// case (the extra year is the start's own). Zero for an open end, which occupies its start day only.
fn span_years(calendar: &Calendar, span: Option<i64>) -> i64 {
    let Some(days) = span else {
        return 0;
    };
    let shortest: i64 = calendar
        .months
        .iter()
        .map(|m| i64::from(m.days))
        .sum::<i64>()
        .max(1);
    (days + shortest - 1) / shortest + 1
}

/// The occurrences of a repeat, as stored on a dated Node (ADR 0026). Its own date is the first occurrence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeOccurrences {
    pub node_id: i64,
    pub occurrences: Vec<Occurrence>,
}

/// The stored date parts of one dated row, as `list_dated` reads them.
struct DatedRow {
    node_id: i64,
    title: String,
    start: Option<InWorldDate>,
    end: Option<InWorldDate>,
    repeat: Option<Repeat>,
    label: Option<String>,
}

fn whole_day(date: CalendarDate) -> InWorldDate {
    InWorldDate {
        year: Some(date.year),
        month: Some(date.month),
        day: Some(date.day),
        precision: DatePrecision::Day,
        about: false,
    }
}

fn repeat_of(
    every: Option<i64>,
    until_year: Option<i64>,
    until_month: Option<i64>,
    until_day: Option<i64>,
) -> Option<Repeat> {
    let every_years = every? as u32;
    let until = match (until_year, until_month, until_day) {
        (Some(year), Some(month), Some(day)) => Some(CalendarDate {
            year,
            month: month as u32,
            day: day as u32,
        }),
        _ => None,
    };
    Some(Repeat { every_years, until })
}

/// The stored start and end of a Node, read inside a write.
fn stored_dates_in(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
) -> Result<(Option<InWorldDate>, Option<InWorldDate>), EngineError> {
    let row = tx
        .query_row(
            "SELECT start_year, start_month, start_day, start_precision, start_about,
                    end_year, end_month, end_day, end_precision, end_about
             FROM node_dates WHERE node_id = ?1",
            params![node_id],
            |r| {
                Ok((
                    stored(r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?),
                    stored(r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?),
                ))
            },
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    Ok(row.unwrap_or((None, None)))
}

/// The date `days` days after `date` on `calendar`.
fn advance(calendar: &Calendar, mut date: CalendarDate, mut days: i64) -> CalendarDate {
    loop {
        let left =
            calendar::days_in_month(calendar, date.year, date.month) as i64 - date.day as i64;
        if days <= left {
            date.day = (date.day as i64 + days) as u32;
            return date;
        }
        days -= left + 1;
        date = next_month(calendar, date);
    }
}

/// The number of days from `from` to `to` (zero when they are the same day). `from` must not be after `to`.
fn days_between(calendar: &Calendar, from: CalendarDate, to: CalendarDate) -> i64 {
    let mut cursor = from;
    let mut days = 0;
    while (cursor.year, cursor.month) != (to.year, to.month) {
        days += calendar::days_in_month(calendar, cursor.year, cursor.month) as i64
            - cursor.day as i64
            + 1;
        cursor = next_month(calendar, cursor);
    }
    days + to.day as i64 - cursor.day as i64
}

/// The first day of the month after `date`'s month, wrapping into the next year after the last month.
fn next_month(calendar: &Calendar, date: CalendarDate) -> CalendarDate {
    if date.month as usize >= calendar.months.len() {
        CalendarDate {
            year: date.year + 1,
            month: 1,
            day: 1,
        }
    } else {
        CalendarDate {
            year: date.year,
            month: date.month + 1,
            day: 1,
        }
    }
}

/// The dates of an Edge (ADR 0026, ticket 06): its since and until, each with its display text, and whether its
/// Time State disagrees with them. A current Edge whose until has passed is flagged; nothing is changed for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdgeDates {
    pub edge_id: i64,
    pub since: Option<DatedView>,
    pub until: Option<DatedView>,
    pub time_state_warning: bool,
}

/// Sets the since and until dates of an Edge. Passing neither clears them. The write is refused, and nothing is
/// written, when the World has no calendar, the Edge does not exist, a date does not fit the calendar, or the
/// until falls before the since. An Edge's dates are its own; the Nodes' dates are not touched.
pub fn set_edge_dates(
    path: &Path,
    edge_id: i64,
    since: Option<DateEntry>,
    until: Option<DateEntry>,
) -> Result<EdgeDates, EngineError> {
    let calendar = calendar::read_calendar(path)?
        .ok_or_else(|| refuse("This World has no calendar, so an Edge cannot be dated."))?;
    let renames = calendar::read_renames_on(&connect(path)?, path)?;
    let since = since
        .map(|entry| resolve(&calendar, &renames, entry))
        .transpose()?;
    let until = until
        .map(|entry| resolve(&calendar, &renames, entry))
        .transpose()?;
    if let (Some(since), Some(until)) = (since.as_ref(), until.as_ref()) {
        if since.year.is_some() {
            let first = first_key(since);
            if last_day(&calendar, until).is_some_and(|last| last < (first.1, first.2, first.3)) {
                return Err(refuse("The until is before the since."));
            }
        }
    }
    write_world(path, None, |tx| {
        let predicate: String = tx
            .query_row(
                "SELECT predicate FROM edges WHERE id = ?1",
                params![edge_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| classify(path, e))?
            .ok_or(EngineError::EdgeNotFound(edge_id))?;
        let row = |date: Option<InWorldDate>| {
            (
                date.and_then(|d| d.year),
                date.and_then(|d| d.month),
                date.and_then(|d| d.day),
                date.map(|d| precision_word(d.precision)),
                date.map_or(0, |d| d.about as i64),
            )
        };
        let (sy, sm, sd, sp, sa) = row(since);
        let (uy, um, ud, up, ua) = row(until);
        tx.execute(
            "UPDATE edges SET since_year = ?2, since_month = ?3, since_day = ?4, since_precision = ?5,
                 since_about = ?6, until_year = ?7, until_month = ?8, until_day = ?9, until_precision = ?10,
                 until_about = ?11
             WHERE id = ?1",
            params![edge_id, sy, sm, sd, sp, sa, uy, um, ud, up, ua],
        )
        .map_err(|e| classify(path, e))?;
        Ok(((), format!("Set the dates of Edge {predicate}")))
    })?;
    edge_dates(path, edge_id)
}

/// The dates of an Edge, with the Time State warning. Empty dates when none are set.
pub fn edge_dates(path: &Path, edge_id: i64) -> Result<EdgeDates, EngineError> {
    let conn = connect(path)?;
    let (since, until, time_state) = conn
        .query_row(
            "SELECT since_year, since_month, since_day, since_precision, since_about,
                    until_year, until_month, until_day, until_precision, until_about, time_state
             FROM edges WHERE id = ?1",
            params![edge_id],
            |r| edge_date_row(r, 0),
        )
        .optional()
        .map_err(|e| classify(path, e))?
        .ok_or(EngineError::EdgeNotFound(edge_id))?;
    let calendar = calendar::read_calendar(path)?;
    edge_dates_view(path, calendar.as_ref(), edge_id, since, until, &time_state)
}

/// The dates of every Edge of a Node, in one read: the Edges list asks once per Node, not once per Edge. Each entry
/// is what `edge_dates` returns for that Edge. Refuses an unknown Node.
pub fn edge_dates_of_node(path: &Path, node_id: i64) -> Result<Vec<EdgeDates>, EngineError> {
    let conn = connect(path)?;
    crate::require_node(&conn, path, node_id)?;
    let rows = {
        let mut stmt = conn
            .prepare(
                "SELECT id, since_year, since_month, since_day, since_precision, since_about,
                        until_year, until_month, until_day, until_precision, until_about, time_state
                 FROM edges WHERE source = ?1 OR target = ?1 ORDER BY id",
            )
            .map_err(|e| classify(path, e))?;
        let mapped = stmt
            .query_map(params![node_id], |r| {
                Ok((r.get::<_, i64>(0)?, edge_date_row(r, 1)?))
            })
            .map_err(|e| classify(path, e))?;
        mapped
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| classify(path, e))?
    };
    let calendar = calendar::read_calendar(path)?;
    rows.into_iter()
        .map(|(edge_id, (since, until, time_state))| {
            edge_dates_view(path, calendar.as_ref(), edge_id, since, until, &time_state)
        })
        .collect()
}

/// The stored dates and Time State of one Edge row, in the column order of the edge date reads.
/// `first` is the column the date columns start at (the batch read selects the Edge id before them).
fn edge_date_row(
    r: &rusqlite::Row,
    first: usize,
) -> rusqlite::Result<(Option<InWorldDate>, Option<InWorldDate>, String)> {
    let c = |k: usize| first + k;
    Ok((
        stored(
            r.get(c(0))?,
            r.get(c(1))?,
            r.get(c(2))?,
            r.get(c(3))?,
            r.get(c(4))?,
        ),
        stored(
            r.get(c(5))?,
            r.get(c(6))?,
            r.get(c(7))?,
            r.get(c(8))?,
            r.get(c(9))?,
        ),
        r.get::<_, String>(c(10))?,
    ))
}

/// Shapes one Edge's stored dates for the wire: display text against the calendar, and the Time State warning.
fn edge_dates_view(
    path: &Path,
    calendar: Option<&Calendar>,
    edge_id: i64,
    since: Option<InWorldDate>,
    until: Option<InWorldDate>,
    time_state: &str,
) -> Result<EdgeDates, EngineError> {
    let view = |date: Option<InWorldDate>| -> Result<Option<DatedView>, EngineError> {
        match (date, calendar) {
            (Some(date), Some(calendar)) => Ok(Some(DatedView {
                date,
                display: display_of(path, calendar, date)?,
            })),
            _ => Ok(None),
        }
    };
    let time_state_warning = match (calendar, until.as_ref()) {
        (Some(calendar), Some(until)) => {
            let present = &calendar.present;
            time_state == "current"
                && last_day(calendar, until)
                    .is_some_and(|last| last < (present.year, present.month, present.day))
        }
        _ => false,
    };
    Ok(EdgeDates {
        edge_id,
        since: view(since)?,
        until: view(until)?,
        time_state_warning,
    })
}

/// Schema version 15, Edge dates (ticket 06): the since and until columns on `edges`, added to the same step as the
/// calendar. Idempotent: a column that is already there is left as it is.
fn add_edge_date_columns(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    for column in EDGE_DATE_COLUMNS {
        let name = column.split(' ').next().unwrap_or(column);
        let present: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('edges') WHERE name = ?1",
                params![name],
                |r| r.get(0),
            )
            .map_err(|e| classify(path, e))?;
        if present == 0 {
            tx.execute_batch(&format!("ALTER TABLE edges ADD COLUMN {column};"))
                .map_err(|e| classify(path, e))?;
        }
    }
    Ok(())
}

/// The ten Edge date columns, in the order the frozen schema 15 fixture adds them.
const EDGE_DATE_COLUMNS: [&str; 10] = [
    "since_year INTEGER",
    "since_month INTEGER",
    "since_day INTEGER",
    "since_precision TEXT CHECK (since_precision IN ('day', 'month', 'year'))",
    "since_about INTEGER NOT NULL DEFAULT 0 CHECK (since_about IN (0, 1))",
    "until_year INTEGER",
    "until_month INTEGER",
    "until_day INTEGER",
    "until_precision TEXT CHECK (until_precision IN ('day', 'month', 'year'))",
    "until_about INTEGER NOT NULL DEFAULT 0 CHECK (until_about IN (0, 1))",
];

pub(crate) fn stored(
    year: Option<i64>,
    month: Option<u32>,
    day: Option<u32>,
    precision: Option<String>,
    about: i64,
) -> Option<InWorldDate> {
    let precision = match precision?.as_str() {
        "day" => DatePrecision::Day,
        "month" => DatePrecision::Month,
        _ => DatePrecision::Year,
    };
    Some(InWorldDate {
        year,
        month,
        day,
        precision,
        about: about != 0,
    })
}

fn precision_word(precision: DatePrecision) -> &'static str {
    match precision {
        DatePrecision::Day => "day",
        DatePrecision::Month => "month",
        DatePrecision::Year => "year",
    }
}

fn refuse(reason: impl Into<String>) -> EngineError {
    EngineError::InvalidDate(reason.into())
}

/// The Node's title and its date Label (`Event` or `Period`). Refuses a Node that carries neither.
fn dated_label(
    tx: &Transaction,
    path: &Path,
    node_id: i64,
) -> Result<(String, String), EngineError> {
    let title: String = tx
        .query_row(
            "SELECT title FROM nodes WHERE id = ?1",
            params![node_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| classify(path, e))?
        .ok_or(EngineError::NodeNotFound(node_id))?;
    let label: Option<String> = tx
        .query_row(
            "SELECT l.name FROM node_labels nl JOIN labels l ON l.id = nl.label_id
             WHERE nl.node_id = ?1 AND l.name IN ('Event', 'Period') COLLATE NOCASE
             ORDER BY l.name LIMIT 1",
            params![node_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| classify(path, e))?;
    match label {
        Some(name) if name.eq_ignore_ascii_case(PERIOD_LABEL) => {
            Ok((title, PERIOD_LABEL.to_string()))
        }
        Some(_) => Ok((title, EVENT_LABEL.to_string())),
        None => Err(EngineError::NotDatable(node_id)),
    }
}

/// Turns what the DM entered into a stored date, checked against the calendar. "N years ago" becomes an absolute
/// "about" year counted from the present date; nothing about it refers to the present date afterwards.
fn resolve(
    calendar: &Calendar,
    renames: &[calendar::DatedRename],
    entry: DateEntry,
) -> Result<InWorldDate, EngineError> {
    match entry {
        DateEntry::Named {
            year,
            month_name,
            day,
            precision,
            about,
        } => {
            let month = month_number_for_name(calendar, renames, &month_name)?;
            resolve(
                calendar,
                renames,
                DateEntry::Exact {
                    year,
                    month: Some(month),
                    day,
                    precision,
                    about,
                },
            )
        }
        DateEntry::Exact {
            year,
            month,
            day,
            precision,
            about,
        } => {
            let date = InWorldDate {
                year,
                month: if precision == DatePrecision::Year {
                    None
                } else {
                    month
                },
                day: if precision == DatePrecision::Day {
                    day
                } else {
                    None
                },
                precision,
                about,
            };
            check(calendar, &date)?;
            Ok(date)
        }
        DateEntry::YearsAgo { years } => {
            if years < 0 {
                return Err(refuse("Years ago must be zero or more."));
            }
            Ok(InWorldDate {
                year: Some(calendar.present.year - years),
                month: None,
                day: None,
                precision: DatePrecision::Year,
                about: true,
            })
        }
    }
}

/// The month number a name stands for: any name the month has had, the calendar's own or a dated rename's, ignoring
/// case. Names are unique across the calendar, so at most one month matches.
fn month_number_for_name(
    calendar: &Calendar,
    renames: &[calendar::DatedRename],
    name: &str,
) -> Result<u32, EngineError> {
    let key = name.trim().to_lowercase();
    calendar
        .months
        .iter()
        .enumerate()
        .map(|(index, month)| (index as u32 + 1, month.name.as_str()))
        .find(|(number, base)| {
            base.to_lowercase() == key
                || renames.iter().any(|r| {
                    r.kind == calendar::RenameKind::Month
                        && r.number == *number
                        && r.name.to_lowercase() == key
                })
        })
        .map(|(number, _)| number)
        .ok_or_else(|| refuse(format!("The calendar has no month called {name}.")))
}

/// Checks a date's parts against the precision and the calendar. A year-precision date has no month or day.
pub(crate) fn check(calendar: &Calendar, date: &InWorldDate) -> Result<(), EngineError> {
    match date.precision {
        DatePrecision::Year if date.year.is_none() => {
            return Err(refuse("A date given to the year needs a year."))
        }
        DatePrecision::Month if date.month.is_none() => {
            return Err(refuse("A month-precision date needs a month."))
        }
        DatePrecision::Day if date.month.is_none() || date.day.is_none() => {
            return Err(refuse("A day-precision date needs a month and a day."))
        }
        _ => {}
    }
    let Some(month) = date.month else {
        return Ok(());
    };
    let Some(named) = calendar.months.get(month.wrapping_sub(1) as usize) else {
        return Err(refuse(format!("The calendar has no month {month}.")));
    };
    let Some(day) = date.day else {
        return Ok(());
    };
    let longest = match date.year {
        Some(year) => calendar::days_in_month(calendar, year, month),
        None => match calendar.leap {
            Some(rule) if rule.month == month => named.days + rule.days,
            _ => named.days,
        },
    };
    if day == 0 || day > longest {
        return Err(refuse(format!(
            "{day} is not a day of {}; it has {longest}.",
            named.name
        )));
    }
    Ok(())
}

/// The first day a date covers, for ordering. Unknown years sort after every dated year.
fn first_key(date: &InWorldDate) -> (u8, i64, u32, u32) {
    match date.year {
        None => (1, 0, date.month.unwrap_or(1), date.day.unwrap_or(1)),
        Some(year) => (
            0,
            year,
            date.month.unwrap_or(1),
            match date.precision {
                DatePrecision::Day => date.day.unwrap_or(1),
                _ => 1,
            },
        ),
    }
}

/// The last day a date covers, for checking that a Period does not end before it starts.
fn last_day(calendar: &Calendar, date: &InWorldDate) -> Option<(i64, u32, u32)> {
    let year = date.year?;
    let month = match date.precision {
        DatePrecision::Year => calendar.months.len() as u32,
        _ => date.month?,
    };
    let day = match date.precision {
        DatePrecision::Day => date.day?,
        _ => calendar::days_in_month(calendar, year, month),
    };
    Some((year, month, day))
}

/// The text a date shows: its precision, "about" when set, the month name in force, and the year in the Era's
/// primary notation (or as a plain number when no Epoch applies).
fn display_of(path: &Path, calendar: &Calendar, date: InWorldDate) -> Result<String, EngineError> {
    let conn = connect(path)?;
    let renames = calendar::read_renames_on(&conn, path)?;
    let eras = eras::read_on(&conn, path)?;
    Ok(display_text(calendar, &renames, &eras, date))
}

/// The display text of a date, from the calendar, the renames and the Eras already loaded (see `DateContext`).
fn display_text(
    calendar: &Calendar,
    renames: &[calendar::DatedRename],
    eras: &[eras::Era],
    date: InWorldDate,
) -> String {
    let month_name = match date.month {
        Some(month) => calendar::name_in_force(
            calendar,
            renames,
            calendar::RenameKind::Month,
            month,
            date.year.map(|year| CalendarDate {
                year,
                month,
                day: date.day.unwrap_or(1),
            }),
        ),
        None => None,
    };
    let year_text = match date.year {
        Some(year) => {
            let probe = CalendarDate {
                year,
                month: date.month.unwrap_or(1),
                day: date.day.unwrap_or(1),
            };
            eras::notations_in(eras, probe)
                .first()
                .map(|n| n.text.clone())
                .unwrap_or_else(|| year.to_string())
        }
        None => String::new(),
    };
    let mut head = Vec::new();
    if date.precision == DatePrecision::Day {
        head.extend(date.day.map(|d| d.to_string()));
    }
    if date.precision != DatePrecision::Year {
        head.extend(month_name);
    }
    let mut text = head.join(" ");
    if date.year.is_some() {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&year_text);
    } else {
        text.push_str(", year unknown");
    }
    if date.about {
        text = format!("about {text}");
    }
    text
}

/// Schema version 15: the date table and the built-in Event and Period Labels (ADR 0026). Adds the Labels by name
/// (a custom Label of either name, ignoring case, is adopted with its Nodes).
pub(crate) fn upgrade_14_to_15(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS node_dates (
             node_id INTEGER PRIMARY KEY REFERENCES nodes(id) ON DELETE CASCADE,
             start_year INTEGER,
             start_month INTEGER,
             start_day INTEGER,
             start_precision TEXT CHECK (start_precision IN ('day', 'month', 'year')),
             start_about INTEGER NOT NULL DEFAULT 0 CHECK (start_about IN (0, 1)),
             end_year INTEGER,
             end_month INTEGER,
             end_day INTEGER,
             end_precision TEXT CHECK (end_precision IN ('day', 'month', 'year')),
             end_about INTEGER NOT NULL DEFAULT 0 CHECK (end_about IN (0, 1)),
             repeat_every INTEGER CHECK (repeat_every IS NULL OR repeat_every >= 1),
             repeat_until_year INTEGER,
             repeat_until_month INTEGER,
             repeat_until_day INTEGER
         );",
    )
    .map_err(|e| classify(path, e))?;
    for name in [EVENT_LABEL, PERIOD_LABEL] {
        tx.execute(
            "UPDATE labels SET name = ?1, builtin = 1 WHERE name = ?1 COLLATE NOCASE",
            params![name],
        )
        .map_err(|e| classify(path, e))?;
        tx.execute(
            "INSERT INTO labels (name, builtin)
             SELECT ?1, 1 WHERE NOT EXISTS (SELECT 1 FROM labels WHERE name = ?1 COLLATE NOCASE)",
            params![name],
        )
        .map_err(|e| classify(path, e))?;
    }
    add_edge_date_columns(tx, path)
}

/// The dates of a World that the "as of a date" view reads (ADR 0031, ticket 12), loaded with the cached graph so
/// the filter is pure in memory. Absent when the World has no calendar.
#[derive(Debug, Clone)]
pub(crate) struct Timeline {
    calendar: Calendar,
    /// Since and until of every Edge that has either.
    edges: HashMap<i64, (Option<InWorldDate>, Option<InWorldDate>)>,
    /// Start, end and repeat of every dated Event or Period Node.
    nodes: HashMap<i64, (InWorldDate, Option<InWorldDate>, Option<Repeat>)>,
}

/// The Nodes and Edges the "View as" audience and the "as of" date leave out (ghosting asks for these). Serialised
/// camelCase, like its neighbours on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AsOfHidden {
    pub node_ids: Vec<i64>,
    pub edge_ids: Vec<i64>,
}

/// Reads the World's dates for the as-of view, or None when the World has no calendar.
pub(crate) fn load_timeline(
    conn: &rusqlite::Connection,
    path: &Path,
) -> Result<Option<Timeline>, EngineError> {
    let Some(calendar) = calendar::read_on(conn, path)? else {
        return Ok(None);
    };
    let mut edges = HashMap::new();
    let mut stmt = conn
        .prepare(
            "SELECT id, since_year, since_month, since_day, since_precision, since_about,
                    until_year, until_month, until_day, until_precision, until_about
             FROM edges WHERE since_precision IS NOT NULL OR until_precision IS NOT NULL",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                stored(r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?),
                stored(r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?),
            ))
        })
        .map_err(|e| classify(path, e))?;
    for row in rows {
        let (id, since, until) = row.map_err(|e| classify(path, e))?;
        edges.insert(id, (since, until));
    }
    drop(stmt);
    let mut nodes = HashMap::new();
    let mut stmt = conn
        .prepare(
            "SELECT d.node_id, d.start_year, d.start_month, d.start_day, d.start_precision, d.start_about,
                    d.end_year, d.end_month, d.end_day, d.end_precision, d.end_about,
                    d.repeat_every, d.repeat_until_year, d.repeat_until_month, d.repeat_until_day
             FROM node_dates d WHERE d.start_precision IS NOT NULL
               AND EXISTS (SELECT 1 FROM node_labels nl JOIN labels l ON l.id = nl.label_id
                           WHERE nl.node_id = d.node_id AND l.name IN ('Event', 'Period') COLLATE NOCASE)",
        )
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                stored(r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?),
                stored(r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?),
                repeat_of(r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?),
            ))
        })
        .map_err(|e| classify(path, e))?;
    for row in rows {
        let (id, start, end, repeat) = row.map_err(|e| classify(path, e))?;
        if let Some(start) = start {
            nodes.insert(id, (start, end, repeat));
        }
    }
    Ok(Some(Timeline {
        calendar,
        edges,
        nodes,
    }))
}

/// The first day of a date, or None when its year is unknown (such an end is open).
fn start_key(date: &InWorldDate) -> Option<(i64, u32, u32)> {
    let (unknown, year, month, day) = first_key(date);
    (unknown == 0).then_some((year, month, day))
}

fn at_key(date: CalendarDate) -> (i64, u32, u32) {
    (date.year, date.month, date.day)
}

impl Timeline {
    fn last_key(&self, date: &InWorldDate) -> Option<(i64, u32, u32)> {
        last_day(&self.calendar, date)
    }

    /// An Edge shows when its since is on or before the date and its until on or after it. An open end is open.
    pub(crate) fn edge_visible(&self, edge_id: i64, at: CalendarDate) -> bool {
        let Some((since, until)) = self.edges.get(&edge_id) else {
            return true;
        };
        let after_since = since
            .as_ref()
            .and_then(start_key)
            .is_none_or(|first| at_key(at) >= first);
        let before_until = until
            .as_ref()
            .and_then(|u| self.last_key(u))
            .is_none_or(|last| at_key(at) <= last);
        after_since && before_until
    }

    /// An Event is hidden after the date, a Period when it does not cover the date. Other Nodes always show.
    pub(crate) fn node_visible(&self, node_id: i64, at: CalendarDate) -> bool {
        let Some((start, end, repeat)) = self.nodes.get(&node_id) else {
            return true;
        };
        let Some(first) = start_key(start) else {
            return true;
        };
        if at_key(at) < first {
            return false;
        }
        match (end, repeat) {
            (None, _) => true,
            (Some(end), Some(rule)) => self.repeat_covers(start, Some(end), *rule, at),
            (Some(end), None) => self.last_key(end).is_none_or(|last| at_key(at) <= last),
        }
    }

    /// Whether some occurrence of a repeating Period covers the date. Occurrences start on the start's month and
    /// day every N years, up to the repeat's until; an occurrence with no known end is open.
    fn repeat_covers(
        &self,
        start: &InWorldDate,
        end: Option<&InWorldDate>,
        rule: Repeat,
        at: CalendarDate,
    ) -> bool {
        let (Some(year), Some(month), Some(day)) = (start.year, start.month, start.day) else {
            return true;
        };
        let first = CalendarDate { year, month, day };
        let span = end.and_then(|e| self.last_key(e)).map(|(ey, em, ed)| {
            days_between(
                &self.calendar,
                first,
                CalendarDate {
                    year: ey,
                    month: em,
                    day: ed,
                },
            ) + 1
        });
        let every = i64::from(rule.every_years.max(1));
        // An open end (no known last day) is open from its first occurrence on, so every step is read from the first.
        let mut step = match span {
            Some(days) => first_step(year, every, at.year, span_years(&self.calendar, Some(days))),
            None => 0,
        };
        loop {
            let occurrence_year = year + step * every;
            if occurrence_year > at.year {
                return false;
            }
            step += 1;
            if day > calendar::days_in_month(&self.calendar, occurrence_year, month) {
                continue;
            }
            let from = CalendarDate {
                year: occurrence_year,
                month,
                day,
            };
            if rule.until.is_some_and(|until| from > until) {
                return false;
            }
            let to = match span {
                Some(days) => advance(&self.calendar, from, days - 1),
                None => return at_key(at) >= at_key(from),
            };
            if at_key(from) <= at_key(at) && at_key(at) <= at_key(to) {
                return true;
            }
        }
    }
}
