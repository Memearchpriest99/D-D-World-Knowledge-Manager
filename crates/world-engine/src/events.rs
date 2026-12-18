//! Engine events for the app's log (ADR 0021). The engine has no logger of its own: each event it
//! reports goes to the sink the shell set at startup, and to stderr when no sink is set (engine tests,
//! the seed example).
//!
//! An event carries the human text the engine has always printed, plus the short World identities it
//! concerns. The sink decides what reaches the log; the diagnostics crate keeps only ids and a summary
//! of the text, so paths and World content never enter the log.

use std::sync::Mutex;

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
    let event = EngineEvent {
        event,
        text,
        ids,
        failure,
    };
    match lock().as_ref() {
        Some(sink) => sink(&event),
        None => eprintln!("{}", event.text),
    }
}
