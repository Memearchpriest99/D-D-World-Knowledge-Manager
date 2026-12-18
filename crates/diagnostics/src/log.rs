//! The JSON-lines log: one file per launch stream, rotated by size, one line per event.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::redact::{is_code_identifier, sanitize_value, text_summary, truncate_chars};
use crate::time::{now_ms, utc_millis_text};

/// About 10 MB per file.
pub const DEFAULT_MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;
/// The current file and four older ones.
pub const DEFAULT_LOG_FILES: usize = 5;

/// How serious a line is. Info and above are always written; Debug only with the debug switch on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

impl Level {
    fn as_str(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
        }
    }
}

/// Which part of the app a line comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The World Engine and the Tauri shell around it.
    Engine,
    /// The React front end, forwarded through the shell's log_ui command.
    Ui,
    /// The inference sidecar process.
    Sidecar,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Origin::Engine => "engine",
            Origin::Ui => "ui",
            Origin::Sidecar => "sidecar",
        }
    }
}

/// Where the log lives and how it rotates.
#[derive(Clone, Debug)]
pub struct LogConfig {
    pub dir: PathBuf,
    /// A file is rotated before a line would take it past this size.
    pub max_bytes: u64,
    /// Files kept in all, the current one included.
    pub files: usize,
}

impl LogConfig {
    pub fn new(dir: impl AsRef<Path>) -> Self {
        LogConfig {
            dir: dir.as_ref().to_path_buf(),
            max_bytes: DEFAULT_MAX_LOG_BYTES,
            files: DEFAULT_LOG_FILES,
        }
    }
}

/// The file being written in a log folder: app.jsonl. Older files are app.1.jsonl (newest) to app.4.jsonl.
pub fn current_log_path(dir: &Path) -> PathBuf {
    dir.join("app.jsonl")
}

fn rotated_path(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("app.{n}.jsonl"))
}

/// Keys every line has; a field with one of these names is dropped rather than overwrite it.
const RESERVED: [&str; 4] = ["ts", "level", "origin", "event"];

struct Inner {
    config: LogConfig,
    file: Option<File>,
    size: u64,
    debug: bool,
    verbose_ai: bool,
}

/// The log. Cheap to clone; every clone writes the same files. Writing never fails the caller: an I/O
/// error drops the line.
#[derive(Clone)]
pub struct Logger {
    inner: Arc<Mutex<Inner>>,
    /// The log folder, outside the lock so the panic hook can find the file while another thread holds it.
    dir: Arc<PathBuf>,
}

fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

impl Logger {
    pub fn open(config: LogConfig) -> io::Result<Logger> {
        fs::create_dir_all(&config.dir)?;
        let path = current_log_path(&config.dir);
        let file = open_append(&path)?;
        let size = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Logger {
            dir: Arc::new(config.dir.clone()),
            inner: Arc::new(Mutex::new(Inner {
                config,
                file: Some(file),
                size,
                debug: false,
                verbose_ai: false,
            })),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The debug switch: with it on, Debug lines are written too.
    pub fn set_debug(&self, on: bool) {
        self.lock().debug = on;
    }

    pub fn debug(&self) -> bool {
        self.lock().debug
    }

    /// The verbose AI logging switch: with it on, AI text is written whole (see `ai_text`).
    pub fn set_verbose_ai(&self, on: bool) {
        self.lock().verbose_ai = on;
    }

    pub fn verbose_ai(&self) -> bool {
        self.lock().verbose_ai
    }

    pub fn dir(&self) -> PathBuf {
        self.dir.as_ref().clone()
    }

    pub fn current_path(&self) -> PathBuf {
        current_log_path(&self.dir())
    }

    /// The log files that exist, oldest first; the current file is last.
    pub fn log_files(&self) -> Vec<PathBuf> {
        let inner = self.lock();
        let dir = &inner.config.dir;
        let mut files: Vec<PathBuf> = (1..inner.config.files.max(1))
            .rev()
            .map(|n| rotated_path(dir, n))
            .collect();
        files.push(current_log_path(dir));
        files.into_iter().filter(|p| p.exists()).collect()
    }

    /// Writes one line when the level passes the filter. `fields` is an object whose entries become the
    /// line's own keys after ts, level, origin and event.
    pub fn write(&self, level: Level, origin: Origin, event: &str, fields: Value) {
        let mut inner = self.lock();
        if level == Level::Debug && !inner.debug {
            return;
        }
        let line = format_line(level, origin, event, &fields);
        append(&mut inner, &line);
    }

    /// The panic hook's write. It must not wait on the lock: the panic may have happened while this thread
    /// (or another) held it. Then the line goes straight to the current file, found without the lock.
    pub(crate) fn write_from_panic(&self, fields: Value) {
        let line = format_line(Level::Error, Origin::Engine, "panic", &fields);
        match self.inner.try_lock() {
            Ok(mut inner) => append(&mut inner, &line),
            Err(TryLockError::Poisoned(p)) => append(&mut p.into_inner(), &line),
            Err(TryLockError::WouldBlock) => {
                let _ = open_append(&current_log_path(&self.dir))
                    .and_then(|mut f| f.write_all(line.as_bytes()));
            }
        }
    }
}

fn quote(text: &str) -> String {
    Value::String(text.to_string()).to_string()
}

fn format_line(level: Level, origin: Origin, event: &str, fields: &Value) -> String {
    let mut line = format!(
        "{{\"ts\":{},\"level\":{},\"origin\":{},\"event\":{}",
        quote(&utc_millis_text(now_ms())),
        quote(level.as_str()),
        quote(origin.as_str()),
        quote(event)
    );
    match fields {
        Value::Object(map) => {
            for (key, value) in map {
                if RESERVED.contains(&key.as_str()) {
                    continue;
                }
                line.push(',');
                line.push_str(&quote(key));
                line.push(':');
                line.push_str(&value.to_string());
            }
        }
        Value::Null => {}
        other => {
            line.push_str(",\"value\":");
            line.push_str(&other.to_string());
        }
    }
    line.push_str("}\n");
    line
}

fn append(inner: &mut Inner, line: &str) {
    let len = line.len() as u64;
    if inner.size > 0 && inner.size + len > inner.config.max_bytes {
        rotate(inner);
    }
    if inner.file.is_none() {
        inner.file = open_append(&current_log_path(&inner.config.dir)).ok();
        inner.size = 0;
    }
    if let Some(file) = inner.file.as_mut() {
        if file.write_all(line.as_bytes()).is_ok() {
            inner.size += len;
        }
    }
}

/// app.jsonl becomes app.1.jsonl, app.1 becomes app.2, and so on; the oldest beyond the limit is deleted.
fn rotate(inner: &mut Inner) {
    inner.file = None;
    let dir = inner.config.dir.clone();
    let current = current_log_path(&dir);
    let files = inner.config.files.max(1);
    if files == 1 {
        let _ = fs::remove_file(&current);
    } else {
        let _ = fs::remove_file(rotated_path(&dir, files - 1));
        for n in (1..files - 1).rev() {
            let _ = fs::rename(rotated_path(&dir, n), rotated_path(&dir, n + 1));
        }
        let _ = fs::rename(&current, rotated_path(&dir, 1));
    }
    inner.file = open_append(&current).ok();
    inner.size = 0;
}

// ---- the process-wide log ----------------------------------------------------------------------

static GLOBAL: Mutex<Option<Logger>> = Mutex::new(None);

/// Makes a logger the one `log` and the panic hook write to. The app calls it once at startup.
pub fn install_global(logger: Logger) {
    *GLOBAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(logger);
}

pub fn global() -> Option<Logger> {
    GLOBAL.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Writes to the process-wide log; does nothing before one is installed.
pub fn log(level: Level, origin: Origin, event: &str, fields: Value) {
    if let Some(logger) = global() {
        logger.write(level, origin, event, fields);
    }
}

// ---- engine commands ---------------------------------------------------------------------------

/// Why a command failed, as the log keeps it: the error's kind and, for file and database errors, a
/// code-level detail. Never the error message, which can quote Node titles and Label names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandFailure {
    pub kind: String,
    pub detail: Option<String>,
}

/// Commands the UI calls on every keystroke or after every write. Logged at Debug so they do not crowd
/// out the rest.
const CHATTY_COMMANDS: [&str; 3] = ["hook_length", "world_revision", "history_labels"];

/// One engine command: its name, how long it took and whether it failed.
pub fn log_command(
    logger: &Logger,
    name: &str,
    elapsed: Duration,
    failure: Option<&CommandFailure>,
) {
    let ms = (elapsed.as_secs_f64() * 10_000.0).round() / 10.0;
    let mut fields = Map::new();
    fields.insert("command".into(), code_or_summary(name));
    fields.insert("ms".into(), json!(ms));
    fields.insert("ok".into(), json!(failure.is_none()));
    let level = match failure {
        Some(f) => {
            fields.insert("error_kind".into(), code_or_summary(&f.kind));
            if let Some(detail) = &f.detail {
                fields.insert("error_detail".into(), json!(truncate_chars(detail, 200)));
            }
            Level::Warn
        }
        None if CHATTY_COMMANDS.contains(&name) => Level::Debug,
        None => Level::Info,
    };
    logger.write(level, Origin::Engine, "command", Value::Object(fields));
}

/// An event the engine reports (world-engine's event sink, ADR 0021). The name is kept when it is a code
/// identifier, the World ids are kept cut to 8 characters, and the engine's text is only its length and
/// hash: a Checkpoint failure can quote a path or a title. The reason is the engine's closed code for a
/// failure (such as `read_only`); it is kept only when it is a code identifier, so no path or message is.
pub fn log_engine_event(
    logger: &Logger,
    event: &str,
    ids: &[String],
    text: &str,
    failure: bool,
    reason: Option<&str>,
) {
    let mut fields = Map::new();
    let short: Vec<String> = ids.iter().map(|id| id.chars().take(8).collect()).collect();
    fields.insert("ids".into(), json!(short));
    fields.insert("message".into(), text_summary(text));
    if let Some(reason) = reason.filter(|r| is_code_identifier(r)) {
        fields.insert("reason".into(), json!(reason));
    }
    let name = if is_code_identifier(event) {
        event
    } else {
        fields.insert("event_text".into(), text_summary(event));
        "engine.unnamed"
    };
    let level = if failure { Level::Warn } else { Level::Info };
    logger.write(level, Origin::Engine, name, Value::Object(fields));
}

fn code_or_summary(text: &str) -> Value {
    if is_code_identifier(text) {
        json!(text)
    } else {
        text_summary(text)
    }
}

// ---- the front end -----------------------------------------------------------------------------

fn info_level() -> Level {
    Level::Info
}

/// A line the front end sends through log_ui.
#[derive(Clone, Debug, Deserialize)]
pub struct UiEntry {
    #[serde(default = "info_level")]
    pub level: Level,
    /// A name the code chose, such as node.select. A name that is not a code identifier is not kept.
    pub event: String,
    /// Ids, counts and flags. Strings are logged as their length and hash.
    #[serde(default)]
    pub fields: Option<Value>,
    #[serde(default)]
    pub error: Option<UiError>,
}

/// A front-end error. An Error object's name, message and stack come from code and are kept; a thrown
/// value that is not an Error (such as a rejected engine command, whose message can quote lore) is
/// summarised.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiError {
    pub name: Option<String>,
    pub message: Option<String>,
    pub stack: Option<String>,
    pub component_stack: Option<String>,
    pub thrown: Option<String>,
}

/// Writes a front-end line, tagged ui, with the default content rule applied.
pub fn log_ui(logger: &Logger, entry: UiEntry) {
    let mut fields = match entry.fields.as_ref().map(|f| sanitize_value(f, 0)) {
        Some(Value::Object(map)) => map,
        Some(other) => {
            let mut map = Map::new();
            map.insert("value".into(), other);
            map
        }
        None => Map::new(),
    };
    let event = if is_code_identifier(&entry.event) {
        entry.event.clone()
    } else {
        fields.insert("event_text".into(), text_summary(&entry.event));
        "ui.unnamed".to_string()
    };
    if let Some(error) = &entry.error {
        let mut e = Map::new();
        if let Some(name) = error.name.as_deref() {
            e.insert("name".into(), code_or_summary(name));
        }
        if let Some(message) = &error.message {
            e.insert("message".into(), json!(truncate_chars(message, 2_000)));
        }
        if let Some(stack) = &error.stack {
            e.insert("stack".into(), json!(truncate_chars(stack, 8_000)));
        }
        if let Some(stack) = &error.component_stack {
            e.insert(
                "component_stack".into(),
                json!(truncate_chars(stack, 8_000)),
            );
        }
        if let Some(thrown) = &error.thrown {
            e.insert("thrown".into(), text_summary(thrown));
        }
        fields.insert("error".into(), Value::Object(e));
    }
    logger.write(entry.level, Origin::Ui, &event, Value::Object(fields));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_while_the_lock_is_held_still_reaches_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
        {
            let _held = logger.lock();
            logger.write_from_panic(json!({ "message_hash": "abc" }));
        }
        let text = fs::read_to_string(current_log_path(dir.path())).unwrap();
        assert!(
            text.contains("\"event\":\"panic\""),
            "the panic line is written without the lock: {text:?}"
        );
    }
}
