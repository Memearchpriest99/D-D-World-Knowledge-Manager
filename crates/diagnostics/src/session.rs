//! Unclean-exit detection and the panic hook.
//!
//! A launch writes a running marker into the log folder and a clean exit removes it. If the marker is still
//! there at the next launch, the last run ended without the clean exit (killed, crashed, power lost). A panic
//! leaves its own marker, so a panic is offered at the next launch even when the app then closed cleanly.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::json;

use crate::log::global;
use crate::redact::truncate_chars;
use crate::time::{now_ms, utc_millis_text};

const RUNNING: &str = "running.marker";
const PANICKED: &str = "panic.marker";

/// How the last run ended, as the next launch found it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PreviousExit {
    /// The last run did not exit cleanly, or it panicked.
    pub unclean: bool,
    /// The last run panicked.
    pub panicked: bool,
}

/// Starts a run: reports how the last one ended and marks this one as running.
pub fn begin_session(dir: &Path) -> io::Result<PreviousExit> {
    fs::create_dir_all(dir)?;
    let running = dir.join(RUNNING).exists();
    let panicked = dir.join(PANICKED).exists();
    if panicked {
        fs::remove_file(dir.join(PANICKED))?;
    }
    fs::write(
        dir.join(RUNNING),
        format!(
            "pid {} since {}\n",
            std::process::id(),
            utc_millis_text(now_ms())
        ),
    )?;
    Ok(PreviousExit {
        unclean: running || panicked,
        panicked,
    })
}

/// Ends a run cleanly.
pub fn end_session(dir: &Path) {
    let _ = fs::remove_file(dir.join(RUNNING));
}

/// Writes every panic to the process-wide log (origin engine, event panic) with its message, location,
/// thread and backtrace, marks it for the next launch, then runs the previous hook.
pub fn install_panic_hook(dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(a panic without a text message)".to_string());
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        if let Some(logger) = global() {
            logger.write_from_panic(json!({
                "message": truncate_chars(&message, 2_000),
                "location": location,
                "thread": thread,
                "backtrace": truncate_chars(&backtrace, 16_000),
            }));
        }
        let _ = fs::write(dir.join(PANICKED), format!("{location}\n"));
        previous(info);
    }));
}
