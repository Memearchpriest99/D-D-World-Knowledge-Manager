//! Diagnostics: the app's local log, unclean-exit detection and the diagnostic bundle (ADR 0021).
//!
//! The log is one JSON-lines stream, written by the Tauri shell for the engine, the UI and the inference
//! sidecar, each line tagged with its origin. By default it holds no lore: ids, lengths, hashes and durations
//! only. Free text reaches the log only as a length and a hash (`text_summary`), except AI text when the DM
//! turns verbose AI logging on (`ai_text`). Nothing here talks to the network.

mod bundle;
mod log;
mod redact;
mod session;
mod settings;
mod system;
mod time;
mod zip;

pub use bundle::{bundle_file_name, write_bundle, BundleContents};
pub use log::{
    current_log_path, global, install_global, log, log_command, log_engine_event, log_ui,
    CommandFailure, Level, LogConfig, Logger, Origin, UiEntry, UiError, DEFAULT_LOG_FILES,
    DEFAULT_MAX_LOG_BYTES,
};
pub use redact::{ai_text, hash_text, text_summary};
pub use session::{begin_session, end_session, install_panic_hook, PreviousExit};
pub use settings::{load_settings, save_settings, settings_snapshot, DiagnosticSettings};
pub use system::{
    driver_version_text, luid_text, os_info, uuid_text, vulkan_devices, AdapterUsage, GpuDevice,
    MemoryHeap, OsInfo,
};
pub use time::{now_ms, utc_millis_text};
