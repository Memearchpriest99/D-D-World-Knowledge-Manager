//! The lore benchmark (ADR 0033): asks the local models questions about invented Worlds and scores the replies
//! by fixed rules. A developer tool; the app does not depend on it. ("Benchmark" alone means the GPU speed
//! benchmark in the inference crate.)
//!
//! `run` is the entry point of a run. It generates each World file from its folder through the engine, asks every
//! question, and writes one record per reply and a report. `check` finds mistakes in a World folder before that, with
//! no AI.

mod check;
mod lore;
mod prompt;
mod report;
mod score;
mod world;

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use inference::{pinned_rules, Ai, AiError, Cancel};
use serde::{Deserialize, Serialize};
use world_engine::EngineError;

pub use check::{check, Check, NeededNode, Problem, Review};
pub use report::{report, Report, Score};
pub use world::Question;

/// The request kind of a benchmark question: logged, and the fake backend keys canned replies by it.
pub const BENCH_KIND: &str = "world-bench.answer";
/// Where runs go by default, from the repository root. Inside `target/`, so run output is never tracked.
pub const DEFAULT_OUT: &str = "target/world-bench";
/// The records file in the output folder: one JSON object per line.
pub const RECORDS_FILE: &str = "records.jsonl";
/// The report file in the output folder.
pub const REPORT_FILE: &str = "report.md";

/// What the model is given with a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// The needed Nodes, plus distractors up to `embeddings::CONTEXT_NODES` Nodes in all.
    FactsSupplied,
}

/// What a run asks.
#[derive(Clone, Debug, PartialEq)]
pub struct RunPlan {
    pub modes: Vec<Mode>,
}

/// One reply and its verdict. Holds everything the report needs, and names Nodes by key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// The World folder's name.
    pub world: String,
    pub question: Question,
    /// The id of the Model Tier that answered.
    pub model: String,
    pub mode: Mode,
    /// The keys of the Nodes in the prompt's lore entries, in prompt order. A pinned World Rule is not one.
    pub context: Vec<String>,
    /// The reply as the model gave it.
    pub reply: String,
    /// The keys of the Nodes the reply cites, in order of first citation. Ids the prompt did not name are left out.
    pub cited: Vec<String>,
    /// Why the reply is not correct, one line per reason. Empty when it is correct.
    pub failures: Vec<String>,
    /// Milliseconds to the complete reply.
    pub ms: u64,
}

impl Record {
    pub fn correct(&self) -> bool {
        self.failures.is_empty()
    }
}

/// What a run produced.
#[derive(Clone, Debug, PartialEq)]
pub struct RunOutput {
    pub records: Vec<Record>,
    pub report: Report,
}

/// Why a run stopped.
#[derive(Debug)]
pub enum BenchError {
    /// A file could not be read or written.
    Io(PathBuf, std::io::Error),
    /// A file is not the JSON it should be.
    Json(PathBuf, serde_json::Error),
    /// A World folder's content is wrong. The text names the question or Edge, and the key.
    World(String),
    Engine(EngineError),
    /// The AI is not ready, or a generation failed.
    Ai(AiError),
}

impl std::fmt::Display for BenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BenchError::Io(path, e) => write!(f, "{}: {e}", path.display()),
            BenchError::Json(path, e) => write!(f, "{}: {e}", path.display()),
            BenchError::World(problem) => write!(f, "{problem}"),
            BenchError::Engine(e) => write!(f, "{e}"),
            BenchError::Ai(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for BenchError {}

impl From<EngineError> for BenchError {
    fn from(e: EngineError) -> Self {
        BenchError::Engine(e)
    }
}

/// Runs `plan` over the World `folders` with the AI, which must be ready.
///
/// Loads every folder first, so a mistake in any of them stops the run before the model is asked. Then per
/// World: generates `<out>/<folder name>.world`, and per mode asks every question in file order. Writes
/// RECORDS_FILE (a line as each reply arrives) and REPORT_FILE to `out`, which it creates. Never writes to
/// `folders`, and never replaces a World file that is already in `out` (the engine refuses).
pub fn run(
    ai: &Ai,
    folders: &[PathBuf],
    plan: &RunPlan,
    out: &Path,
) -> Result<RunOutput, BenchError> {
    let worlds = folders
        .iter()
        .map(|folder| world::load(folder))
        .collect::<Result<Vec<_>, _>>()?;
    let status = ai.status();
    let tier = status
        .tier
        .ok_or(BenchError::Ai(AiError::Unavailable(None)))?;

    fs::create_dir_all(out).map_err(io_at(out))?;
    let records_path = out.join(RECORDS_FILE);
    let mut file = File::create(&records_path).map_err(io_at(&records_path))?;

    let mut records = Vec::new();
    for world in &worlds {
        let world_file = out.join(format!("{}.world", world.name));
        let ids = world::generate(&world.facts, &world_file)?;
        for &mode in &plan.modes {
            for question in &world.questions {
                let pinned = pinned_rules(ai, &world_file, question.secrets)?;
                let pinned_keys: Vec<String> = pinned
                    .ids()
                    .into_iter()
                    .filter_map(|id| ids.key(id))
                    .map(str::to_string)
                    .collect();
                let context = match mode {
                    Mode::FactsSupplied => prompt::facts_supplied(world, question, &pinned_keys),
                };
                let prompt = prompt::build(&world_file, &ids, &pinned, &context, question)?;
                let started = Instant::now();
                let reply = ai
                    .generate(&prompt.request, &mut |_| {}, &Cancel::new())
                    .map_err(BenchError::Ai)?;
                let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                let cited: Vec<String> = score::cited(&reply.text, &prompt.citable)
                    .into_iter()
                    .filter_map(|id| ids.key(id))
                    .map(str::to_string)
                    .collect();
                let failures = score::failures(question, &reply.text, &cited);
                let record = Record {
                    world: world.name.clone(),
                    question: question.clone(),
                    model: tier.id.clone(),
                    mode,
                    context,
                    reply: reply.text,
                    cited,
                    failures,
                    ms,
                };
                let line = serde_json::to_string(&record)
                    .map_err(|e| BenchError::Json(records_path.clone(), e))?;
                writeln!(file, "{line}").map_err(io_at(&records_path))?;
                file.flush().map_err(io_at(&records_path))?;
                records.push(record);
            }
        }
    }

    let summary = report(&records);
    let report_path = out.join(REPORT_FILE);
    fs::write(&report_path, summary.to_string()).map_err(io_at(&report_path))?;
    Ok(RunOutput {
        records,
        report: summary,
    })
}

/// Turns an I/O error on `path` into a BenchError::Io naming it.
fn io_at(path: &Path) -> impl Fn(std::io::Error) -> BenchError + '_ {
    move |e| BenchError::Io(path.to_path_buf(), e)
}

/// Reads a records file back, in order.
pub fn read_records(path: &Path) -> Result<Vec<Record>, BenchError> {
    let file = File::open(path).map_err(|e| BenchError::Io(path.to_path_buf(), e))?;
    let mut records = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| BenchError::Io(path.to_path_buf(), e))?;
        if line.trim().is_empty() {
            continue;
        }
        let record =
            serde_json::from_str(&line).map_err(|e| BenchError::Json(path.to_path_buf(), e))?;
        records.push(record);
    }
    Ok(records)
}
