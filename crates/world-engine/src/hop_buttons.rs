//! Hop buttons: the custom hop counts a DM saves for a World. They are view preferences, not World
//! content (ADR 0020 clarification), so these writes bypass the shared write path: they move no
//! revision and create no undo step.

use std::path::Path;

use rusqlite::{params, Connection, ErrorCode};

use crate::{classify, connect, EngineError};

/// The smallest and largest custom hop button (the number of hops it shows).
pub const HOP_BUTTON_RANGE: std::ops::RangeInclusive<i64> = 1..=20;

/// The custom hop buttons saved in this World, smallest first.
pub fn list_hop_buttons(path: &Path) -> Result<Vec<u8>, EngineError> {
    let conn = connect(path)?;
    list_hop_buttons_on(&conn, path)
}

fn list_hop_buttons_on(conn: &Connection, path: &Path) -> Result<Vec<u8>, EngineError> {
    let mut stmt = conn
        .prepare("SELECT number FROM hop_buttons ORDER BY number")
        .map_err(|e| classify(path, e))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, i64>(0))
        .map_err(|e| classify(path, e))?
        .collect::<rusqlite::Result<Vec<i64>>>()
        .map_err(|e| classify(path, e))?;
    Ok(rows.into_iter().map(|n| n as u8).collect())
}

/// Saves a custom hop button for `number` hops (1 to 20, each once). Returns the saved buttons.
pub fn add_hop_button(path: &Path, number: i64) -> Result<Vec<u8>, EngineError> {
    if !HOP_BUTTON_RANGE.contains(&number) {
        return Err(EngineError::HopButtonOutOfRange(number));
    }
    let conn = connect(path)?;
    match conn.execute(
        "INSERT INTO hop_buttons (number) VALUES (?1)",
        params![number],
    ) {
        Ok(_) => list_hop_buttons_on(&conn, path),
        Err(e) if e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
            Err(EngineError::DuplicateHopButton(number))
        }
        Err(e) => Err(classify(path, e)),
    }
}

/// Removes a custom hop button. Returns the buttons left.
pub fn remove_hop_button(path: &Path, number: i64) -> Result<Vec<u8>, EngineError> {
    let conn = connect(path)?;
    let removed = conn
        .execute("DELETE FROM hop_buttons WHERE number = ?1", params![number])
        .map_err(|e| classify(path, e))?;
    if removed == 0 {
        return Err(EngineError::HopButtonNotFound(number));
    }
    list_hop_buttons_on(&conn, path)
}
