//! The shell's side of diagnostics (ADR 0021): opens the log at startup, logs every engine command,
//! forwards the front end's lines, and exports the diagnostic bundle. The rules live in the `diagnostics`
//! crate.

use std::any::Any;
use std::cell::RefCell;
use std::fmt::Display;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Instant;

use diagnostics::{
    begin_session, bundle_file_name, install_global, install_panic_hook, load_settings, log,
    log_command, log_engine_event, log_ui as write_ui, now_ms, os_info, save_settings,
    settings_snapshot, vulkan_devices, write_bundle, BundleContents, CommandFailure,
    DiagnosticSettings, Level, LogConfig, Logger, Origin, PreviousExit, UiEntry,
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

/// The async commands. The handler only starts them, so `logged` would see each end at once and well;
/// instead each logs its own line through `tracked`. A test checks this list against the sources.
const ASYNC_COMMANDS: [&str; 21] = [
    "gpu_picker",
    "choose_gpu",
    "recheck_ai",
    "ai_generate",
    "ai_session_proposals",
    "model_download_plan",
    "download_models",
    "search_lore",
    "ask_lore",
    "save_conversation",
    "list_conversations",
    "load_conversation",
    "delete_conversation",
    "onboarding_turn",
    "onboarding_redo",
    "onboarding_summary",
    "save_onboarding_summary",
    "list_onboarding_summaries",
    "load_onboarding_summary",
    "delete_onboarding_summary",
    "world_rules_status",
];

/// Runs an async command's body and logs its line when it ends: name, the whole duration across every
/// await, and the outcome. A failure's kind comes from `record_failure` when the error went through it,
/// else it is "Other". Never logs the error text.
pub async fn tracked<T, E>(
    name: &'static str,
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    tracked_into(diagnostics::global(), name, work).await
}

async fn tracked_into<T, E>(
    logger: Option<Logger>,
    name: &str,
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    let start = Instant::now();
    let (result, recorded) = CaptureFailure {
        work: Box::pin(work),
    }
    .await;
    let failure = result.as_ref().err().map(|_| {
        recorded.unwrap_or_else(|| CommandFailure {
            kind: "Other".to_string(),
            detail: None,
        })
    });
    if let Some(logger) = logger {
        log_command(&logger, name, start.elapsed(), failure.as_ref());
    }
    result
}

/// Polls a command's future and keeps the failure `record_failure` noted during the poll that finished it.
/// Each poll starts clean, so a failure noted by another task on the same thread never leaks in.
struct CaptureFailure<F> {
    work: Pin<Box<F>>,
}

impl<F: Future> Future for CaptureFailure<F> {
    type Output = (F::Output, Option<CommandFailure>);

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        FAILURE.with(|f| f.borrow_mut().take());
        let polled = self.work.as_mut().poll(cx);
        let recorded = FAILURE.with(|f| f.borrow_mut().take());
        polled.map(|output| (output, recorded))
    }
}

/// Wraps the command handler so each engine command leaves a line: name, duration, outcome.
pub fn logged<R: Runtime>(
    handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let name = invoke.message.command().to_string();
        if is_logging_command(&name) || ASYNC_COMMANDS.contains(&name.as_str()) {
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
    // The engine's events (Checkpoints, World identity changes) go to the same log (ADR 0021).
    if let Some(logger) = diagnostics::global() {
        world_engine::set_event_sink(Box::new(move |e| {
            log_engine_event(
                &logger,
                e.event,
                &e.ids,
                &e.text,
                e.failure,
                e.reason.map(|r| r.as_str()),
            )
        }));
    }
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
pub fn export_diagnostic_bundle(app: AppHandle, state: State<DiagState>) -> Result<String, String> {
    let Some(logger) = diagnostics::global() else {
        return Err("The log is not running, so there is nothing to export.".to_string());
    };
    let contents = BundleContents {
        log_files: logger.log_files(),
        system_info: json!({
            "app_version": env!("CARGO_PKG_VERSION"),
            "os": os_info(),
            "vulkan_devices": vulkan_devices(),
            "ai_backend": app.try_state::<crate::ai::AiShell>().map(|ai| ai.backend_id()),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `#[tauri::command] pub async fn` in the shell's sources, by name, with its file's text.
    fn async_commands() -> Vec<(String, String)> {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&src).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let mut after_attribute = false;
            for line in text.lines().map(str::trim) {
                if line == "#[tauri::command]" {
                    after_attribute = true;
                    continue;
                }
                if after_attribute {
                    if let Some(rest) = line.strip_prefix("pub async fn ") {
                        let name: String = rest
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        found.push((name, text.clone()));
                    }
                }
                after_attribute = false;
            }
        }
        found.sort();
        found
    }

    #[test]
    fn every_async_command_logs_its_own_outcome() {
        let commands = async_commands();
        assert!(commands.len() >= 10, "the scan found the async commands");
        for (name, text) in &commands {
            assert!(
                text.contains(&format!("diag::tracked(\"{name}\"")),
                "{name} is async, so the handler wrapper only sees it start: wrap its body in diag::tracked"
            );
        }
        let mut names: Vec<&str> = commands.iter().map(|(n, _)| n.as_str()).collect();
        let mut listed = ASYNC_COMMANDS.to_vec();
        names.sort_unstable();
        listed.sort_unstable();
        assert_eq!(
            names, listed,
            "ASYNC_COMMANDS lists exactly the async commands"
        );
    }

    fn lines(dir: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(diagnostics::current_log_path(dir))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    async fn slow() {
        tauri::async_runtime::spawn_blocking(|| {
            std::thread::sleep(std::time::Duration::from_millis(60))
        })
        .await
        .unwrap();
    }

    #[test]
    fn an_async_command_logs_its_real_duration_and_failure() {
        let dir = tempfile::tempdir().unwrap();
        let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
        let result: Result<(), String> =
            tauri::async_runtime::block_on(tracked_into(Some(logger), "ask_lore", async {
                slow().await;
                let missing = dir.path().join("missing.world");
                world_engine::world_revision(&missing).map_err(crate::to_message)?;
                Ok(())
            }));
        assert!(result.is_err());

        let line = lines(dir.path()).pop().unwrap();
        assert_eq!(line["command"], "ask_lore");
        assert_eq!(line["ok"], false);
        assert!(line["ms"].as_f64().unwrap() >= 50.0, "{line}");
        assert_ne!(
            line["error_kind"], "Other",
            "the engine error's kind: {line}"
        );
        assert!(
            !line.to_string().contains("missing.world"),
            "no error text: {line}"
        );
    }

    #[test]
    fn an_async_command_that_fails_without_an_engine_error_is_other_and_success_is_ok() {
        let dir = tempfile::tempdir().unwrap();
        let logger = Logger::open(LogConfig::new(dir.path())).unwrap();
        let failed: Result<(), String> = tauri::async_runtime::block_on(tracked_into(
            Some(logger.clone()),
            "ai_generate",
            async {
                slow().await;
                Err("The model said no about Harasia".to_string())
            },
        ));
        assert!(failed.is_err());
        let ok: Result<u32, String> =
            tauri::async_runtime::block_on(tracked_into(Some(logger), "search_lore", async {
                slow().await;
                Ok(7)
            }));
        assert_eq!(ok, Ok(7));

        let all = lines(dir.path());
        let [failed, ok] = &all[all.len() - 2..] else {
            panic!("two lines: {all:?}")
        };
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["error_kind"], "Other");
        assert!(!failed.to_string().contains("Harasia"));
        assert_eq!(ok["command"], "search_lore");
        assert_eq!(ok["ok"], true);
        assert!(ok["ms"].as_f64().unwrap() >= 50.0, "{ok}");
    }
}
