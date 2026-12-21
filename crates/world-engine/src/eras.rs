//! Eras and Epochs (ADR 0026, ticket 02). An Era is a named span of the calendar that begins at a boundary date
//! (the first Era is open at the start). A boundary can be marked an Epoch, and years then count from it. The Era of
//! a date is derived from the boundaries, never stored. Writes go through the shared write path (ADR 0020).

use std::path::Path;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};

use crate::calendar::{self, Calendar, CalendarDate};
use crate::undo::write_world;
use crate::{classify, connect, EngineError};

/// Which notation of an Era leads: counted forward from its starting Epoch ("after") or back from the Epoch that
/// ends it ("before").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotationKind {
    #[default]
    After,
    Before,
}

/// A boundary as the DM gives it. A year alone means that year's first day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EraStart {
    pub year: i64,
    pub month: Option<u32>,
    pub day: Option<u32>,
}

/// An Epoch marked on a boundary. Labels left out get the defaults "BE<n>" and "AE<n>", where n counts Epochs in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpochInput {
    pub before_label: Option<String>,
    pub after_label: Option<String>,
    /// Whether the Epoch's own year is numbered 0 when counting after it.
    pub year_zero: bool,
}

/// An Era as the DM enters it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EraInput {
    pub name: String,
    /// Left out for the first Era only.
    pub start: Option<EraStart>,
    /// An Epoch on this Era's starting boundary.
    pub epoch: Option<EpochInput>,
    pub primary: NotationKind,
    /// A one-line hook for the Era. Blank counts as none.
    pub hook: Option<String>,
    /// Flags the Era as secret for display: its span and name stay visible.
    pub secret: bool,
    /// What really happened in the Era. Kept out of public retrieval text (ADR 0012). Blank counts as none.
    pub dm_secret: Option<String>,
}

/// An Epoch as saved, with both labels filled in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Epoch {
    pub before_label: String,
    pub after_label: String,
    pub year_zero: bool,
}

/// One notation of a date: a year counted from an Epoch, such as "12 AE1".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notation {
    pub kind: NotationKind,
    pub text: String,
}

/// An Era as saved. `position` is its place in the list (the first is 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Era {
    pub position: u32,
    pub name: String,
    /// The first day of the Era. `None` only for the first Era.
    pub start: Option<CalendarDate>,
    pub epoch: Option<Epoch>,
    pub primary: NotationKind,
    pub hook: Option<String>,
    pub secret: bool,
    pub dm_secret: Option<String>,
}

/// Saves the whole Era list, replacing the earlier one. A list that is not valid is refused and nothing is written.
pub fn save_eras(path: &Path, eras: Vec<EraInput>) -> Result<Vec<Era>, EngineError> {
    validate(path, &eras)?;
    let mut epoch_count = 0;
    let saved: Vec<Era> = eras
        .into_iter()
        .enumerate()
        .map(|(index, input)| {
            let epoch = input.epoch.map(|given| {
                epoch_count += 1;
                Epoch {
                    before_label: given
                        .before_label
                        .map(|l| l.trim().to_string())
                        .unwrap_or_else(|| format!("BE{epoch_count}")),
                    after_label: given
                        .after_label
                        .map(|l| l.trim().to_string())
                        .unwrap_or_else(|| format!("AE{epoch_count}")),
                    year_zero: given.year_zero,
                }
            });
            Era {
                position: index as u32 + 1,
                name: input.name,
                start: input.start.map(resolve_start),
                epoch,
                primary: input.primary,
                hook: input
                    .hook
                    .map(|h| h.trim().to_string())
                    .filter(|h| !h.is_empty()),
                secret: input.secret,
                dm_secret: input
                    .dm_secret
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            }
        })
        .collect();
    write_world(path, None, |tx| {
        write_rows(tx, path, &saved)?;
        Ok(((), "Set the Eras".to_string()))
    })?;
    list_eras(path)
}

/// Deletes one Era. Its span goes to the Era before it; deleting the first Era makes the next one open at the start.
/// The last Era cannot be deleted, because every date needs an Era.
pub fn delete_era(path: &Path, position: u32) -> Result<Vec<Era>, EngineError> {
    write_world(path, None, |tx| {
        let mut eras = read_on(tx, path)?;
        let index = eras
            .iter()
            .position(|era| era.position == position)
            .ok_or_else(|| refuse(format!("There is no Era number {position}.")))?;
        if eras.len() == 1 {
            return Err(refuse(
                "Every date needs an Era, so the last Era cannot be deleted.",
            ));
        }
        let removed = eras.remove(index);
        if index == 0 {
            // The next Era is open at the start now: its boundary went with the Era that was deleted.
            eras[0].start = None;
            eras[0].epoch = None;
        }
        write_rows(tx, path, &eras)?;
        Ok(((), format!("Delete the Era {}", removed.name)))
    })?;
    list_eras(path)
}

/// Writes the Era list in place of the stored one. Positions follow the list.
fn write_rows(tx: &Transaction, path: &Path, eras: &[Era]) -> Result<(), EngineError> {
    tx.execute("DELETE FROM eras", [])
        .map_err(|e| classify(path, e))?;
    for (index, era) in eras.iter().enumerate() {
        let start = era.start;
        tx.execute(
            "INSERT INTO eras (position, name, start_year, start_month, start_day, primary_kind,
                 epoch, before_label, after_label, year_zero, hook, secret, dm_secret)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                index as i64 + 1,
                era.name,
                start.map(|s| s.year),
                start.map(|s| s.month as i64),
                start.map(|s| s.day as i64),
                match era.primary {
                    NotationKind::After => "after",
                    NotationKind::Before => "before",
                },
                era.epoch.is_some() as i64,
                era.epoch.as_ref().map(|e| e.before_label.clone()),
                era.epoch.as_ref().map(|e| e.after_label.clone()),
                era.epoch.as_ref().map(|e| e.year_zero as i64).unwrap_or(0),
                era.hook,
                era.secret as i64,
                era.dm_secret,
            ],
        )
        .map_err(|e| classify(path, e))?;
    }
    Ok(())
}

/// The text of an Era that may go into retrieval (the assistant's context, ADR 0012): its name and hook, and its
/// DM Secret only when `include_secrets` is on. The DM Secret never appears otherwise.
pub fn era_retrieval_text(era: &Era, include_secrets: bool) -> String {
    let mut text = era.name.clone();
    if let Some(hook) = &era.hook {
        text.push_str(": ");
        text.push_str(hook);
    }
    if include_secrets {
        if let Some(secret) = &era.dm_secret {
            text.push_str(" DM Secrets: ");
            text.push_str(secret);
        }
    }
    text
}

/// The Eras in order. Empty when the World has none.
pub fn list_eras(path: &Path) -> Result<Vec<Era>, EngineError> {
    let conn = connect(path)?;
    read_on(&conn, path)
}

/// The notations of a date, primary first, at most two. The Era of the date is derived from the boundaries.
/// The Era's own Epoch counts forward from its start ("after"); the Epoch that ends the Era counts back from
/// its start year ("before"), and gives no "before" notation in its own year.
pub fn notations_for_date(path: &Path, date: CalendarDate) -> Result<Vec<Notation>, EngineError> {
    let eras = list_eras(path)?;
    Ok(notations_in(&eras, date))
}

/// The notations of a date among Eras already loaded (`notations_for_date` reads them first). Pure.
pub(crate) fn notations_in(eras: &[Era], date: CalendarDate) -> Vec<Notation> {
    let Some(index) = index_of(eras, date) else {
        return Vec::new();
    };
    let era = &eras[index];
    let mut after = None;
    if let (Some(start), Some(epoch)) = (era.start, &era.epoch) {
        let zero = if epoch.year_zero { 0 } else { 1 };
        let n = date.year - start.year + zero;
        after = Some(Notation {
            kind: NotationKind::After,
            text: format!("{n} {}", epoch.after_label),
        });
    }
    let mut before = None;
    if let Some(next) = eras.get(index + 1) {
        if let (Some(start), Some(epoch)) = (next.start, &next.epoch) {
            if date.year < start.year {
                before = Some(Notation {
                    kind: NotationKind::Before,
                    text: format!("{} {}", start.year - date.year, epoch.before_label),
                });
            }
        }
    }
    let mut notations: Vec<Notation> = [after, before].into_iter().flatten().collect();
    notations.sort_by_key(|n| n.kind != era.primary);
    notations
}

/// The position in `eras` of the Era a date falls in: the last one that has begun by then.
fn index_of(eras: &[Era], date: CalendarDate) -> Option<usize> {
    if eras.is_empty() {
        return None;
    }
    let mut found = 0;
    for (index, era) in eras.iter().enumerate().skip(1) {
        if era.start.is_some_and(|start| start <= date) {
            found = index;
        }
    }
    Some(found)
}

/// The Era a date falls in, derived from the boundaries. `None` when the World has no Eras.
pub fn era_of(path: &Path, date: CalendarDate) -> Result<Option<Era>, EngineError> {
    // Starts are strictly increasing, so the Era of a date is the last one that has begun by then.
    let eras = list_eras(path)?;
    Ok(index_of(&eras, date).map(|index| eras[index].clone()))
}

fn refuse(reason: impl Into<String>) -> EngineError {
    EngineError::InvalidEra(reason.into())
}

/// Checks the Era list. Nothing is written when this fails.
fn validate(path: &Path, eras: &[EraInput]) -> Result<(), EngineError> {
    if let Some(first) = eras.first() {
        if first.start.is_some() {
            return Err(refuse(
                "The first Era is open at the start, so it takes no start date.",
            ));
        }
        if first.epoch.is_some() {
            return Err(refuse(
                "The first Era has no boundary, so it cannot be an Epoch.",
            ));
        }
    }
    for era in eras {
        if let Some(hook) = era.hook.as_deref().map(str::trim) {
            if hook.contains('\n') || hook.contains('\r') {
                return Err(refuse(format!(
                    "The hook on the Era {} must be one line.",
                    era.name
                )));
            }
            if hook.chars().count() > crate::HOOK_LIMIT {
                return Err(refuse(format!(
                    "The hook on the Era {} is longer than {} characters.",
                    era.name,
                    crate::HOOK_LIMIT
                )));
            }
        }
        if let Some(epoch) = &era.epoch {
            let blank = [&epoch.before_label, &epoch.after_label]
                .iter()
                .any(|label| label.as_deref().is_some_and(|l| l.trim().is_empty()));
            if blank {
                return Err(refuse(format!(
                    "The Epoch on the Era {} needs its labels filled in, or left out for the defaults.",
                    era.name
                )));
            }
        }
    }
    let mut previous: Option<CalendarDate> = None;
    let calendar = if eras.iter().skip(1).any(|era| era.start.is_some()) {
        Some(
            calendar::read_calendar(path)?
                .ok_or_else(|| refuse("Turn on the calendar before dating an Era."))?,
        )
    } else {
        None
    };
    for era in eras.iter().skip(1) {
        let Some(start) = era.start else {
            return Err(refuse(format!("The Era {} needs a start date.", era.name)));
        };
        let day = resolve_start(start);
        if let Some(calendar) = &calendar {
            if day.month == 0 || day.month as usize > calendar.months.len() {
                return Err(refuse(format!(
                    "The Era {} starts in month {}, which the calendar does not have.",
                    era.name, day.month
                )));
            }
            let longest = calendar::days_in_month(calendar, day.year, day.month);
            if day.day == 0 || day.day > longest {
                return Err(refuse(format!(
                    "The Era {} starts on day {}, but that month has {} days.",
                    era.name, day.day, longest
                )));
            }
        }
        if let Some(before) = previous {
            if day <= before {
                return Err(refuse(format!(
                    "The Era {} must start after the Era before it.",
                    era.name
                )));
            }
        }
        previous = Some(day);
    }
    Ok(())
}

/// A boundary as a day. A year alone means that year's first day.
fn resolve_start(start: EraStart) -> CalendarDate {
    CalendarDate {
        year: start.year,
        month: start.month.unwrap_or(1),
        day: start.day.unwrap_or(1),
    }
}

pub(crate) fn read_on(conn: &Connection, path: &Path) -> Result<Vec<Era>, EngineError> {
    let mut stmt = conn
        .prepare(
            "SELECT position, name, start_year, start_month, start_day, primary_kind,
                    epoch, before_label, after_label, year_zero, hook, secret, dm_secret
             FROM eras ORDER BY position",
        )
        .map_err(|e| classify(path, e))?;
    let eras = stmt
        .query_map([], |r| {
            let start = match r.get::<_, Option<i64>>(2)? {
                Some(year) => Some(CalendarDate {
                    year,
                    month: r.get::<_, i64>(3)? as u32,
                    day: r.get::<_, i64>(4)? as u32,
                }),
                None => None,
            };
            let epoch = if r.get::<_, i64>(6)? != 0 {
                Some(Epoch {
                    before_label: r.get(7)?,
                    after_label: r.get(8)?,
                    year_zero: r.get::<_, i64>(9)? != 0,
                })
            } else {
                None
            };
            let primary = match r.get::<_, String>(5)?.as_str() {
                "before" => NotationKind::Before,
                _ => NotationKind::After,
            };
            Ok(Era {
                position: r.get::<_, i64>(0)? as u32,
                name: r.get(1)?,
                start,
                epoch,
                primary,
                hook: r.get(10)?,
                secret: r.get::<_, i64>(11)? != 0,
                dm_secret: r.get(12)?,
            })
        })
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| classify(path, e))?;
    Ok(eras)
}

/// Schema version 15: the Era table (empty; a World has no Eras until the DM saves some).
pub(crate) fn create_tables(tx: &Transaction, path: &Path) -> Result<(), EngineError> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS eras (
             position INTEGER PRIMARY KEY CHECK (position >= 1),
             name TEXT NOT NULL,
             start_year INTEGER,
             start_month INTEGER,
             start_day INTEGER,
             epoch INTEGER NOT NULL DEFAULT 0 CHECK (epoch IN (0, 1)),
             before_label TEXT,
             after_label TEXT,
             year_zero INTEGER NOT NULL DEFAULT 0 CHECK (year_zero IN (0, 1)),
             primary_kind TEXT NOT NULL DEFAULT 'after' CHECK (primary_kind IN ('after', 'before')),
             hook TEXT,
             secret INTEGER NOT NULL DEFAULT 0 CHECK (secret IN (0, 1)),
             dm_secret TEXT
         );",
    )
    .map_err(|e| classify(path, e))
}

/// The timeline summary for the Lore Assistant's prompt (ADR 0031, ticket 13): the present date and the Eras, within
/// a token budget. Empty when the World has no calendar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSummary {
    pub text: String,
    pub tokens: usize,
    pub budget_tokens: usize,
}

/// The timeline summary for the Lore Assistant's prompt (ADR 0031, ticket 13). Empty when the World has no calendar.
/// The first line is the present date; then one line per Era in order, cut at the budget. Eras that do not fit are
/// named by count, so the model knows the list is partial. A secret Era's DM Secret appears only when
/// `include_secrets` is on (ADR 0012).
pub fn timeline_summary(
    path: &Path,
    include_secrets: bool,
    budget_tokens: usize,
) -> Result<TimelineSummary, EngineError> {
    let Some(calendar) = calendar::read_calendar(path)? else {
        return Ok(TimelineSummary {
            text: String::new(),
            tokens: 0,
            budget_tokens,
        });
    };
    let eras = list_eras(path)?;
    let mut lines = vec![format!(
        "Timeline. The present date is {}.",
        format_date(&calendar, calendar.present)
    )];
    let mut shown = 0;
    for index in 0..eras.len() {
        let line = era_line(&calendar, &eras, index, include_secrets);
        let mut candidate = format!("{}\n{line}", lines.join("\n"));
        if index + 1 < eras.len() {
            // Reserve the count line that follows if this is the last Era that fits.
            candidate.push_str(&format!("\n{}", not_shown(eras.len())));
        }
        if crate::estimate_tokens(&candidate) > budget_tokens {
            break;
        }
        lines.push(line);
        shown += 1;
    }
    let left_out = eras.len() - shown;
    if left_out > 0 {
        lines.push(not_shown(left_out));
    }
    let text = lines.join("\n");
    Ok(TimelineSummary {
        tokens: crate::estimate_tokens(&text),
        text,
        budget_tokens,
    })
}

fn not_shown(count: usize) -> String {
    format!("{count} later Eras are not shown.")
}

/// One Era as a line: its name, its date range, its hook, its Epoch labels and, for a secret Era with secrets on,
/// its DM Secret.
fn era_line(calendar: &Calendar, eras: &[Era], index: usize, include_secrets: bool) -> String {
    let era = &eras[index];
    let from = match era.start {
        Some(start) => format!("from {}", format_date(calendar, start)),
        None => "from the start".to_string(),
    };
    let until = match eras.get(index + 1).and_then(|next| next.start) {
        Some(next) => format!("until {}", format_date(calendar, next)),
        None => "onward".to_string(),
    };
    let mut line = format!("- {} ({from} {until}).", era.name);
    if let Some(hook) = &era.hook {
        line.push_str(&format!(" {hook}"));
    }
    if let Some(epoch) = &era.epoch {
        line.push_str(&format!(
            " Years count {} from its start and {} back from it.",
            epoch.after_label, epoch.before_label
        ));
    }
    if era.secret {
        line.push_str(" Secret Era.");
        if let (true, Some(secret)) = (include_secrets, &era.dm_secret) {
            line.push_str(&format!(" DM Secret: {secret}."));
        }
    }
    line
}

/// A date as "3 Thaw 1204", with the calendar's month name.
fn format_date(calendar: &Calendar, date: CalendarDate) -> String {
    let month = calendar
        .months
        .iter()
        .find(|m| m.number == date.month)
        .map(|m| m.name.clone())
        .unwrap_or_else(|| format!("month {}", date.month));
    format!("{} {} {}", date.day, month, date.year)
}
