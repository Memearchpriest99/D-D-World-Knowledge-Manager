//! In-world dates on Event and Period Nodes (ADR 0026, ticket 03). The built-in `Event` and `Period` Labels gate
//! the date fields: only a Node carrying one of them has a date. A date is stored as absolute parts (never as real
//! time), so moving the present date never changes it. Writes go through the shared write path (ADR 0020).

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

/// The dates of one Node. `start` is absent when the Node is undated; `end` only exists on a Period.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDates {
    pub node_id: i64,
    pub start: Option<DatedView>,
    pub end: Option<DatedView>,
}

/// A dated Node in the order its start falls in the calendar, for lists and the timeline: each start is its first
/// day (a month-precision start sorts at the month's first day), unknown years come after the dated ones, and ties
/// keep a stable order by title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatedNode {
    pub node_id: i64,
    pub title: String,
    pub start: DatedView,
    pub end: Option<DatedView>,
}

/// Every Event and Period Node with a start date, in calendar order.
pub fn list_dated(path: &Path) -> Result<Vec<DatedNode>, EngineError> {
    let conn = connect(path)?;
    let mut stmt = conn
        .prepare(
            "SELECT n.id, n.title FROM nodes n
             JOIN node_dates d ON d.node_id = n.id
             WHERE d.start_precision IS NOT NULL
               AND EXISTS (SELECT 1 FROM node_labels nl JOIN labels l ON l.id = nl.label_id
                           WHERE nl.node_id = n.id AND l.name IN ('Event', 'Period') COLLATE NOCASE)
             ORDER BY n.id",
        )
        .map_err(|e| classify(path, e))?;
    let rows: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| classify(path, e))?;
    drop(stmt);
    let mut nodes = Vec::new();
    for (node_id, title) in rows {
        let dates = node_dates(path, node_id)?;
        if let Some(start) = dates.start {
            nodes.push(DatedNode {
                node_id,
                title,
                start,
                end: dates.end,
            });
        }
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
                    end_year, end_month, end_day, end_precision, end_about
             FROM node_dates WHERE node_id = ?1 AND EXISTS (SELECT 1 FROM node_labels nl
                 JOIN labels l ON l.id = nl.label_id
                 WHERE nl.node_id = ?1 AND l.name IN ('Event', 'Period') COLLATE NOCASE)",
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
    let (start, end) = row.unwrap_or((None, None));
    let calendar = calendar::read_calendar(path)?;
    let view = |date: Option<InWorldDate>| -> Result<Option<DatedView>, EngineError> {
        match (date, calendar.as_ref()) {
            (Some(date), Some(calendar)) => Ok(Some(DatedView {
                date,
                display: display_of(path, calendar, date)?,
            })),
            _ => Ok(None),
        }
    };
    Ok(NodeDates {
        node_id,
        start: view(start)?,
        end: view(end)?,
    })
}

fn stored(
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
fn check(calendar: &Calendar, date: &InWorldDate) -> Result<(), EngineError> {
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
        DatePrecision::Year => 12,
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
    let renames = calendar::read_renames_on(&connect(path)?, path)?;
    let month_name = match date.month {
        Some(month) => calendar::name_in_force(
            calendar,
            &renames,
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
            eras::notations_for_date(path, probe)?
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
    Ok(text)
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
             end_about INTEGER NOT NULL DEFAULT 0 CHECK (end_about IN (0, 1))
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
    Ok(())
}
