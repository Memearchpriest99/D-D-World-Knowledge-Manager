//! World Engine: the single owner of World persistence and rules.
//! The UI reaches it only through the command functions exposed here.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, ErrorCode, OpenFlags};
use serde::{Deserialize, Serialize};

/// The schema version this build writes. Older files are migrated on open;
/// newer files are refused.
pub const CURRENT_SCHEMA_VERSION: u32 = 2;

/// How many entries the recent-Worlds list keeps.
pub const RECENT_LIMIT: usize = 10;

const WORLD_EXTENSION: &str = "world";
const WORLDS_FOLDER: &str = "worlds";
const UNTITLED: &str = "Untitled World";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldInfo {
    pub path: PathBuf,
    pub name: String,
    pub schema_version: u32,
}

#[derive(Debug)]
pub enum EngineError {
    /// A SQLite error that is not one of the classified cases below.
    Sqlite(rusqlite::Error),
    Io(io::Error),
    NotFound(PathBuf),
    AlreadyExists(PathBuf),
    /// The file is not a SQLite database with World metadata (e.g. a text file or another app's database).
    NotAWorld(PathBuf),
    /// The file looks like a World but its contents are damaged or unreadable.
    CorruptWorld(PathBuf),
    /// The file was written by a newer schema than this build understands.
    SchemaTooNew { path: PathBuf, found: u32, supported: u32 },
    InvalidName,
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Sqlite(e) => write!(f, "could not read the World file: {e}"),
            EngineError::Io(e) => write!(f, "could not write the file: {e}"),
            EngineError::NotFound(p) => write!(f, "No World file at {}.", p.display()),
            EngineError::AlreadyExists(p) => {
                write!(f, "A file already exists at {}. Choose another name.", p.display())
            }
            EngineError::NotAWorld(p) => {
                write!(f, "{} is not a DM World file. It was left unchanged.", p.display())
            }
            EngineError::CorruptWorld(p) => {
                write!(f, "{} is damaged and cannot be opened. It was left unchanged.", p.display())
            }
            EngineError::SchemaTooNew { path, found, supported } => write!(
                f,
                "{} was made by a newer version of the app (schema {found}; this version reads up to {supported}). It was left unchanged.",
                path.display()
            ),
            EngineError::InvalidName => write!(f, "A World needs a name."),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<io::Error> for EngineError {
    fn from(e: io::Error) -> Self {
        EngineError::Io(e)
    }
}

/// Maps a SQLite failure on a file to the clear error the user sees.
fn classify(path: &Path, e: rusqlite::Error) -> EngineError {
    match e.sqlite_error_code() {
        Some(ErrorCode::NotADatabase) => EngineError::NotAWorld(path.to_path_buf()),
        Some(ErrorCode::DatabaseCorrupt) => EngineError::CorruptWorld(path.to_path_buf()),
        _ => EngineError::Sqlite(e),
    }
}

fn validate_name(name: &str) -> Result<String, EngineError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Err(EngineError::InvalidName)
    } else {
        Ok(trimmed.to_string())
    }
}

/// Creates a new World file at \`path\` named \`name\`. Refuses to touch an existing file.
pub fn create_world(path: &Path, name: &str) -> Result<WorldInfo, EngineError> {
    let name = validate_name(name)?;
    if path.exists() {
        return Err(EngineError::AlreadyExists(path.to_path_buf()));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
    )
    .map_err(|e| classify(path, e))?;
    conn.execute_batch("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
        .map_err(|e| classify(path, e))?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('schema_version', ?1), ('name', ?2)",
        params![CURRENT_SCHEMA_VERSION.to_string(), name],
    )
    .map_err(|e| classify(path, e))?;
    Ok(WorldInfo {
        path: path.to_path_buf(),
        name,
        schema_version: CURRENT_SCHEMA_VERSION,
    })
}

/// Opens an existing World file, migrating it to the current schema if it is older.
/// Files that are not Worlds, are damaged, or come from a newer schema are rejected
/// without being written to.
pub fn open_world(path: &Path) -> Result<WorldInfo, EngineError> {
    if !path.is_file() {
        return Err(EngineError::NotFound(path.to_path_buf()));
    }
    let header = read_header(path)?;
    if header.version > CURRENT_SCHEMA_VERSION {
        return Err(EngineError::SchemaTooNew {
            path: path.to_path_buf(),
            found: header.version,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    if header.version < CURRENT_SCHEMA_VERSION {
        migrate(path, header.version)?;
        return open_world(path);
    }
    let name = header
        .name
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| EngineError::CorruptWorld(path.to_path_buf()))?;
    Ok(WorldInfo {
        path: path.to_path_buf(),
        name,
        schema_version: header.version,
    })
}

struct Header {
    version: u32,
    name: Option<String>,
}

/// Reads schema version and name without writing to the file.
fn read_header(path: &Path) -> Result<Header, EngineError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| classify(path, e))?;
    let has_meta: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'meta'",
            [],
            |row| row.get(0),
        )
        .map_err(|e| classify(path, e))?;
    if has_meta == 0 {
        return Err(EngineError::NotAWorld(path.to_path_buf()));
    }
    let version_text = read_meta(&conn, "schema_version").map_err(|e| classify(path, e))?;
    let version_text = version_text.ok_or_else(|| EngineError::NotAWorld(path.to_path_buf()))?;
    let version: u32 = version_text
        .parse()
        .map_err(|_| EngineError::CorruptWorld(path.to_path_buf()))?;
    let name = read_meta(&conn, "name").map_err(|e| classify(path, e))?;
    Ok(Header { version, name })
}

fn read_meta(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    match conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |row| row.get(0)) {
        Ok(value) => Ok(Some(value)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Upgrades one schema version at a time, in a single transaction.
/// Version 1 had no World name; it takes the file name.
fn migrate(path: &Path, from: u32) -> Result<(), EngineError> {
    if from != 1 {
        return Err(EngineError::CorruptWorld(path.to_path_buf()));
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| UNTITLED.to_string());
    let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| classify(path, e))?;
    let tx = conn.transaction().map_err(|e| classify(path, e))?;
    tx.execute(
        "INSERT OR IGNORE INTO meta (key, value) VALUES ('name', ?1)",
        params![stem],
    )
    .map_err(|e| classify(path, e))?;
    tx.execute(
        "UPDATE meta SET value = ?1 WHERE key = 'schema_version'",
        params![CURRENT_SCHEMA_VERSION.to_string()],
    )
    .map_err(|e| classify(path, e))?;
    tx.commit().map_err(|e| classify(path, e))?;
    Ok(())
}

/// Where a new World named \`name\` goes by default: the worlds folder inside the OS user-data directory.
pub fn default_world_path(data_dir: &Path, name: &str) -> Result<PathBuf, EngineError> {
    let name = validate_name(name)?;
    let stem: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    let stem = stem.trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return Err(EngineError::InvalidName);
    }
    Ok(data_dir
        .join(WORLDS_FOLDER)
        .join(format!("{stem}.{WORLD_EXTENSION}")))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentWorld {
    pub path: PathBuf,
    pub name: String,
}

/// Recent Worlds, newest first, skipping files that no longer exist.
/// A missing or damaged list is treated as empty so the app always starts.
pub fn recent_worlds(list_file: &Path) -> Result<Vec<RecentWorld>, EngineError> {
    Ok(read_recent(list_file)
        .into_iter()
        .filter(|w| w.path.is_file())
        .collect())
}

/// Puts an opened World at the top of the recent list.
pub fn record_recent_world(list_file: &Path, info: &WorldInfo) -> Result<(), EngineError> {
    let mut list = read_recent(list_file);
    list.retain(|w| w.path != info.path);
    list.insert(
        0,
        RecentWorld {
            path: info.path.clone(),
            name: info.name.clone(),
        },
    );
    list.truncate(RECENT_LIMIT);
    if let Some(parent) = list_file.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(&list).map_err(io::Error::other)?;
    fs::write(list_file, text)?;
    Ok(())
}

fn read_recent(list_file: &Path) -> Vec<RecentWorld> {
    fs::read_to_string(list_file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}
