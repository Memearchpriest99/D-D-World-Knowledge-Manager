//! World Engine: the single owner of World persistence and rules.
//! The UI reaches it only through the command functions exposed here.

use std::fmt;
use std::path::Path;

use rusqlite::Connection;

/// The schema version this build of the engine writes and understands.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldInfo {
    pub schema_version: u32,
}

#[derive(Debug)]
pub enum EngineError {
    Sqlite(rusqlite::Error),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Sqlite(e) => write!(f, "could not open the World file: {e}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<rusqlite::Error> for EngineError {
    fn from(e: rusqlite::Error) -> Self {
        EngineError::Sqlite(e)
    }
}

/// Creates a World file at `path` if it does not exist, or opens the existing one.
/// Either way the file is left at the current schema version.
pub fn init_world(path: &Path) -> Result<WorldInfo, EngineError> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         INSERT OR IGNORE INTO meta (key, value) VALUES ('schema_version', '1');",
    )?;
    let version: String = conn.query_row(
        "SELECT value FROM meta WHERE key = 'schema_version'",
        [],
        |row| row.get(0),
    )?;
    Ok(WorldInfo {
        schema_version: version.parse().unwrap_or(0),
    })
}
