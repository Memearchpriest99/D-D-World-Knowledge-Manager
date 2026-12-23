//! The command line: the arguments as a value, and the program itself where no GPU is needed.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Output};
use std::time::Duration;

use tempfile::TempDir;
use world_bench::{parse_args, Command, Mode, RunPlan, DEFAULT_OUT};

fn parse(line: &str) -> Result<Command, String> {
    let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    parse_args(&args)
}

fn tiny() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny")
}

/// Runs the program without the opt-in, and with a model folder that holds nothing.
fn program(dir: &TempDir, args: &[&str]) -> Output {
    Process::new(env!("CARGO_BIN_EXE_world-bench"))
        .args(args)
        .current_dir(dir.path())
        .env_remove("DM_AI_REAL")
        .env("DM_WORLD_AI_DIR", dir.path())
        .env("APPDATA", dir.path())
        .output()
        .unwrap()
}

#[test]
fn check_takes_world_folders() {
    let folders = vec![PathBuf::from("a"), PathBuf::from("b")];
    assert_eq!(parse("check a b"), Ok(Command::Check { folders }));
}

#[test]
fn run_takes_the_whole_plan() {
    let expected = Command::Run {
        folders: vec!["a".into(), "b".into()],
        plan: RunPlan {
            models: vec!["small".into(), "large".into()],
            modes: vec![Mode::Full, Mode::SearchOnly, Mode::FactsSupplied],
            temperatures: vec![0.0, 0.3, 0.6],
            repeats: 3,
            reply_limit: Duration::from_secs(60),
        },
        out: "there".into(),
    };
    let line = "run a --models small,large --modes full,search,facts b --temperatures 0,0.3,0.6 \
                --repeats 3 --timeout 60 --out there";
    assert_eq!(parse(line), Ok(expected));
}

#[test]
fn what_run_is_not_told_has_a_default() {
    let expected = Command::Run {
        folders: vec!["a".into()],
        plan: RunPlan {
            models: vec!["large".into()],
            modes: vec![Mode::SearchOnly, Mode::FactsSupplied, Mode::Full],
            temperatures: vec![0.0],
            repeats: 1,
            reply_limit: Duration::from_secs(120),
        },
        out: DEFAULT_OUT.into(),
    };
    assert_eq!(parse("run a --models large"), Ok(expected));
}

#[test]
fn sweep_takes_one_world_and_no_temperatures() {
    let sweep = |seconds, out: &str| Command::Sweep {
        folder: "a".into(),
        models: vec!["small".into(), "large".into()],
        reply_limit: Duration::from_secs(seconds),
        out: out.into(),
    };
    assert_eq!(
        parse("sweep a --models small,large"),
        Ok(sweep(120, DEFAULT_OUT))
    );
    assert_eq!(
        parse("sweep --out there --models small,large a --timeout 60"),
        Ok(sweep(60, "there"))
    );
}

#[test]
fn a_mistake_in_the_arguments_is_named() {
    for (line, named) in [
        ("", "command"),
        ("sweep a", "sweep"),
        ("check", "World folder"),
        ("check a --models large", "--models"),
        ("run --models large", "World folder"),
        ("run a", "--models"),
        ("run a --models", "--models"),
        ("run a --models large --models small", "--models"),
        ("run a --models large --fast", "--fast"),
        ("run a --models large --modes full,guess", "guess"),
        ("run a --models large --temperatures 0,warm", "warm"),
        ("run a --models large --repeats 1.5", "1.5"),
        ("run a --models large --timeout -1", "-1"),
        ("sweep --models large", "World folder"),
        ("sweep first second --models large", "second"),
        ("sweep a", "--models"),
        ("sweep a --models large --out", "--out"),
        ("sweep a --models large --temperatures 0", "--temperatures"),
        ("sweep a --models large --modes full", "--modes"),
        ("sweep a --models large --timeout soon", "soon"),
    ] {
        let mistake = parse(line).unwrap_err();
        assert!(mistake.contains(named), "{line:?}: {mistake}");
        assert_eq!(mistake.lines().count(), 1, "{line:?}: {mistake}");
    }
}

#[test]
fn the_program_checks_a_world_folder_without_the_opt_in() {
    let dir = tempfile::tempdir().unwrap();
    let good = program(&dir, &["check", tiny().to_str().unwrap()]);
    let text = String::from_utf8(good.stdout).unwrap();
    assert!(text.contains("World tiny: no problems"), "{text}");
    assert_eq!(good.status.code(), Some(0));

    let bad = dir.path().join("bad");
    fs::create_dir(&bad).unwrap();
    fs::copy(tiny().join("facts.json"), bad.join("facts.json")).unwrap();
    let questions = fs::read_to_string(tiny().join("questions.json")).unwrap();
    fs::write(
        bad.join("questions.json"),
        questions.replace("q002", "q001"),
    )
    .unwrap();
    let found = program(
        &dir,
        &["check", tiny().to_str().unwrap(), bad.to_str().unwrap()],
    );
    let text = String::from_utf8(found.stdout).unwrap();
    assert!(text.contains("World tiny: no problems"), "{text}");
    assert!(
        text.contains("- q001: another question has the same id"),
        "{text}"
    );
    assert_eq!(found.status.code(), Some(1));
}

#[test]
fn the_program_refuses_to_run_without_the_opt_in() {
    let dir = tempfile::tempdir().unwrap();
    let refused = program(
        &dir,
        &[
            "run",
            tiny().to_str().unwrap(),
            "--models",
            "large",
            "--out",
            "out",
        ],
    );
    let text = String::from_utf8(refused.stderr).unwrap();
    assert!(text.contains("DM_AI_REAL=1"), "{text}");
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn the_program_refuses_to_sweep_without_the_opt_in() {
    let dir = tempfile::tempdir().unwrap();
    let world = tiny();
    let args = ["sweep", world.to_str().unwrap(), "--models", "large"];
    let refused = program(&dir, &args);
    let text = String::from_utf8(refused.stderr).unwrap();
    assert!(text.contains("DM_AI_REAL=1"), "{text}");
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn wrong_arguments_print_the_usage() {
    let dir = tempfile::tempdir().unwrap();
    let refused = program(&dir, &["sweep"]);
    let text = String::from_utf8(refused.stderr).unwrap();
    assert!(
        text.contains("sweep") && text.contains("Usage:") && text.contains("--temperatures"),
        "{text}"
    );
    assert_eq!(refused.status.code(), Some(2));
}
