//! Engine events for the app's log (ADR 0021). The engine has no logger of its own: each event it
//! reports goes to the sink the shell set at startup, and to stderr when no sink is set (engine tests,
//! the seed example).
//!
//! An event carries the human text the engine has always printed, plus the short World identities it
//! concerns. The sink decides what reaches the log; the diagnostics crate keeps only ids and a summary
//! of the text, so paths and World content never enter the log.

use std::io;
use std::sync::Mutex;

use rusqlite::ErrorCode;

use crate::EngineError;

/// One event the engine reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineEvent {
    /// A code identifier the engine chose, such as `checkpoint.identity_copy`.
    pub event: &'static str,
    /// The line the engine prints when no sink is set. It can quote a path (an I/O error), so a sink
    /// must not write it as it is.
    pub text: String,
    /// The short (8-character) World identities the event concerns, if any.
    pub ids: Vec<String>,
    /// Whether the event is a failure (a warning) rather than a normal change.
    pub failure: bool,
    /// For a failure, why it happened (a closed code, see `FailureReason`).
    pub reason: Option<FailureReason>,
}

/// Why a failure happened, as a closed list of codes that is safe to log (ADR 0021). It is derived from the
/// kind of the error (an I/O kind, a SQLite result code), never from its message, which can quote a path, a
/// title or the operating system's text. Anything else is `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    /// The file or database refused a write: a read-only file, or a read-only database.
    ReadOnly,
    /// The disk or quota is full.
    DiskFull,
    /// Another connection or process holds the file.
    Locked,
    /// The file is not there.
    NotFound,
    /// Any other error kind.
    Other,
}

impl FailureReason {
    /// The code the log writes.
    pub fn as_str(self) -> &'static str {
        match self {
            FailureReason::ReadOnly => "read_only",
            FailureReason::DiskFull => "disk_full",
            FailureReason::Locked => "locked",
            FailureReason::NotFound => "not_found",
            FailureReason::Other => "other",
        }
    }

    /// The code for an engine error: its I/O kind or SQLite result code. Other errors are `Other`.
    pub fn for_error(error: &EngineError) -> FailureReason {
        match error {
            EngineError::Io(e) => FailureReason::for_io(e),
            EngineError::Sqlite(e) => match e.sqlite_error_code() {
                Some(ErrorCode::ReadOnly) => FailureReason::ReadOnly,
                Some(ErrorCode::DiskFull) => FailureReason::DiskFull,
                Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => FailureReason::Locked,
                _ => FailureReason::Other,
            },
            EngineError::NotFound(_) => FailureReason::NotFound,
            _ => FailureReason::Other,
        }
    }

    /// The code for an I/O error, from its kind.
    pub fn for_io(error: &io::Error) -> FailureReason {
        // Windows reports another process's hold on the file as a sharing or lock violation (ticket 34). Its kind
        // varies by Rust version, so the OS code decides before the kind does.
        #[cfg(windows)]
        if matches!(error.raw_os_error(), Some(32 | 33)) {
            return FailureReason::Locked;
        }
        match error.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                FailureReason::ReadOnly
            }
            io::ErrorKind::StorageFull => FailureReason::DiskFull,
            io::ErrorKind::NotFound => FailureReason::NotFound,
            _ => FailureReason::Other,
        }
    }
}

/// Receives every engine event while it is set.
pub type EventSink = Box<dyn Fn(&EngineEvent) + Send + Sync>;

static SINK: Mutex<Option<EventSink>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<EventSink>> {
    SINK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sends the engine's events to `sink` instead of stderr. The shell calls it once at startup.
pub fn set_event_sink(sink: EventSink) {
    *lock() = Some(sink);
}

/// Sends the engine's events back to stderr.
pub fn clear_event_sink() {
    *lock() = None;
}

/// Whether a sink is set.
pub fn event_sink_is_set() -> bool {
    lock().is_some()
}

/// Reports one event: to the sink when one is set, else as its text on stderr.
pub(crate) fn report(event: &'static str, ids: Vec<String>, failure: bool, text: String) {
    emit(event, ids, failure, None, text);
}

/// Reports a failure with its reason code.
pub(crate) fn report_failure(
    event: &'static str,
    ids: Vec<String>,
    reason: FailureReason,
    text: String,
) {
    emit(event, ids, true, Some(reason), text);
}

fn emit(
    event: &'static str,
    ids: Vec<String>,
    failure: bool,
    reason: Option<FailureReason>,
    text: String,
) {
    let event = EngineEvent {
        event,
        text,
        ids,
        failure,
        reason,
    };
    match lock().as_ref() {
        Some(sink) => sink(&event),
        None => eprintln!("{}", event.text),
    }
}
