//! Automatic Checkpoints (ADR 0019). A Checkpoint is a consistent full copy of a World file made with
//! the SQLite online backup API, stored outside the World under the World's identity (a random id
//! kept in the meta table, created lazily), named with the UTC time and the revision. Triggers:
//! opening a changed World (`checkpoint_on_open`, called by the app, not by `open_world`), the first
//! write after the interval (`before_write`, in the shared write path, copying the state before the
//! write), closing a changed World (`close_world`), and before any schema upgrade (`before_upgrade`,
//! which refuses to upgrade when it cannot checkpoint). Restore checkpoints the current state first.
//!
//! Revision handling on restore: the restored World is numbered one above the revision it replaced
//! (the restore counts as one change), so the revision never goes backwards. Changes made after the
//! restore are then compared with the pre-restore Checkpoint in the usual way.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{backup::Backup, params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::events::{report, report_failure};
use super::FailureReason;
use super::{
    classify, open_world, read_meta, revision_on, EngineError, WorldInfo, CURRENT_SCHEMA_VERSION,
};

/// The newest Checkpoints kept per World; older ones are pruned after each new one.
pub const CHECKPOINT_LIMIT: usize = 20;
/// The first write after this long since the newest Checkpoint takes one (30 minutes, ADR 0019).
pub const CHECKPOINT_INTERVAL_MS: u64 = 30 * 60 * 1000;

const WORLD_ID_KEY: &str = "world_id";
const REVISION_KEY: &str = "revision";
const EXTENSION: &str = "world";
/// The file in an identity's Checkpoint folder that names the World file owning the identity.
const OWNER_FILE: &str = "owner";

/// One Checkpoint as the list shows it. `changes` is the revision difference to the next older
/// Checkpoint, or the revision itself for the oldest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: String,
    /// UTC, RFC 3339 to the second, e.g. 2026-11-30T14:32:05Z.
    pub taken_at: String,
    pub revision: u64,
    pub changes: u64,
}

/// What a trigger did. Never an error for the caller: a failed Checkpoint must not block editing or closing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckpointOutcome {
    /// A Checkpoint was taken; the id is its name.
    Taken(String),
    /// The World has no changes since its newest Checkpoint (or is still empty); nothing was copied.
    NotNeeded,
    /// No Checkpoint folder is configured, so Checkpoints are off.
    Disabled,
    /// The copy failed: the text is for the user or stderr, the code is what the log keeps.
    Failed(CheckpointFailure),
}

/// A failed Checkpoint (ADR 0021).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointFailure {
    pub reason: String,
    pub code: FailureReason,
}

fn failed(error: EngineError) -> CheckpointOutcome {
    CheckpointOutcome::Failed(CheckpointFailure {
        reason: error.to_string(),
        code: FailureReason::for_error(&error),
    })
}

static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);
static CLOCK: Mutex<Option<fn() -> u64>> = Mutex::new(None);
/// Serialises the decision to take a Checkpoint and the copy itself, so two triggers that see one change take one
/// Checkpoint between them, and never write the same folder at once.
static TAKING: Mutex<()> = Mutex::new(());
/// Serialises the World identity decisions (`resolve_locked`), so two threads that open one copy agree on its new
/// identity. Taken inside TAKING when a copy is taken; never the other way round.
static IDENTITY: Mutex<()> = Mutex::new(());
/// Per World path: the (second-truncated UTC ms, revision) of its newest Checkpoint, or None when it
/// has none. Seeded from the folder the first time a World is seen in this process.
type NewestMap = HashMap<PathBuf, Option<(u64, u64)>>;
static NEWEST: OnceLock<Mutex<NewestMap>> = OnceLock::new();

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn newest_map() -> MutexGuard<'static, NewestMap> {
    NEWEST
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Sets the folder Checkpoints are kept in. The app sets it at startup; without it Checkpoints are off.
pub fn set_checkpoint_dir(dir: &Path) {
    *lock(&FOLDER) = Some(dir.to_path_buf());
}

/// Turns Checkpoints off (no folder configured).
pub fn clear_checkpoint_dir() {
    *lock(&FOLDER) = None;
}

/// Replaces the clock (milliseconds since the Unix epoch). Tests use this to control the 30-minute rule.
pub fn set_checkpoint_clock(clock: fn() -> u64) {
    *lock(&CLOCK) = Some(clock);
}

fn folder() -> Option<PathBuf> {
    lock(&FOLDER).clone()
}

fn now_ms() -> u64 {
    let custom = *lock(&CLOCK);
    match custom {
        Some(clock) => clock(),
        None => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0),
    }
}

/// Checkpoint times are whole seconds, as the file names are.
fn whole_seconds(ms: u64) -> u64 {
    ms / 1000 * 1000
}

// ---- dates -------------------------------------------------------------------------------------

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// "2026-11-30T14:32:05Z" for a time in ms.
fn utc_text(ms: u64) -> String {
    let secs = ms / 1000;
    let (y, mo, d) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The file name stem for a Checkpoint: 20261130-143205-r1234 (UTC), with -2, -3 ... after a clash.
fn stem_for(ms: u64, revision: u64, clash: u32) -> String {
    let secs = ms / 1000;
    let (y, mo, d) = civil_from_days((secs / 86_400) as i64);
    let rem = secs % 86_400;
    let base = format!(
        "{y:04}{mo:02}{d:02}-{:02}{:02}{:02}-r{revision}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    );
    if clash <= 1 {
        base
    } else {
        format!("{base}-{clash}")
    }
}

/// The (ms, revision) a stem names, or None for a file that is not a Checkpoint.
fn parse_stem(stem: &str) -> Option<(u64, u64)> {
    let mut parts = stem.split('-');
    let date = parts.next()?;
    let time = parts.next()?;
    let rev = parts.next()?.strip_prefix('r')?.parse::<u64>().ok()?;
    if date.len() != 8
        || time.len() != 6
        || !date.chars().chain(time.chars()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let y: i64 = date[0..4].parse().ok()?;
    let mo: u32 = date[4..6].parse().ok()?;
    let d: u32 = date[6..8].parse().ok()?;
    let h: u64 = time[0..2].parse().ok()?;
    let mi: u64 = time[2..4].parse().ok()?;
    let s: u64 = time[4..6].parse().ok()?;
    let days = days_from_civil(y, mo, d);
    if days < 0 {
        return None;
    }
    Some(((days as u64 * 86_400 + h * 3600 + mi * 60 + s) * 1000, rev))
}

/// Checkpoints in a folder as (ms, revision, stem), newest first.
fn scan(folder: &Path) -> Vec<(u64, u64, String)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<(u64, u64, String)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(&format!(".{EXTENSION}"))?.to_string();
            let (ms, rev) = parse_stem(&stem)?;
            Some((ms, rev, stem))
        })
        .collect();
    found.sort();
    found.reverse();
    found
}

// ---- identity and reads ------------------------------------------------------------------------

/// The World identity, or None when the World has never been checkpointed. Read-only.
fn read_world_id(path: &Path) -> Result<Option<String>, EngineError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| classify(path, e))?;
    read_meta(&conn, WORLD_ID_KEY).map_err(|e| classify(path, e))
}

/// The World identity, created now if the World has none. A random version 4 UUID. The identity's
/// Checkpoint folder records this file as its owner.
fn ensure_world_id(dir: &Path, path: &Path) -> Result<String, EngineError> {
    let _identity = lock(&IDENTITY);
    if let Some((id, _)) = resolve_locked(dir, path, Writes::Required)? {
        return Ok(id);
    }
    let id = random_uuid()?;
    set_world_id(path, &id)?;
    let folder = dir.join(&id);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(OWNER_FILE), canonical_text(path))?;
    Ok(id)
}

/// Writes a World identity into the World file's meta table.
fn set_world_id(path: &Path, id: &str) -> Result<(), EngineError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| classify(path, e))?;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![WORLD_ID_KEY, id],
    )
    .map_err(|e| classify(path, e))?;
    Ok(())
}

/// Whether a resolve may write the identity. A take must write it or fail as a whole. A read keeps the identity
/// it has when the write is refused, so a read-only copy still lists its Checkpoints.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Writes {
    Required,
    BestEffort,
}

/// The World identity after the duplicate rule (ADR 0019), or None when the World has never been
/// checkpointed. Each identity's Checkpoint folder names the World file that owns it (`owner`, kept
/// beside the Checkpoints rather than in the World, so no path travels with a shared file). When the
/// owner is another file, still at that path and still holding this identity, this file is a copy: it
/// takes a new identity and a folder of its own, and the original's Checkpoints are left as they are.
/// In every other case the identity is kept and this path becomes the owner (a moved World keeps
/// its identity).
fn resolve_world_id(
    dir: &Path,
    path: &Path,
    writes: Writes,
) -> Result<Option<String>, EngineError> {
    Ok(resolve_identity(dir, path, writes)?.map(|(id, _)| id))
}

/// `resolve_world_id`, and whether the identity was kept although the duplicate rule wanted it changed. That
/// result is not remembered, so a later write still resolves the copy.
fn resolve_identity(
    dir: &Path,
    path: &Path,
    writes: Writes,
) -> Result<Option<(String, bool)>, EngineError> {
    let _identity = lock(&IDENTITY);
    resolve_locked(dir, path, writes)
}

/// The resolve itself. The caller holds the IDENTITY lock, and the identity is read again here, so a thread that
/// waited for the lock sees what the thread before it wrote.
fn resolve_locked(
    dir: &Path,
    path: &Path,
    writes: Writes,
) -> Result<Option<(String, bool)>, EngineError> {
    let Some(id) = read_world_id(path)? else {
        return Ok(None);
    };
    let here = canonical_text(path);
    let folder = dir.join(&id);
    let owner_file = folder.join(OWNER_FILE);
    let owner = fs::read_to_string(&owner_file).ok();
    match owner {
        Some(owner) if owner == here => Ok(Some((id, false))),
        Some(owner) if holds_identity(Path::new(&owner), &id) => {
            let new_id = random_uuid()?;
            if let Err(e) = set_world_id(path, &new_id) {
                if writes == Writes::Required {
                    return Err(e);
                }
                report_failure(
                    "checkpoint.identity_kept",
                    vec![short(&id).to_string()],
                    FailureReason::for_error(&e),
                    format!(
                        "checkpoint: a copy of a World could not take a new identity, so it keeps {}: {e}",
                        short(&id)
                    ),
                );
                return Ok(Some((id, true)));
            }
            // The identity is written: from here a failure leaves the copy under its new identity, which the
            // next take claims in full.
            let claimed = (|| -> Result<(), EngineError> {
                let new_folder = dir.join(&new_id);
                fs::create_dir_all(&new_folder)?;
                fs::write(new_folder.join(OWNER_FILE), &here)?;
                Ok(())
            })();
            if let Err(e) = claimed {
                if writes == Writes::Required {
                    return Err(e);
                }
                report_failure(
                    "checkpoint.copy_owner_not_recorded",
                    Vec::new(),
                    FailureReason::for_error(&e),
                    format!("checkpoint: could not record the copy's owner: {e}"),
                );
            }
            report(
                "checkpoint.identity_copy",
                vec![short(&id).to_string(), short(&new_id).to_string()],
                false,
                format!(
                    "checkpoint: a copy of a World was opened; it takes a new identity ({} -> {})",
                    short(&id),
                    short(&new_id)
                ),
            );
            Ok(Some((new_id, false)))
        }
        _ => {
            // Claiming the folder is best effort: a read-only World keeps its identity and its Checkpoints.
            let claimed = fs::create_dir_all(&folder).and_then(|_| fs::write(&owner_file, &here));
            if let Err(e) = claimed {
                report_failure(
                    "checkpoint.owner_not_recorded",
                    Vec::new(),
                    FailureReason::for_io(&e),
                    format!("checkpoint: could not record the World's owner: {e}"),
                );
            }
            Ok(Some((id, false)))
        }
    }
}

/// Whether the World file at `owner` exists and holds the identity `id`.
fn holds_identity(owner: &Path, id: &str) -> bool {
    owner.is_file() && read_world_id(owner).ok().flatten().as_deref() == Some(id)
}

/// The path as the owner file records it: absolute and with links resolved, so one file has one text.
fn canonical_text(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// The first eight characters of an identity, for the log: ids are random and hold no lore.
fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

/// A random version 4 UUID.
pub(crate) fn random_uuid() -> Result<String, EngineError> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| EngineError::Io(io::Error::other(e.to_string())))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// Every Checkpoint file of this World, newest first. None when no folder is set or the World has never
/// been checkpointed.
pub(crate) fn checkpoint_files(path: &Path) -> Result<Vec<PathBuf>, EngineError> {
    let Some(dir) = folder() else {
        return Ok(Vec::new());
    };
    let Some(world_id) = resolve_world_id(&dir, path, Writes::BestEffort)? else {
        return Ok(Vec::new());
    };
    let world_dir = dir.join(world_id);
    Ok(scan(&world_dir)
        .into_iter()
        .map(|(_, _, stem)| world_dir.join(format!("{stem}.{EXTENSION}")))
        .collect())
}

fn read_revision(path: &Path) -> Result<u64, EngineError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| classify(path, e))?;
    revision_on(&conn, path)
}

// ---- copying -----------------------------------------------------------------------------------

/// Checks a copy: integrity, the identity it belongs to, and that its schema is one this build reads.
/// Returns the revision it holds.
fn verify_copy(file: &Path, expected_id: &str) -> Result<u64, EngineError> {
    let conn = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| classify(file, e))?;
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|e| classify(file, e))?;
    if check != "ok" {
        return Err(EngineError::CorruptWorld(file.to_path_buf()));
    }
    let id = read_meta(&conn, WORLD_ID_KEY).map_err(|e| classify(file, e))?;
    if id.as_deref() != Some(expected_id) {
        return Err(EngineError::CorruptWorld(file.to_path_buf()));
    }
    let version: u32 = read_meta(&conn, "schema_version")
        .map_err(|e| classify(file, e))?
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| EngineError::CorruptWorld(file.to_path_buf()))?;
    if version > CURRENT_SCHEMA_VERSION {
        return Err(EngineError::SchemaTooNew {
            path: file.to_path_buf(),
            found: version,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    revision_on(&conn, file)
}

/// Copies the World at `path` into `dir/<identity>/` through the online backup API, verifies the
/// copy, renames it into place and prunes the folder. The caller holds the TAKING lock.
fn take(path: &Path, dir: &Path, taken_ms: u64) -> Result<Checkpoint, EngineError> {
    fs::create_dir_all(dir)?;
    let id = ensure_world_id(dir, path)?;
    let folder = dir.join(&id);
    fs::create_dir_all(&folder)?;
    let partial = folder.join(".partial.tmp");
    let _ = fs::remove_file(&partial);
    {
        let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| classify(path, e))?;
        let mut dest = Connection::open(&partial).map_err(|e| classify(&partial, e))?;
        let backup = Backup::new(&source, &mut dest).map_err(|e| classify(path, e))?;
        backup
            .run_to_completion(256, Duration::ZERO, None)
            .map_err(|e| classify(path, e))?;
    }
    let revision = match verify_copy(&partial, &id) {
        Ok(revision) => revision,
        Err(e) => {
            let _ = fs::remove_file(&partial);
            return Err(e);
        }
    };
    let taken_ms = whole_seconds(taken_ms);
    let mut clash = 1;
    let stem = loop {
        let stem = stem_for(taken_ms, revision, clash);
        if !folder.join(format!("{stem}.{EXTENSION}")).exists() {
            break stem;
        }
        clash += 1;
    };
    fs::rename(&partial, folder.join(format!("{stem}.{EXTENSION}")))?;
    prune(&folder);
    Ok(Checkpoint {
        id: stem,
        taken_at: utc_text(taken_ms),
        revision,
        changes: 0,
    })
}

fn prune(folder: &Path) {
    for (_, _, stem) in scan(folder).into_iter().skip(CHECKPOINT_LIMIT) {
        if let Err(e) = fs::remove_file(folder.join(format!("{stem}.{EXTENSION}"))) {
            report_failure(
                "checkpoint.prune_failed",
                Vec::new(),
                FailureReason::for_io(&e),
                format!("checkpoint: could not prune {stem}: {e}"),
            );
        }
    }
}

/// Takes a Checkpoint and records it as the World's newest. The copy is serialised.
fn take_and_record(path: &Path, dir: &Path, now: u64) -> Result<Checkpoint, EngineError> {
    let _taking = lock(&TAKING);
    take_and_record_locked(path, dir, now)
}

/// `take_and_record` for a caller that already holds TAKING.
fn take_and_record_locked(path: &Path, dir: &Path, now: u64) -> Result<Checkpoint, EngineError> {
    let checkpoint = take(path, dir, now)?;
    let taken_ms = whole_seconds(now);
    newest_map().insert(path.to_path_buf(), Some((taken_ms, checkpoint.revision)));
    Ok(checkpoint)
}

/// The newest Checkpoint of a World as (ms, revision), from memory when seen before, else the folder.
fn newest_known(path: &Path, dir: &Path) -> Result<Option<(u64, u64)>, EngineError> {
    if let Some(known) = newest_map().get(path) {
        return Ok(*known);
    }
    let (newest, remember) = match resolve_identity(dir, path, Writes::BestEffort)? {
        Some((id, kept)) => (
            scan(&dir.join(id))
                .into_iter()
                .next()
                .map(|(ms, rev, _)| (ms, rev)),
            !kept,
        ),
        None => (None, true),
    };
    if remember {
        newest_map().insert(path.to_path_buf(), newest);
    }
    Ok(newest)
}

/// Takes a Checkpoint when the World has changed since its newest one. With `respect_interval`, the
/// newest Checkpoint must also be older than the interval.
fn checkpoint_if_changed(
    path: &Path,
    dir: &Path,
    now: u64,
    respect_interval: bool,
) -> CheckpointOutcome {
    // The decision is made under TAKING, so a trigger that waited for an earlier copy sees its Checkpoint and does
    // not take a second one of the same revision.
    let _taking = lock(&TAKING);
    let newest = match newest_known(path, dir) {
        Ok(newest) => newest,
        Err(e) => return failed(e),
    };
    if respect_interval {
        if let Some((taken, _)) = newest {
            if now.saturating_sub(taken) < CHECKPOINT_INTERVAL_MS {
                return CheckpointOutcome::NotNeeded;
            }
        }
    }
    let revision = match read_revision(path) {
        Ok(revision) => revision,
        Err(e) => return failed(e),
    };
    let changed = match newest {
        Some((_, newest_revision)) => revision > newest_revision,
        None => revision > 0,
    };
    if !changed {
        return CheckpointOutcome::NotNeeded;
    }
    match take_and_record_locked(path, dir, now) {
        Ok(checkpoint) => CheckpointOutcome::Taken(checkpoint.id),
        Err(e) => failed(e),
    }
}

// ---- triggers ----------------------------------------------------------------------------------

/// Opening a World from the app: checkpoints it when it has changed since its newest Checkpoint.
/// Not called by `open_world`, so the engine's plain open never copies.
pub fn checkpoint_on_open(path: &Path) -> CheckpointOutcome {
    checkpoint_changed(path)
}

/// Checkpoints a World that has changed since its newest Checkpoint, now. Used on open and on close.
pub(crate) fn checkpoint_changed(path: &Path) -> CheckpointOutcome {
    match folder() {
        Some(dir) => checkpoint_if_changed(path, &dir, now_ms(), false),
        None => CheckpointOutcome::Disabled,
    }
}

/// The shared write path's trigger: before a write, takes a Checkpoint of the state before it when
/// the newest one is more than the interval old and the World has changed since. A failure is logged,
/// never returned as an error, so the write goes ahead.
pub(crate) fn before_write(path: &Path) {
    let outcome = match folder() {
        Some(dir) => checkpoint_if_changed(path, &dir, now_ms(), true),
        None => CheckpointOutcome::Disabled,
    };
    if let CheckpointOutcome::Failed(failure) = outcome {
        report_failure(
            "checkpoint.before_write_failed",
            Vec::new(),
            failure.code,
            format!(
                "checkpoint before write failed for {}: {}",
                path.display(),
                failure.reason
            ),
        );
    }
}

/// The upgrade hook: called before a World below the current schema is upgraded. Always takes a
/// Checkpoint, and refuses the upgrade when it cannot.
pub(crate) fn before_upgrade(path: &Path) -> Result<(), EngineError> {
    let refused = |reason: String| EngineError::UpgradeRefused {
        path: path.to_path_buf(),
        reason,
    };
    let Some(dir) = folder() else {
        return Err(refused("Checkpoints are not set up".to_string()));
    };
    take_and_record(path, &dir, now_ms())
        .map(|_| ())
        .map_err(|e| refused(e.to_string()))
}

// ---- list and restore --------------------------------------------------------------------------

/// Checkpoints of a World, newest first, with the change count of each.
pub fn list_checkpoints(path: &Path) -> Result<Vec<Checkpoint>, EngineError> {
    let dir = folder().ok_or(EngineError::CheckpointFolderNotSet)?;
    let Some(id) = resolve_world_id(&dir, path, Writes::BestEffort)? else {
        return Ok(Vec::new());
    };
    let found = scan(&dir.join(id));
    let mut list = Vec::with_capacity(found.len());
    for (i, (ms, revision, stem)) in found.iter().enumerate() {
        let changes = match found.get(i + 1) {
            Some((_, older, _)) => revision.saturating_sub(*older),
            None => *revision,
        };
        list.push(Checkpoint {
            id: stem.clone(),
            taken_at: utc_text(*ms),
            revision: *revision,
            changes,
        });
    }
    Ok(list)
}

/// What a restore does with the Lore Assistant's conversations (ADR 0023). The DM chooses in the
/// Restore dialog; keeping the current ones is the default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreChats {
    /// The restored World keeps the conversations the World has now: none lost, none brought back.
    #[default]
    KeepCurrent,
    /// The restored World has the conversations the Checkpoint holds, as they were then: newer ones are
    /// removed and later turns are dropped. A conversation deleted since was scrubbed from every
    /// Checkpoint, so it does not come back.
    AsTheyWere,
}

/// Restores a Checkpoint over the World file. The current state is checkpointed first; if that
/// fails nothing changes. The chosen copy is verified, copied beside the World, numbered one above
/// the replaced revision, and renamed over the World (atomic on the same volume). Undo is cleared.
/// `chats` says whether the World keeps its current conversations or takes the Checkpoint's.
pub fn restore_checkpoint(
    path: &Path,
    id: &str,
    chats: RestoreChats,
) -> Result<WorldInfo, EngineError> {
    let dir = folder().ok_or(EngineError::CheckpointFolderNotSet)?;
    let not_found = || EngineError::CheckpointNotFound(id.to_string());
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return Err(not_found());
    }
    let world_id = resolve_world_id(&dir, path, Writes::Required)?.ok_or_else(not_found)?;
    let source = dir.join(&world_id).join(format!("{id}.{EXTENSION}"));
    if !source.is_file() {
        return Err(not_found());
    }
    verify_copy(&source, &world_id).map_err(|e| EngineError::CheckpointDamaged {
        id: id.to_string(),
        reason: e.to_string(),
    })?;

    // Holding the history lock from here to the rename keeps every write, undo and redo of this
    // process off the old file while it is replaced; a write that landed in between would be lost.
    let mut histories = super::undo::lock_history();
    match checkpoint_changed(path) {
        CheckpointOutcome::Taken(_) | CheckpointOutcome::NotNeeded => {}
        CheckpointOutcome::Disabled => return Err(EngineError::CheckpointFolderNotSet),
        CheckpointOutcome::Failed(failure) => {
            return Err(EngineError::RestoreRefused {
                path: path.to_path_buf(),
                reason: failure.reason,
            })
        }
    }
    let replaced = read_revision(path)?;
    // Conversations are not World content (ADR 0023): unless the DM chose the Checkpoint's, the
    // restored file keeps the ones the World has now.
    let conversations = match chats {
        RestoreChats::KeepCurrent => Some(super::conversations::read_all(path)?),
        RestoreChats::AsTheyWere => None,
    };

    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "world".into());
    let partial = path.with_file_name(format!("{file_name}.restore-tmp"));
    let _ = fs::remove_file(&partial);
    if let Err(e) = fs::copy(&source, &partial) {
        let _ = fs::remove_file(&partial);
        return Err(e.into());
    }
    let prepared = (|| -> Result<(), EngineError> {
        let conn = Connection::open_with_flags(&partial, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| classify(&partial, e))?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![REVISION_KEY, (replaced + 1).to_string()],
        )
        .map_err(|e| classify(&partial, e))?;
        super::embeddings::mark_vectors_stale(&conn, &partial)?;
        drop(conn);
        verify_copy(&partial, &world_id).map(|_| ())
    })();
    if let Err(e) = prepared {
        let _ = fs::remove_file(&partial);
        return Err(EngineError::CheckpointDamaged {
            id: id.to_string(),
            reason: e.to_string(),
        });
    }

    if let Err(e) = fs::rename(&partial, path) {
        // The World is unchanged, so its undo steps and cached graph stay valid.
        let _ = fs::remove_file(&partial);
        return Err(e.into());
    }
    histories.remove(path);
    drop(histories);
    super::graph::forget_cached_graph(path);
    newest_map().remove(path);
    let info = open_world(path)?;
    if let Some(conversations) = conversations {
        super::conversations::replace_all(path, &conversations)?;
    }
    Ok(info)
}
