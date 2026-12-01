//! The shell's side of diagnostics (ADR 0021): opens the log at startup, logs every engine command,
//! forwards the front end's lines, and exports the diagnostic bundle. The rules live in the `diagnostics`
//! crate.

use std::any::Any;
use std::cell::RefCell;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Instant;

use diagnostics::{
    begin_session, bundle_file_name, install_global, install_panic_hook, load_settings, log,
    log_command, log_ui as write_ui, now_ms, os_info, save_settings, settings_snapshot,
    vulkan_devices, write_bundle, BundleContents, CommandFailure, DiagnosticSettings, Level,
    LogConfig, Logger, Origin, PreviousExit, UiEntry,
};
use serde_json::json;
use tauri::ipc::Invoke;
use tauri::{AppHandle, Manager, Runtime, State};

/// What the shell keeps about diagnostics for the whole run.
pub struct DiagState {
    data_dir: PathBuf,
    settings_file: PathBuf,
    export_dir: PathBuf,
    previous: PreviousExit,
}

thread_local! {
    /// The failure of the command now running on this thread, set by `record_failure`.
    static FAILURE: RefCell<Option<CommandFailure>> = const { RefCell::new(None) };
}

/// Notes why the running command failed, for the log: the engine error's kind and code-level detail, never
/// its message (which can quote Node titles).
pub fn record_failure<E: Display + 'static>(error: &E) {
    let failure = match (error as &dyn Any).downcast_ref::<world_engine::EngineError>() {
        Some(e) => CommandFailure {
            kind: e.kind().to_string(),
            detail: e.diagnostic_detail(),
        },
        None => CommandFailure {
            kind: "Other".to_string(),
            detail: None,
        },
    };
    FAILURE.with(|f| *f.borrow_mut() = Some(failure));
}

/// Commands that are not engine work: logging them would log the logging.
fn is_logging_command(name: &str) -> bool {
    matches!(
        name,
        "log_ui" | "diagnostic_settings" | "set_diagnostic_settings" | "previous_exit"
    ) || name.starts_with("plugin:")
}

/// Wraps the command handler so each engine command leaves a line: name, duration, outcome.
pub fn logged<R: Runtime>(
    handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let name = invoke.message.command().to_string();
        if is_logging_command(&name) {
            return handler(invoke);
        }
        FAILURE.with(|f| f.borrow_mut().take());
        let start = Instant::now();
        let handled = handler(invoke);
        let failure = FAILURE.with(|f| f.borrow_mut().take());
        if let Some(logger) = diagnostics::global() {
            log_command(&logger, &name, start.elapsed(), failure.as_ref());
        }
        handled
    }
}

/// Opens the log, installs the panic hook, notes how the last run ended and logs this launch.
pub fn init(app: &AppHandle, data_dir: &Path) -> Result<(), String> {
    let settings_file = data_dir.join("settings.json");
    let settings = load_settings(&settings_file);
    let logger = Logger::open(LogConfig::new(data_dir.join("logs"))).map_err(|e| e.to_string())?;
    logger.set_debug(settings.debug_logging);
    logger.set_verbose_ai(settings.verbose_ai_logging);
    install_global(logger);
    install_panic_hook(data_dir.join("logs"));
    let previous = begin_session(&data_dir.join("logs")).unwrap_or_default();

    log(
        Level::Info,
        Origin::Engine,
        "launch",
        json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "os": os_info(),
            "previous_exit_unclean": previous.unclean,
            "previous_exit_panicked": previous.panicked,
            "debug_logging": settings.debug_logging,
            "verbose_ai_logging": settings.verbose_ai_logging,
        }),
    );
    // Probing Vulkan loads the graphics driver, which can be slow or crash on a broken one: do it off the
    // startup path, after the launch line is already on disk.
    std::thread::spawn(|| {
        let devices = vulkan_devices();
        log(
            Level::Info,
            Origin::Engine,
            "vulkan_devices",
            json!({ "count": devices.len(), "devices": devices }),
        );
    });

    // The bundle goes where a friend can find it: the Desktop. With the data folder overridden (the e2e
    // harness) it stays inside that folder so tests never write to a person's Desktop.
    let export_dir = if std::env::var_os("DM_WORLD_DATA_DIR").is_some_and(|v| !v.is_empty()) {
        data_dir.join("exports")
    } else {
        app.path()
            .desktop_dir()
            .unwrap_or_else(|_| data_dir.join("exports"))
    };
    app.manage(DiagState {
        data_dir: data_dir.to_path_buf(),
        settings_file,
        export_dir,
        previous,
    });
    Ok(())
}

/// Ends the run cleanly: the next launch will not offer a bundle.
pub fn end(app: &AppHandle) {
    if let Some(state) = app.try_state::<DiagState>() {
        log(Level::Info, Origin::Engine, "exit", json!({}));
        diagnostics::end_session(&state.data_dir.join("logs"));
    }
}

#[tauri::command]
pub fn log_ui(entry: UiEntry) {
    if let Some(logger) = diagnostics::global() {
        write_ui(&logger, entry);
    }
}

#[tauri::command]
pub fn diagnostic_settings(state: State<DiagState>) -> DiagnosticSettings {
    load_settings(&state.settings_file)
}

#[tauri::command]
pub fn set_diagnostic_settings(
    state: State<DiagState>,
    settings: DiagnosticSettings,
) -> Result<DiagnosticSettings, String> {
    save_settings(&state.settings_file, &settings).map_err(|e| e.to_string())?;
    if let Some(logger) = diagnostics::global() {
        logger.set_debug(settings.debug_logging);
        logger.set_verbose_ai(settings.verbose_ai_logging);
    }
    log(
        Level::Info,
        Origin::Engine,
        "diagnostic_settings",
        json!({
            "debug_logging": settings.debug_logging,
            "verbose_ai_logging": settings.verbose_ai_logging,
        }),
    );
    Ok(settings)
}

/// How the last run ended, so the front end can offer the bundle after a crash.
#[tauri::command]
pub fn previous_exit(state: State<DiagState>) -> PreviousExit {
    state.previous
}

/// Writes the bundle and returns the full path of the zip.
#[tauri::command]
pub fn export_diagnostic_bundle(state: State<DiagState>) -> Result<String, String> {
    let Some(logger) = diagnostics::global() else {
        return Err("The log is not running, so there is nothing to export.".to_string());
    };
    let contents = BundleContents {
        log_files: logger.log_files(),
        system_info: json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "os": os_info(),
            "vulkan_devices": vulkan_devices(),
        }),
        settings: settings_snapshot(&state.settings_file),
    };
    let path = write_bundle(&state.export_dir, now_ms(), &contents).map_err(|e| {
        log(
            Level::Warn,
            Origin::Engine,
            "bundle_failed",
            json!({ "io_kind": format!("{:?}", e.kind()) }),
        );
        format!(
            "Could not save the diagnostic bundle in {}: {e}",
            state.export_dir.display()
        )
    })?;
    log(
        Level::Info,
        Origin::Engine,
        "bundle_exported",
        json!({ "file": bundle_file_name(now_ms()) }),
    );
    Ok(path.to_string_lossy().into_owned())
}
