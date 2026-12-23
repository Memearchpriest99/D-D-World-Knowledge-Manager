//! The lore benchmark (ADR 0033): asks the local models questions about invented Worlds and scores the replies
//! by fixed rules. A developer tool; the app does not depend on it. ("Benchmark" alone means the GPU speed
//! benchmark in the inference crate.)
//!
//! `run` is the one entry point. It generates each World file from its folder through the engine, asks every
//! question, and writes one record per reply and a report.

mod prompt;
mod report;
mod score;
mod world;

use std::path::{Path, PathBuf};

use inference::{Ai, AiError};
use serde::{Deserialize, Serialize};
use world_engine::EngineError;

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
    /// The keys of the Nodes in the prompt's lore entries, in prompt order.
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
    todo!()
}

/// Reads a records file back, in order.
pub fn read_records(path: &Path) -> Result<Vec<Record>, BenchError> {
    todo!()
}
