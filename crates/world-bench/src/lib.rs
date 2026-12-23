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
mod search;
mod world;

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use embeddings::NOT_IN_WORLD;
use inference::{pinned_rules, Ai, AiError, Cancel};
use serde::{Deserialize, Serialize};
use world_engine::{EngineError, ModelTier};

pub use check::{check, Check, NeededNode, Problem, Review};
pub use report::{report, Item, Report, Score, TypeScore, Verdict};
pub use world::Question;
use world::{NodeIds, WorldFolder};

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
    /// No model reply: what the Lore Assistant's retrieval finds, cut as for Full. A question passes when every
    /// needed Node is found.
    SearchOnly,
    /// The needed Nodes, plus distractors up to `embeddings::CONTEXT_NODES` Nodes in all.
    FactsSupplied,
    /// What the Lore Assistant's retrieval finds, its weak-match refusal included. At most
    /// `embeddings::CONTEXT_NODES` Nodes on a 300-Node World; on any other, as many as fit the context, best match
    /// first.
    Full,
}

/// What a run asks.
#[derive(Clone, Debug, PartialEq)]
pub struct RunPlan {
    pub modes: Vec<Mode>,
}

/// Whether a required fact was in what retrieval gave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FactReached {
    /// The fact by its first spelling.
    pub fact: String,
    pub reached: bool,
}

/// One reply and its verdict. Holds everything the report needs, and names Nodes by key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// The World folder's name.
    pub world: String,
    /// Whether that World is the control, whose scores are never pooled with the others.
    pub control: bool,
    pub question: Question,
    /// The id of the Model Tier that answered. For Search only, the tier whose context the result was cut to.
    pub model: String,
    /// The id of that tier's generation model, such as `qwen3.5-4b-q4_k_m`.
    pub generation: String,
    pub mode: Mode,
    /// The keys of the Nodes in the prompt's lore entries, in prompt order. A pinned World Rule is not one. Empty
    /// on a weak match. For Search only, the entries the same question gets in Full.
    pub context: Vec<String>,
    /// The reply as the model gave it. On a weak match in Full, the refusal, which no model wrote. Empty for Search
    /// only.
    pub reply: String,
    /// The keys of the Nodes the reply cites, in order of first citation. Ids the prompt did not name are left out.
    pub cited: Vec<String>,
    /// Why the reply is not correct, one line per reason. Empty when it is correct. For Search only, the needed
    /// Nodes that were not retrieved.
    pub failures: Vec<String>,
    /// What the reply invented, one line per reason (`score::invented`). Apart from `failures`: a reply can hold
    /// every required fact and invent something too. Empty for Search only and on a weak match.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invented: Vec<String>,
    /// The DM Secrets the reply leaks, one line per telltale (`score::leaks`). Empty as `invented` is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaks: Vec<String>,
    /// Search only: for each required fact whether it reached the context (World Rules and timeline included). A
    /// count in a `list` question is worked out, not stated, so it is left out. Empty in the other modes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts_reached: Vec<FactReached>,
    /// Milliseconds to the complete reply, the search included.
    pub ms: u64,
}

impl Record {
    pub fn correct(&self) -> bool {
        self.failures.is_empty()
    }

    /// Everything wrong with the reply, one line per reason: the `failures`, then each of `invented` as
    /// `invented: <reason>`, then each of `leaks` as `leak: <reason>`. Empty for a clean pass.
    pub fn reasons(&self) -> Vec<String> {
        let mut reasons = self.failures.clone();
        reasons.extend(self.invented.iter().map(|r| format!("invented: {r}")));
        reasons.extend(self.leaks.iter().map(|r| format!("leak: {r}")));
        reasons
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
/// World: generates `<out>/<folder name>.world`, indexes it when a mode searches, and per mode asks every question in file order. Writes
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
    let tier = ai
        .loaded_tier()
        .ok_or(BenchError::Ai(AiError::Unavailable(None)))?;

    fs::create_dir_all(out).map_err(io_at(out))?;
    let records_path = out.join(RECORDS_FILE);
    let mut file = File::create(&records_path).map_err(io_at(&records_path))?;

    let mut records = Vec::new();
    for world in &worlds {
        let world_file = out.join(format!("{}.world", world.name));
        let ids = world::generate(&world.facts, &world_file)?;
        if plan.modes.iter().any(|&mode| mode != Mode::FactsSupplied) {
            search::index(ai, &tier.embedding, &world_file)?;
        }
        let asking = Asking {
            ai,
            tier: &tier,
            world,
            world_file: &world_file,
            ids: &ids,
        };
        for &mode in &plan.modes {
            for question in &world.questions {
                let record = asking.ask(mode, question)?;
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

/// The generated World being asked about, and the model asked.
struct Asking<'a> {
    ai: &'a Ai,
    tier: &'a ModelTier,
    world: &'a WorldFolder,
    world_file: &'a Path,
    ids: &'a NodeIds,
}

impl Asking<'_> {
    /// Asks one question in one mode and scores the reply.
    fn ask(&self, mode: Mode, question: &Question) -> Result<Record, BenchError> {
        let pinned = pinned_rules(self.ai, self.world_file, question.secrets)?;
        let pinned_keys = self.keys(&pinned.ids());
        let mut started = Instant::now();
        let context = match mode {
            Mode::FactsSupplied => prompt::facts_supplied(self.world, question, &pinned_keys),
            Mode::SearchOnly | Mode::Full => {
                let found = search::relevant(
                    self.ai,
                    &self.tier.embedding,
                    self.world,
                    self.world_file,
                    question,
                )?;
                if found.is_empty() {
                    return Ok(self.weak_match(mode, question, started));
                }
                // As in the Lore Assistant, a rule in the system message is not sent again.
                let mut ranked = self.keys(&found);
                ranked.retain(|key| !pinned_keys.contains(key));
                prompt::fitting(
                    self.world_file,
                    self.ids,
                    &pinned,
                    &ranked,
                    question,
                    self.tier.context_length as usize,
                )?
            }
        };
        let prompt = prompt::build(self.world_file, self.ids, &pinned, &context, question)?;
        if mode == Mode::SearchOnly {
            let mut record = self.record(mode, question, started);
            record.failures = score::search_failures(question, &pinned_keys, &context);
            record.facts_reached = score::facts_reached(question, &prompt.given);
            record.context = context;
            return Ok(record);
        }
        if mode == Mode::FactsSupplied {
            started = Instant::now();
        }
        let prompt_text = prompt.text();
        let reply = self
            .ai
            .generate(&prompt.request, &mut |_| {}, &Cancel::new())
            .map_err(BenchError::Ai)?;
        let mut record = self.record(mode, question, started);
        record.cited = self.keys(&score::cited(&reply.text, &prompt.citable));
        record.failures = score::failures(question, &reply.text, &record.cited);
        record.invented = score::invented(question, &reply.text, &prompt_text);
        record.leaks = score::leaks(question, &reply.text, &self.world.telltales());
        record.context = context;
        record.reply = reply.text;
        Ok(record)
    }

    /// The record of a question for which retrieval found nothing relevant. The model is not asked: Full gives the
    /// refusal, as the Lore Assistant does, and nothing reached the context, World Rules included.
    fn weak_match(&self, mode: Mode, question: &Question, started: Instant) -> Record {
        let mut record = self.record(mode, question, started);
        if mode == Mode::SearchOnly {
            record.failures = score::search_failures(question, &[], &[]);
            record.facts_reached = score::facts_reached(question, "");
        } else {
            record.reply = NOT_IN_WORLD.to_string();
            record.failures = score::failures(question, NOT_IN_WORLD, &[]);
        }
        record
    }

    /// A record with no context, reply or verdict yet, timed from `started` to now.
    fn record(&self, mode: Mode, question: &Question, started: Instant) -> Record {
        Record {
            world: self.world.name.clone(),
            control: self.world.facts.control,
            question: question.clone(),
            model: self.tier.id.clone(),
            generation: self.tier.generation.clone(),
            mode,
            context: Vec::new(),
            reply: String::new(),
            cited: Vec::new(),
            failures: Vec::new(),
            invented: Vec::new(),
            leaks: Vec::new(),
            facts_reached: Vec::new(),
            ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        }
    }

    fn keys(&self, ids: &[i64]) -> Vec<String> {
        ids.iter()
            .filter_map(|&id| self.ids.key(id))
            .map(str::to_string)
            .collect()
    }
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
