//! The lore benchmark's command line. The rules are in the library.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use inference::{ModelFolder, MODEL_FOLDER_ENV};
use world_bench::{
    check, export, judge_lines, model_tiers, parse_args, read_contexts, real_models, rescore, run,
    run_lock_file, score_answers, sweep, write_requests, BenchError, Command, Contexts, Models,
    RunPlan, HARNESS_FILE, PROMPTS_FILE, REAL_ENV, REPORT_FILE, USAGE,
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
        Command::Export { folders, out } => export_prompts(&folders, &out).map(|()| true),
        Command::Score {
            folders,
            answers,
            out,
        } => score_file(&folders, &answers, &out).map(|()| true),
        Command::Rescore {
            folders,
            out,
            hedge,
        } => rescore_folder(&folders, &out, hedge).map(|()| true),
        Command::Requests {
            folders,
            out,
            contexts,
            aids,
            answering,
        } => write_requests_file(&folders, &out, contexts.as_deref(), &aids, answering)
            .map(|()| true),
        Command::Judge { folders, harness } => judge_stdin(&folders, harness).map(|()| true),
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
    let models = real_models_for(out)?;
    let output = sweep(&models, folder, tiers, reply_limit, out)?;
    print_done(output.records.len(), out);
    Ok(())
}

fn run_plan(folders: &[PathBuf], plan: &RunPlan, out: &Path) -> Result<(), BenchError> {
    let models = real_models_for(out)?;
    let output = run(&models, folders, plan, out)?;
    print_done(output.records.len(), out);
    Ok(())
}

fn export_prompts(folders: &[PathBuf], out: &Path) -> Result<(), BenchError> {
    let prompts = export(folders, out)?;
    println!(
        "{} prompts: {}",
        prompts.len(),
        out.join(PROMPTS_FILE).display()
    );
    Ok(())
}

fn score_file(folders: &[PathBuf], answers: &Path, out: &Path) -> Result<(), BenchError> {
    let output = score_answers(folders, answers, out, &run_lock_file())?;
    print_done(output.records.len(), out);
    Ok(())
}

fn rescore_folder(folders: &[PathBuf], out: &Path, hedge: bool) -> Result<(), BenchError> {
    rescore(folders, out, hedge)?;
    println!("Report: {}", out.join(HARNESS_FILE).display());
    Ok(())
}

/// `world_bench::write_requests`: the request of each question, one JSON line each, in `out`.
fn write_requests_file(
    folders: &[PathBuf],
    out: &Path,
    contexts: Option<&Path>,
    aids: &[world_bench::Aid],
    answering: world_bench::Answering,
) -> Result<(), BenchError> {
    let contexts = match contexts {
        Some(path) => read_contexts(path)?,
        None => Contexts::default(),
    };
    let count = write_requests(folders, out, &contexts, aids, answering)?;
    println!("{count} requests: {}", out.display());
    Ok(())
}

/// `world_bench::judge_lines` over standard input and output: one verdict per reply line.
fn judge_stdin(folders: &[PathBuf], harness: bool) -> Result<(), BenchError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    judge_lines(folders, harness, stdin.lock(), stdout.lock())?;
    Ok(())
}

/// The models of a real run, refused unless opted in. The opt-in is checked before anything else.
fn real_models_for(out: &Path) -> Result<Models, BenchError> {
    let app_data = std::env::var_os("APPDATA").map_or_else(PathBuf::new, PathBuf::from);
    let models = ModelFolder::resolve(
        &app_data.join(APP_DATA_FOLDER),
        std::env::var_os(MODEL_FOLDER_ENV),
    );
    real_models(std::env::var_os(REAL_ENV), &models, out)
}

/// The last line of a run: how many records there are and where the report is.
fn print_done(records: usize, out: &Path) {
    println!(
        "{records} records. Report: {}",
        out.join(REPORT_FILE).display()
    );
}
