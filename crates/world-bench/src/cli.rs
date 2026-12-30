//! The command line, as a value.

use std::path::PathBuf;
use std::time::Duration;

use crate::answering::Answering;
use crate::{Aid, Mode, Retrieval, RunPlan, Wording, DEFAULT_OUT};

/// How the command is used; printed with every mistake in it.
pub const USAGE: &str = "\
Usage:
  world-bench check <World folder>...
      Checks World folders for mistakes. Needs no GPU.
  world-bench run <World folder>... --models <ids> [options]
      Asks the local models and writes the records and a report. Needs DM_AI_REAL=1.
      Continues the run that is in the output folder.
  world-bench sweep <World folder> --models <ids> [--timeout <seconds>] [--out <folder>]
      Chooses each model's temperature on the 300-Node World: facts and full, once at 0 and
      three times each at 0.3 and 0.6. Needs DM_AI_REAL=1. Continues as run does. Then run
      the larger Worlds at the chosen temperature into the same output folder.
  world-bench export <World folder>... [--out <folder>]
      Writes the Facts supplied prompts to reference-prompts.md in the output folder, for a
      reference model to answer. Needs no GPU.
  world-bench score <World folder>... --answers <file> [--out <folder>]
      Scores a reference model's answers to those prompts and adds them to the records and the
      report in the same output folder. Give the World folders that were exported. The file:
      {\"model\": \"claude-sonnet\", \"answers\": {\"<prompt id>\": \"<reply>\"}}. Needs no GPU.
  world-bench rescore <World folder>... [--out <folder>] [--rules <rules>]
      Scores the replies saved in the output folder again with the harness rules (repairs
      by code) and writes report-harness.md there, with and without them. The records and
      report.md stay as they are. --rules: citations (default), or citations+hedge, which
      also turns a reply that is only hedged non-answers into the refusal. Needs no GPU.
  world-bench requests <World folder>... --out <file.jsonl> [--contexts <file.json>] [--aids <list>]
                       [--answering <rules>]
      Writes the request each question sends in Facts supplied, one JSON line each (world, id,
      type, messages, schema, maxTokens, ids). Needs no GPU and no model. --contexts is an object
      {\"<folder>\": {\"<question id>\": [\"key\", ...]}} giving the exact context Nodes of questions.
      --aids and --answering are as run's.
  world-bench judge <World folder>... [--harness]
      Reads one JSON line per reply on stdin ({\"world\", \"id\", \"reply\", \"context\"}) and writes one
      verdict line per reply, flushed: first {\"ready\": <Worlds>}. Needs no GPU and no model.
      --harness applies the harness repairs before judging.

Options of run:
  --models <ids>          Model Tiers, such as small,large
  --modes <modes>         search, facts, full, assistant (default: the first three).
                          assistant is the app's Lore Assistant, asked once at its own
                          temperature. It is reported apart and has no verdict.
                          Building tasks are asked in facts and full only.
  --temperatures <list>   such as 0,0.3,0.6 (default: the one the records in the output folder
                          choose for the model's questions, as after a sweep, or else 0)
  --repeats <n>           times each question is asked at each temperature (default: 1)
  --timeout <seconds>     the most time for one reply (default: 120)
  --wording <name>        current, example (default: current). example appends a worked
                          example to the instructions in facts and full, to tell a fault
                          of the prompt from one of the model. search and assistant do not
                          use it. One output folder holds one wording.
  --only <tasks>          building asks only the single-message building tasks, multi-step only
                          those of several messages (default: everything)
  --answering <rules>     sentence, json, check, joined by + (default: current, none). Asks the questions in
                          Full and Facts supplied with the answering rules of ADR 0033's experiments: sentence
                          adds one sentence, json constrains the answer to three fields, check trims the answer
                          with a second call. One output folder holds one.
  --retrieval <parts>     Search only and Full: what retrieval does with its hits (default: current,
                          the app's). Parts joined by +: cutoff-none, cutoff-<score>,
                          relative-<margin>, titles, edges, edges1, edges-named (follows from named
                          Nodes too), near (their neighbours before the hits), budget-<tokens>. One output folder
                          holds one retrieval (the records say which).
  --questions-only        leave out the building tasks in every mode
  --out <folder>          the output folder (default: target/world-bench)
Lists are separated by commas.";

/// What to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Check {
        folders: Vec<PathBuf>,
    },
    Run {
        folders: Vec<PathBuf>,
        plan: RunPlan,
        out: PathBuf,
    },
    /// The arguments of `sweep`.
    Sweep {
        folder: PathBuf,
        models: Vec<String>,
        reply_limit: Duration,
        out: PathBuf,
    },
    /// The arguments of `export`.
    Export {
        folders: Vec<PathBuf>,
        out: PathBuf,
    },
    /// The arguments of `score_answers`.
    Score {
        folders: Vec<PathBuf>,
        answers: PathBuf,
        out: PathBuf,
    },
    /// The arguments of `rescore`.
    Rescore {
        folders: Vec<PathBuf>,
        out: PathBuf,
        hedge: bool,
    },
    /// The arguments of `requests`.
    Requests {
        folders: Vec<PathBuf>,
        out: PathBuf,
        contexts: Option<PathBuf>,
        aids: Vec<Aid>,
        answering: Answering,
    },
    /// The arguments of `judge`.
    Judge {
        folders: Vec<PathBuf>,
        harness: bool,
    },
}

/// Reads the arguments (without the program's name) as USAGE says. Options and folders may come in any order.
///
/// What is not given is as in `RunPlan::default` and DEFAULT_OUT; `modes` is then Search only, Facts supplied, Full.
/// The Lore Assistant is asked only when `--modes` names it (`assistant`).
///
/// `sweep` takes one World folder, and of the options only `--models`, `--timeout` and `--out`. `export` takes only
/// `--out`, `score` only `--answers` and `--out`, and `rescore` only `--out` and `--rules`.
///
/// Fails with one line that names the argument that is wrong: no command or an unknown one, no World folder, a second
/// one for `sweep` (naming it), `run` or `sweep` without `--models` or `score` without
/// `--answers` (naming the command and the option), an unknown
/// option (any for `check`), an option without a value or given twice, an unknown
/// mode, a value that is not a number (a whole one for `--repeats` and `--timeout`). Whether the values make sense is
/// left to `run`.
pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let Some((command, rest)) = args.split_first() else {
        return Err(
            "no command given: say check, run, sweep, export, score, rescore, requests or judge"
                .to_string(),
        );
    };
    match command.as_str() {
        "check" => {
            let (folders, _) = split_arguments(rest, &[], "check")?;
            Ok(Command::Check { folders })
        }
        "run" => parse_run(rest),
        "sweep" => parse_sweep(rest),
        "export" => parse_export(rest),
        "score" => parse_score(rest),
        "rescore" => parse_rescore(rest),
        "requests" => parse_requests(rest),
        "judge" => parse_judge(rest),
        other => Err(format!(
            "unknown command {other}: say check, run, sweep, export, score, rescore, requests or judge"
        )),
    }
}

/// The options of `run` (each takes a value) and what they hold.
const RUN_OPTIONS: [&str; 11] = [
    "--models",
    "--modes",
    "--temperatures",
    "--repeats",
    "--timeout",
    "--wording",
    "--aids",
    "--only",
    "--answering",
    "--retrieval",
    "--out",
];

fn parse_run(args: &[String]) -> Result<Command, String> {
    // The flag takes no value, so it is taken out before the options with values are read.
    let questions_only = args.iter().any(|arg| arg == "--questions-only");
    let args: Vec<String> = args
        .iter()
        .filter(|arg| *arg != "--questions-only")
        .cloned()
        .collect();
    let (folders, given) = split_arguments(&args, &RUN_OPTIONS, "run")?;
    let value = |name: &str| given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let Some(models) = value("--models") else {
        return Err("run needs --models, such as --models small,large".to_string());
    };
    let defaults = RunPlan::default();
    let modes = match value("--modes") {
        None => vec![Mode::SearchOnly, Mode::FactsSupplied, Mode::Full],
        Some(text) => text
            .split(',')
            .map(parse_mode)
            .collect::<Result<Vec<Mode>, String>>()?,
    };
    let temperatures = match value("--temperatures") {
        None => defaults.temperatures,
        Some(text) => Some(list("--temperatures", text)?),
    };
    let repeats = match value("--repeats") {
        None => defaults.repeats,
        Some(text) => whole("--repeats", text)?,
    };
    let reply_limit = match value("--timeout") {
        None => defaults.reply_limit,
        Some(text) => Duration::from_secs(whole("--timeout", text)?),
    };
    let wording = match value("--wording") {
        None => defaults.wording,
        Some(text) => parse_wording(text)?,
    };
    let aids = match value("--aids") {
        None => Vec::new(),
        Some(text) => parse_aids(text)?,
    };
    let (building_only, multi_step_only) = match value("--only") {
        None => (false, false),
        Some("building") => (true, false),
        Some("multi-step") => (false, true),
        Some(other) => {
            return Err(format!(
                "unknown --only {other}: say building or multi-step"
            ))
        }
    };
    let answering = match value("--answering") {
        None => defaults.answering,
        Some(text) => Answering::parse(text)?,
    };
    let retrieval = match value("--retrieval") {
        None => defaults.retrieval,
        Some(text) => Retrieval::parse(text)?,
    };
    let out = value("--out").map_or_else(|| PathBuf::from(DEFAULT_OUT), PathBuf::from);
    Ok(Command::Run {
        folders,
        plan: RunPlan {
            models: models.split(',').map(str::to_string).collect(),
            modes,
            temperatures,
            repeats,
            reply_limit,
            wording,
            aids,
            building_only,
            multi_step_only,
            answering,
            retrieval,
            questions_only,
        },
        out,
    })
}

fn parse_sweep(args: &[String]) -> Result<Command, String> {
    let (folders, given) = split_arguments(args, &SWEEP_OPTIONS, "sweep")?;
    if folders.len() > 1 {
        return Err(format!(
            "sweep takes one World folder, and {} is a second one",
            folders[1].display()
        ));
    }
    let value = |name: &str| given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let Some(models) = value("--models") else {
        return Err("sweep needs --models, such as --models small,large".to_string());
    };
    let reply_limit = match value("--timeout") {
        None => RunPlan::default().reply_limit,
        Some(text) => Duration::from_secs(whole("--timeout", text)?),
    };
    let out = value("--out").map_or_else(|| PathBuf::from(DEFAULT_OUT), PathBuf::from);
    Ok(Command::Sweep {
        folder: folders[0].clone(),
        models: models.split(',').map(str::to_string).collect(),
        reply_limit,
        out,
    })
}

fn parse_export(args: &[String]) -> Result<Command, String> {
    let (folders, given) = split_arguments(args, &EXPORT_OPTIONS, "export")?;
    let out = given
        .iter()
        .find(|(n, _)| *n == "--out")
        .map_or_else(|| PathBuf::from(DEFAULT_OUT), |(_, v)| PathBuf::from(v));
    Ok(Command::Export { folders, out })
}

fn parse_score(args: &[String]) -> Result<Command, String> {
    let (folders, given) = split_arguments(args, &SCORE_OPTIONS, "score")?;
    let value = |name: &str| given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let Some(answers) = value("--answers") else {
        return Err("score needs --answers, such as --answers claude-sonnet.json".to_string());
    };
    let out = value("--out").map_or_else(|| PathBuf::from(DEFAULT_OUT), PathBuf::from);
    Ok(Command::Score {
        folders,
        answers: PathBuf::from(answers),
        out,
    })
}

fn parse_rescore(args: &[String]) -> Result<Command, String> {
    let (folders, given) = split_arguments(args, &RESCORE_OPTIONS, "rescore")?;
    let value = |name: &str| given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let out = value("--out").map_or_else(|| PathBuf::from(DEFAULT_OUT), PathBuf::from);
    let hedge = match value("--rules") {
        None | Some("citations") => false,
        Some("citations+hedge") => true,
        Some(other) => {
            return Err(format!(
                "unknown harness rules {other}: say citations or citations+hedge"
            ))
        }
    };
    Ok(Command::Rescore {
        folders,
        out,
        hedge,
    })
}

/// A comma-separated list of aids (`Aid::named`), each one named as the usage says.
fn parse_aids(text: &str) -> Result<Vec<Aid>, String> {
    text.split(',')
        .map(|name| {
            Aid::named(name).ok_or_else(|| {
                let all: Vec<&str> = Aid::ALL.iter().map(|aid| aid.name()).collect();
                format!("unknown aid {name}: say {}", all.join(", "))
            })
        })
        .collect()
}

/// The options of `requests` (each takes a value).
const REQUESTS_OPTIONS: [&str; 4] = ["--out", "--contexts", "--aids", "--answering"];

fn parse_requests(args: &[String]) -> Result<Command, String> {
    let (folders, given) = split_arguments(args, &REQUESTS_OPTIONS, "requests")?;
    let value = |name: &str| given.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    let Some(out) = value("--out") else {
        return Err("requests needs --out, such as --out requests.jsonl".to_string());
    };
    let aids = match value("--aids") {
        None => Vec::new(),
        Some(text) => parse_aids(text)?,
    };
    let answering = match value("--answering") {
        None => Answering::default(),
        Some(text) => Answering::parse(text)?,
    };
    Ok(Command::Requests {
        folders,
        out: PathBuf::from(out),
        contexts: value("--contexts").map(PathBuf::from),
        aids,
        answering,
    })
}

/// `judge` takes World folders and the flag `--harness`, and no option with a value.
fn parse_judge(args: &[String]) -> Result<Command, String> {
    let harness = args.iter().any(|arg| arg == "--harness");
    let rest: Vec<String> = args
        .iter()
        .filter(|arg| *arg != "--harness")
        .cloned()
        .collect();
    let (folders, _) = split_arguments(&rest, &[], "judge")?;
    Ok(Command::Judge { folders, harness })
}

/// The options of `export` (each takes a value).
const EXPORT_OPTIONS: [&str; 1] = ["--out"];

/// The options of `rescore` (each takes a value).
const RESCORE_OPTIONS: [&str; 2] = ["--out", "--rules"];

/// The options of `score` (each takes a value).
const SCORE_OPTIONS: [&str; 2] = ["--answers", "--out"];

/// The options of `sweep` (each takes a value).
const SWEEP_OPTIONS: [&str; 3] = ["--models", "--timeout", "--out"];

/// The options given, each with its value, in the order given.
type Given<'a> = Vec<(&'a str, &'a str)>;

/// The folders (every argument that is not an option) and the options with their values, in the order given. An
/// option that is not in `options` is refused, as is one given twice or with no value.
fn split_arguments<'a>(
    args: &'a [String],
    options: &[&str],
    command: &str,
) -> Result<(Vec<PathBuf>, Given<'a>), String> {
    let mut folders = Vec::new();
    let mut given: Vec<(&str, &str)> = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if !arg.starts_with("--") {
            folders.push(PathBuf::from(arg));
            continue;
        }
        if !options.contains(&arg.as_str()) {
            return Err(format!("{arg} is not an option of {command}"));
        }
        let Some(value) = rest.next() else {
            return Err(format!("{arg} needs a value"));
        };
        if given.iter().any(|(name, _)| *name == arg.as_str()) {
            return Err(format!("{arg} is given twice"));
        }
        given.push((arg.as_str(), value.as_str()));
    }
    if folders.is_empty() {
        return Err(format!("no World folder given to {command}"));
    }
    Ok((folders, given))
}

fn parse_mode(name: &str) -> Result<Mode, String> {
    match name {
        "search" => Ok(Mode::SearchOnly),
        "facts" => Ok(Mode::FactsSupplied),
        "full" => Ok(Mode::Full),
        "assistant" => Ok(Mode::LoreAssistant),
        other => Err(format!(
            "unknown mode {other}: say search, facts, full or assistant"
        )),
    }
}

fn parse_wording(name: &str) -> Result<Wording, String> {
    Wording::ALL
        .into_iter()
        .find(|wording| wording.name() == name)
        .ok_or_else(|| format!("unknown wording {name}: say current or example"))
}

/// A comma-separated list of numbers.
fn list(option: &str, text: &str) -> Result<Vec<f64>, String> {
    text.split(',')
        .map(|part| {
            part.parse::<f64>()
                .map_err(|_| format!("{option} takes numbers, and {part} is not one"))
        })
        .collect()
}

/// A whole number.
fn whole<T: std::str::FromStr>(option: &str, text: &str) -> Result<T, String> {
    text.parse::<T>()
        .map_err(|_| format!("{option} takes whole numbers, and {text} is not one"))
}
