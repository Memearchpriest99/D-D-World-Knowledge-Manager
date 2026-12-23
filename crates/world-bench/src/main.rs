//! The lore benchmark's command line. The rules are in the library.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use inference::{ModelFolder, MODEL_FOLDER_ENV};
use world_bench::{
    check, model_tiers, parse_args, real_models, run, BenchError, Command, RunPlan, REAL_ENV,
    REPORT_FILE, USAGE,
};

/// The app's folder in the user's application data (`identifier` in src-tauri/tauri.conf.json), where the app
/// installs its models.
const APP_DATA_FOLDER: &str = "app.dmworld.knowledgegraph";

/// Exits with 0 when all is well, 1 for a problem found by `check` or a run that stopped, 2 for wrong arguments.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(command) => command,
        Err(mistake) => {
            eprintln!("{mistake}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let done = match command {
        Command::Check { folders } => check_folders(&folders),
        Command::Run { folders, plan, out } => run_plan(&folders, &plan, &out).map(|()| true),
        Command::Sweep {
            folder,
            models,
            reply_limit,
            out,
        } => run_sweep(&folder, &models, reply_limit, &out).map(|()| true),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Prints the review sheet of every folder. Whether none has a problem.
fn check_folders(folders: &[PathBuf]) -> Result<bool, BenchError> {
    let tiers = model_tiers()?;
    let mut ready = true;
    for folder in folders {
        let found = check(folder, &tiers)?;
        ready &= found.problems.is_empty();
        println!("{found}");
    }
    Ok(ready)
}

/// As `run_plan`, for `world_bench::sweep`: the same models, opt-in and last line.
fn run_sweep(
    folder: &Path,
    tiers: &[String],
    reply_limit: Duration,
    out: &Path,
) -> Result<(), BenchError> {
    let _ = (folder, tiers, reply_limit, out);
    todo!("ticket 08")
}

fn run_plan(folders: &[PathBuf], plan: &RunPlan, out: &Path) -> Result<(), BenchError> {
    let app_data = std::env::var_os("APPDATA").map_or_else(PathBuf::new, PathBuf::from);
    let models = ModelFolder::resolve(
        &app_data.join(APP_DATA_FOLDER),
        std::env::var_os(MODEL_FOLDER_ENV),
    );
    let models = real_models(std::env::var_os(REAL_ENV), &models, out)?;
    let output = run(&models, folders, plan, out)?;
    println!(
        "{} records. Report: {}",
        output.records.len(),
        out.join(REPORT_FILE).display()
    );
    Ok(())
}
