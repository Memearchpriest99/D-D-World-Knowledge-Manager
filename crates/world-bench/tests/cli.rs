//! The command line: the arguments as a value, and the program itself where no GPU is needed.
use crate::common::tiny;
use std::fs;
use std::path::PathBuf;
use std::process::{Command as Process, Output};
use std::time::Duration;

use tempfile::TempDir;
use world_bench::{parse_args, Answering, Command, Mode, Retrieval, RunPlan, Wording, DEFAULT_OUT};

fn parse(line: &str) -> Result<Command, String> {
    let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
    parse_args(&args)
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
            aids: Vec::new(),
            building_only: false,
            multi_step_only: false,
            models: vec!["small".into(), "large".into()],
            modes: vec![Mode::Full, Mode::SearchOnly, Mode::FactsSupplied],
            temperatures: Some(vec![0.0, 0.3, 0.6]),
            repeats: 3,
            reply_limit: Duration::from_secs(60),
            wording: Wording::Current,
            answering: Answering::default(),
            retrieval: Retrieval::current(),
            questions_only: false,
        },
        out: "there".into(),
    };
    let line = "run a --models small,large --modes full,search,facts b --temperatures 0,0.3,0.6 \
                --repeats 3 --timeout 60 --out there";
    assert_eq!(parse(line), Ok(expected));
}

#[test]
fn run_asks_the_lore_assistant_when_told_to() {
    let Ok(Command::Run { plan, .. }) = parse("run a --models large --modes full,assistant") else {
        panic!("not a run");
    };
    assert_eq!(plan.modes, [Mode::Full, Mode::LoreAssistant]);
    let mistake = parse("run a --models large --modes guess").unwrap_err();
    assert!(mistake.contains("assistant"), "{mistake}");
}

#[test]
fn what_run_is_not_told_has_a_default() {
    let expected = Command::Run {
        folders: vec!["a".into()],
        plan: RunPlan {
            aids: Vec::new(),
            building_only: false,
            multi_step_only: false,
            models: vec!["large".into()],
            modes: vec![Mode::SearchOnly, Mode::FactsSupplied, Mode::Full],
            temperatures: None,
            repeats: 1,
            reply_limit: Duration::from_secs(120),
            wording: Wording::Current,
            answering: Answering::default(),
            retrieval: Retrieval::current(),
            questions_only: false,
        },
        out: DEFAULT_OUT.into(),
    };
    assert_eq!(parse("run a --models large"), Ok(expected));
}

#[test]
fn run_takes_a_retrieval_and_questions_only() {
    let Ok(Command::Run { plan, .. }) =
        parse("run a --models large --retrieval cutoff-none+titles --questions-only")
    else {
        panic!("not a run");
    };
    assert_eq!(
        plan.retrieval,
        Retrieval::parse("cutoff-none+titles").unwrap()
    );
    assert!(plan.questions_only);
    let mistake = parse("run a --models large --retrieval cutoff-2").unwrap_err();
    assert!(mistake.contains("cutoff-2"), "{mistake}");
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
fn export_takes_world_folders_and_an_output_folder() {
    let export = |out: &str| Command::Export {
        folders: vec!["a".into(), "b".into()],
        out: out.into(),
    };
    assert_eq!(parse("export a b"), Ok(export(DEFAULT_OUT)));
    assert_eq!(parse("export a --out there b"), Ok(export("there")));
}

#[test]
fn score_takes_world_folders_and_an_answers_file() {
    let score = |out: &str| Command::Score {
        folders: vec!["a".into(), "b".into()],
        answers: "sonnet.json".into(),
        out: out.into(),
    };
    assert_eq!(
        parse("score a b --answers sonnet.json"),
        Ok(score(DEFAULT_OUT))
    );
    assert_eq!(
        parse("score --out there --answers sonnet.json a b"),
        Ok(score("there"))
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
        ("export", "World folder"),
        ("export a --models large", "--models"),
        ("export a --out", "--out"),
        ("score --answers f.json", "World folder"),
        ("score a", "score needs --answers"),
        ("score a --answers", "--answers"),
        ("score a --answers f.json --answers g.json", "--answers"),
        ("score a --answers f.json --models large", "--models"),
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
fn the_program_exports_prompts_and_scores_answers_without_the_opt_in() {
    let dir = tempfile::tempdir().unwrap();
    let temp = dir.path().join("temp");
    fs::create_dir(&temp).unwrap();
    let world = tiny();
    // Its own temporary folder, so that a real run on this machine does not hold the lock.
    let in_temp = |args: &[&str]| {
        Process::new(env!("CARGO_BIN_EXE_world-bench"))
            .args(args)
            .current_dir(dir.path())
            .env_remove("DM_AI_REAL")
            .envs(["TMP", "TEMP", "TMPDIR"].map(|name| (name, &temp)))
            .output()
            .unwrap()
    };
    let exported = in_temp(&["export", world.to_str().unwrap(), "--out", "out"]);
    let text = String::from_utf8(exported.stdout).unwrap();
    assert!(
        text.contains("6 prompts") && text.contains("reference-prompts.md"),
        "{text}"
    );
    assert_eq!(exported.status.code(), Some(0));

    let answer = |answers: &str| {
        let content = format!(r#"{{"model": "claude-sonnet", "answers": {{{answers}}}}}"#);
        fs::write(dir.path().join("sonnet.json"), content).unwrap();
        let folder = world.to_str().unwrap();
        in_temp(&["score", folder, "--answers", "sonnet.json", "--out", "out"])
    };
    let refused = answer(r#""tiny/q001": "Queen Ilse [3].""#);
    let text = String::from_utf8(refused.stderr).unwrap();
    assert!(text.contains("tiny/q002"), "{text}");
    assert_eq!(refused.status.code(), Some(1));

    let all: Vec<String> = (1..=6)
        .map(|i| format!(r#""tiny/q00{i}": "Queen Ilse [3].""#))
        .collect();
    let scored = answer(&all.join(", "));
    let text = String::from_utf8(scored.stdout).unwrap();
    assert!(text.contains("6 records"), "{text}");
    assert_eq!(scored.status.code(), Some(0));
    let report = fs::read_to_string(dir.path().join("out/report.md")).unwrap();
    assert!(report.contains("| tiny | claude-sonnet |"), "{report}");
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

#[test]
fn only_takes_the_single_message_building_tasks_or_the_multi_step_ones() {
    let only = |line: &str| {
        let Ok(Command::Run { plan, .. }) = parse(line) else {
            panic!("not a run: {line}");
        };
        (plan.building_only, plan.multi_step_only)
    };
    assert_eq!(only("run a --models large --only building"), (true, false));
    assert_eq!(
        only("run a --models large --only multi-step"),
        (false, true)
    );
    let mistake = parse("run a --models large --only questions").unwrap_err();
    assert!(mistake.contains("building or multi-step"), "{mistake}");
}
