//! The lore benchmark (ADR 0033): asks the local models questions about invented Worlds and scores the replies
//! by fixed rules. A developer tool; the app does not depend on it. ("Benchmark" alone means the GPU speed
//! benchmark in the inference crate.)
//!
//! `run` is the entry point of a run. It loads each Model Tier of the plan in turn, generates each World file from its
//! folder through the engine, asks every question, and writes one record per reply and a report. Run again over the
//! same output folder, it continues where it stopped. `sweep` is the run that chooses each model's temperature.
//! The building tasks among the questions are asked the same way and judged on their own (`Question::expect`).
//! `check` finds mistakes in a World folder before that, with no
//! AI. Only `real_models` reaches the GPU, and only when opted in.
//!
//! `export` and `score_answers` are for the reference models (hosted ones, asked by hand outside this crate): the
//! prompts go to a file, and a file of answers comes back. This crate has no network code and no API key.
//!
//! `rescore` scores saved replies again with the harness rules, and calls no model.

mod aids;
mod build;
mod check;
mod cli;
mod conversation;
mod harness;
mod lore;
mod models;
mod plan;
mod prompt;
mod records;
mod reference;
mod report;
mod score;
mod search;
mod wording;
mod world;

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use embeddings::{AnswerKind, AskError, Conversation, MIN_SCORE, NOT_IN_WORLD};
use inference::{pinned_rules, AiError, Cancel, GenerateRequest, Reply, Unavailable};
use serde::{Deserialize, Serialize};
use world_engine::{EngineError, PinnedContext};

pub use aids::Aid;
pub use build::{Expect, ExpectedAction};
pub use check::{check, Check, NeededNode, Problem, Review};
pub use cli::{parse_args, Command, USAGE};
pub use conversation::{DmAnswer, MultiStep, Turn};
pub use harness::{rescore, HarnessRow, Scored, HARNESS_FILE};
use models::LoadedModel;
pub use models::{model_tiers, real_models, run_lock_file, Models, Setup, REAL_ENV};
use plan::Pending;
pub use plan::RunPlan;
use prompt::Prompt;
use records::RecordFile;
pub use reference::{export, score_answers, ReferencePrompt, PROMPTS_FILE};
pub use report::{
    report, Asked, Building, Choice, Difference, Item, ModeTotal, Report, Score, TemperatureScore,
    TypeScore, Verdict,
};
pub use wording::Wording;
pub use world::Question;
use world::{NodeIds, WorldFolder};

/// The request kind of a benchmark question: logged, and the fake backend keys canned replies by it.
pub const BENCH_KIND: &str = "world-bench.answer";
/// The request kind of a building task, as BENCH_KIND.
pub const BUILD_KIND: &str = "world-bench.build";
/// Where runs go by default, from the repository root. Inside `target/`, so run output is never tracked.
pub const DEFAULT_OUT: &str = "target/world-bench";
/// The records file in the output folder: one JSON object per line.
pub const RECORDS_FILE: &str = "records.jsonl";
/// The report file in the output folder.
pub const REPORT_FILE: &str = "report.md";
/// The size class of the World the temperature sweep runs on.
const SWEEP_WORLD: u32 = 300;

/// What the model is given with a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// No model reply: what the Lore Assistant's retrieval finds, cut as for Full. A question passes when every
    /// needed Node is found.
    SearchOnly,
    /// The needed Nodes, plus distractors up to `embeddings::CONTEXT_NODES` Nodes in all.
    FactsSupplied,
    /// What the Lore Assistant's retrieval finds, its weak-match refusal included (but a building task is asked without
    /// entries then: a request for something new may well match nothing). At most
    /// `embeddings::CONTEXT_NODES` Nodes on a 300-Node World; on any other, as many as fit the context, best match
    /// first.
    Full,
    /// The app's current Lore Assistant (`embeddings::ask`), unchanged: a side comparison (ADR 0033). It is asked once
    /// per question and model, sets no temperature, and enters neither the verdict nor the choice of a temperature.
    LoreAssistant,
}

impl Mode {
    /// The name the reports write.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Mode::SearchOnly => "Search only",
            Mode::FactsSupplied => "Facts supplied",
            Mode::Full => "Full",
            Mode::LoreAssistant => "Lore Assistant",
        }
    }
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
    /// The World's size class: 300, 700 or 1500. None when its `facts.json` gives none. The temperature is chosen on
    /// the 300-Node World (`Report::choices`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_class: Option<u32>,
    /// `diagnostics::hash_text` of the text of the World's `facts.json`, so that a run is not continued over other
    /// facts.
    #[serde(default)]
    pub facts_hash: String,
    pub question: Question,
    /// The id of the Model Tier that answered. For Search only, the tier whose context the result was cut to. For a
    /// reference model, the name the answers file gives it.
    pub model: String,
    /// The id of that tier's generation model, such as `qwen3.5-4b-q4_k_m`. For a reference model, `model` again.
    pub generation: String,
    /// Whether the reply is a reference model's, from an answers file (`score_answers`). Such a record is always
    /// Facts supplied, and says nothing about time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
    /// The wording of the run that made the record. A record of Search only or the Lore Assistant states it too,
    /// though their prompts do not have it.
    #[serde(default, skip_serializing_if = "Wording::is_current")]
    pub wording: Wording,
    /// The opt-in aids of the run (`Aid`) that a building task was asked with. Empty for a question and for the default.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aids: Vec<Aid>,
    /// For a building task asked with `Aid::Resolve`: the model's reply to the extraction, as it gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction: Option<String>,
    /// For a multi-step building task (`Question::multi_step`): every message of the DM with the reply to it, in order.
    /// Then `context`, `reply` and `extraction` are the last turn's, and `ms` is the time of them all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turns: Vec<Turn>,
    pub mode: Mode,
    /// The sampling temperature. None when it was not set: for Search only, the Lore Assistant and a
    /// reference model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Which of the plan's repeats at that temperature this is, from 1.
    #[serde(default = "first")]
    pub repeat: u32,
    /// What answered: the GPU, the backend and the model files. None when that is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<Setup>,
    /// The keys of the Nodes in the prompt's lore entries, in prompt order. A pinned World Rule is not one. Empty
    /// on a weak match. For Search only, the entries the same question gets in Full. For the Lore Assistant,
    /// `Answer::sources`, which is empty for every refusal: it does not say what the model refused over.
    pub context: Vec<String>,
    /// The reply as the model gave it: for a building task, its JSON. On a weak match in Full, the refusal, which no model wrote. Empty for Search
    /// only. For the Lore Assistant, `Answer::text`: what the DM would see. When it timed out, what had arrived by then.
    pub reply: String,
    /// Why there is no complete reply: `timed out after <seconds> s`, or the AI's own error text. None for a complete
    /// one. A failed reply is not correct and is not scored, so `cited`, `failures`, `invented` and `leaks` are empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The keys of the Nodes the reply cites, in order of first citation. Ids the prompt did not name are left out. For a
    /// building task, the Nodes it says it found (`build::judge`).
    pub cited: Vec<String>,
    /// Why the reply is not correct, one line per reason. Empty when it is correct. For Search only, the needed
    /// Nodes that were not retrieved.
    pub failures: Vec<String>,
    /// What the reply invented, one line per reason (`score::invented`, `build::judge` for a building task). Apart from `failures`: a reply can hold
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
    /// Milliseconds to the complete reply, the search included. 0 for a reference model, whose time is not known.
    pub ms: u64,
}

fn first() -> u32 {
    1
}

impl Record {
    /// A record of `question` in `world` with no model, context, reply or verdict yet, as a Full record at temperature
    /// None, first run. The callers set what differs.
    pub(crate) fn blank(world: &WorldFolder, question: &Question) -> Record {
        Record {
            world: world.name.clone(),
            control: world.facts.control,
            size_class: world.facts.size_class.map(world::SizeClass::nodes),
            facts_hash: world.facts_hash.clone(),
            question: question.clone(),
            model: String::new(),
            generation: String::new(),
            reference: false,
            wording: Wording::Current,
            aids: Vec::new(),
            extraction: None,
            turns: Vec::new(),
            mode: Mode::Full,
            temperature: None,
            repeat: 1,
            setup: None,
            context: Vec::new(),
            reply: String::new(),
            error: None,
            cited: Vec::new(),
            failures: Vec::new(),
            invented: Vec::new(),
            leaks: Vec::new(),
            facts_reached: Vec::new(),
            ms: 0,
        }
    }

    /// Whether the reply is complete and has no `failures`.
    pub fn correct(&self) -> bool {
        self.error.is_none() && self.failures.is_empty()
    }

    /// Everything wrong with the reply, one line per reason: `error` as `no reply: <error>`, then the `failures`, then each of `invented` as
    /// `invented: <reason>`, then each of `leaks` as `leak: <reason>`. Empty for a clean pass.
    pub fn reasons(&self) -> Vec<String> {
        let mut reasons: Vec<String> = self
            .error
            .iter()
            .map(|e| format!("no reply: {e}"))
            .collect();
        reasons.extend(self.failures.iter().cloned());
        reasons.extend(self.invented.iter().map(|r| format!("invented: {r}")));
        reasons.extend(self.leaks.iter().map(|r| format!("leak: {r}")));
        reasons
    }
}

/// What is in the output folder after a run: the records of earlier runs over it too, in file order.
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
    /// The AI failed: a reply, or an embedding while a World was indexed.
    Ai(AiError),
    /// The run plan or the machine's setup is wrong. The text names the value.
    Plan(String),
    /// The answers file of a reference model is wrong. The text names the id or the model name.
    Answers(String),
    /// A real run was asked for without the opt-in.
    NotOptedIn,
    /// Another run holds this lock file.
    Busy(PathBuf),
    /// The Model Tier with this id did not load, or did not come back after a crash.
    NotLoaded {
        model: String,
        reason: Option<Unavailable>,
    },
}

impl std::fmt::Display for BenchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BenchError::Io(path, e) => write!(f, "{}: {e}", path.display()),
            BenchError::Json(path, e) => write!(f, "{}: {e}", path.display()),
            BenchError::World(problem) => write!(f, "{problem}"),
            BenchError::Engine(e) => write!(f, "{e}"),
            BenchError::Ai(e) => write!(f, "{e}"),
            BenchError::Plan(problem) | BenchError::Answers(problem) => write!(f, "{problem}"),
            BenchError::NotOptedIn => {
                write!(f, "A run uses the real GPU. Set {REAL_ENV}=1 to allow it.")
            }
            BenchError::Busy(lock) => {
                write!(f, "Another run is going on ({} is locked).", lock.display())
            }
            BenchError::NotLoaded { model, reason } => {
                write!(f, "The model {model} did not load")?;
                match reason {
                    Some(reason) => write!(f, ": {reason:?}"),
                    None => write!(f, "."),
                }
            }
        }
    }
}

impl std::error::Error for BenchError {}

impl From<EngineError> for BenchError {
    fn from(e: EngineError) -> Self {
        BenchError::Engine(e)
    }
}

/// Runs `plan` over the World `folders`, and continues the run that is in `out`: what has a record there is not asked
/// again. To start over, give another `out`.
///
/// Checks the plan and loads every folder first, so a mistake in any of them stops the run before a model is loaded.
/// Then per model of the plan, unless nothing is left to ask it: loads it, and per World asks what is left
/// (`RunPlan::left`). Writes RECORDS_FILE (a line as each reply arrives) and, at the end, REPORT_FILE to `out`, which it
/// creates. Never writes to `folders`.
///
/// The only World files it opens are those it generates itself during this call: one per World, from the folder,
/// in `out`. A file that is already there is neither opened nor replaced (`free_world_file`).
///
/// A failed or timed-out reply is recorded, and the run goes on. The run stops with BenchError::Busy when another one
/// holds the lock, and with BenchError::NotLoaded when a model does not load or does not come back after a crash.
/// What was recorded stays, and running again continues from it.
pub fn run(
    models: &Models,
    folders: &[PathBuf],
    plan: &RunPlan,
    out: &Path,
) -> Result<RunOutput, BenchError> {
    plan.check(models)?;
    let worlds = world::load_all(folders)?;
    run_plans(models, &worlds, std::slice::from_ref(plan), out)
}

/// Asks what `plans` ask over the loaded `worlds`, as `run` does for one plan. The plans share their models, and each
/// model is loaded once for all of them. The plans are checked by the caller.
fn run_plans(
    models: &Models,
    worlds: &[WorldFolder],
    plans: &[RunPlan],
    out: &Path,
) -> Result<RunOutput, BenchError> {
    let _lock = models.lock()?;

    fs::create_dir_all(out).map_err(io_at(out))?;
    let wording = plans[0].wording;
    let aids = plans[0].aids.clone();
    let mut records = RecordFile::open(&out.join(RECORDS_FILE), worlds, wording, &aids)?;
    let mut generated: Vec<Option<(PathBuf, NodeIds)>> = worlds.iter().map(|_| None).collect();
    for model in &plans[0].models {
        let left: Vec<Pending> = plans
            .iter()
            .flat_map(|plan| plan.left(worlds, model, &records))
            .collect();
        if left.is_empty() {
            continue;
        }
        let mut loaded = models.load(model)?;
        for (at, world) in worlds.iter().enumerate() {
            let asks: Vec<&Pending> = left.iter().filter(|ask| ask.world == at).collect();
            if asks.is_empty() {
                continue;
            }
            if generated[at].is_none() {
                let file = free_world_file(out, &world.name);
                let ids = world::generate(&world.facts, &file)?;
                generated[at] = Some((file, ids));
            }
            let Some((world_file, ids)) = &generated[at] else {
                continue;
            };
            if asks.iter().any(|ask| ask.mode != Mode::FactsSupplied) {
                search::index(&loaded.ai, &loaded.tier.embedding, world_file)?;
            }
            for ask in asks {
                let asking = Asking {
                    loaded: &loaded,
                    world,
                    world_file,
                    ids,
                    ask,
                    question: &world.questions[ask.question],
                    reply_limit: plans[0].reply_limit,
                    wording,
                    aids: &aids,
                };
                let record = asking.record()?;
                let failed = record.error.is_some();
                // Saved first, so that it is not lost when the model does not come back.
                records.push(record)?;
                if failed {
                    loaded.recover()?;
                }
            }
        }
    }

    finish(records, out)
}

/// Writes the report over all `records` to REPORT_FILE in `out`, and gives both.
fn finish(records: RecordFile, out: &Path) -> Result<RunOutput, BenchError> {
    let summary = report(&records.records);
    let report_path = out.join(REPORT_FILE);
    fs::write(&report_path, summary.to_string()).map_err(io_at(&report_path))?;
    Ok(RunOutput {
        records: records.records,
        report: summary,
    })
}

/// Runs the temperature sweep (ADR 0033) of the Model Tiers `tiers` over the 300-Node World in `folder`: what
/// `RunPlan::sweep` lists, that is Facts supplied and Full, for questions and building tasks, once at temperature 0 and three times each at 0.3 and 0.6.
/// The report names the chosen temperature per model, for questions (`Report::choices`) and for building tasks
/// (`Building::choices`).
///
/// It is a `run` in every other way: it writes the same files, refuses the same mistakes, and continues what is in
/// `out`, so records made there by `run` are not asked again. Each model is loaded once, not once per temperature.
///
/// Fails with BenchError::World, before a model is loaded or `out` is created, when the World is not of size class
/// 300 or is the control. The text names the World and says that the sweep needs the 300-Node World.
pub fn sweep(
    models: &Models,
    folder: &Path,
    tiers: &[String],
    reply_limit: Duration,
    out: &Path,
) -> Result<RunOutput, BenchError> {
    let plans = RunPlan::sweep(tiers, reply_limit);
    for plan in &plans {
        plan.check(models)?;
    }
    let worlds = world::load_all(std::slice::from_ref(&folder.to_path_buf()))?;
    for world in &worlds {
        if world.facts.control
            || world.facts.size_class.map(world::SizeClass::nodes) != Some(SWEEP_WORLD)
        {
            return Err(BenchError::World(format!(
                "the sweep needs the {SWEEP_WORLD}-Node World that is not the control, and {} is not one",
                world.name
            )));
        }
    }
    run_plans(models, &worlds, &plans, out)
}

/// Where to generate the World `name`: `<out>/<name>.world`, or the first of `<name>-2.world`, `<name>-3.world` and so
/// on that does not exist. A file that is there may be a user's, or half-made by a run that was interrupted.
fn free_world_file(out: &Path, name: &str) -> PathBuf {
    let first = out.join(format!("{name}.world"));
    if !first.exists() {
        return first;
    }
    let mut number = 2;
    loop {
        let next = out.join(format!("{name}-{number}.world"));
        if !next.exists() {
            return next;
        }
        number += 1;
    }
}

/// One question being asked: the model, the generated World, and what is asked.
struct Asking<'a> {
    loaded: &'a LoadedModel,
    world: &'a WorldFolder,
    world_file: &'a Path,
    ids: &'a NodeIds,
    ask: &'a Pending,
    question: &'a Question,
    reply_limit: Duration,
    wording: Wording,
    aids: &'a [Aid],
}

impl Asking<'_> {
    /// The record of the question, whether or not the model answers: `reply`, and when that fails with BenchError::Ai
    /// a record with that text as its `error` and the time it took. Any other error is the run's.
    fn record(&self) -> Result<Record, BenchError> {
        let started = Instant::now();
        match self.reply() {
            Ok(record) => Ok(record),
            Err(BenchError::Ai(e)) => {
                let mut record = self.blank(started);
                record.error = Some(e.to_string());
                Ok(record)
            }
            Err(e) => Err(e),
        }
    }

    /// Asks the question and scores the reply. Fails with BenchError::Ai when the AI does.
    fn reply(&self) -> Result<Record, BenchError> {
        let (mode, question) = (self.ask.mode, self.question);
        let (ai, tier) = (&self.loaded.ai, &self.loaded.tier);
        let pinned = pinned_rules(ai, self.world_file, question.secrets)?;
        let pinned_keys = self.keys(&pinned.ids());
        if question.multi_step().is_some() {
            return self.conversation(&pinned, &pinned_keys);
        }
        // Search only asks no model, so no wording takes room from its entries.
        let wording = if mode == Mode::SearchOnly {
            Wording::Current
        } else {
            self.wording
        };
        // The opt-in aids reach building tasks only.
        let hints = if question.expect.is_some() && self.aids.contains(&Aid::Names) {
            build::named_hints(&question.text, self.world, self.ids)
        } else {
            String::new()
        };
        let variant = prompt::Variant {
            aids: if question.expect.is_some() {
                self.aids
            } else {
                &[]
            },
            hints: &hints,
        };
        let mut started = Instant::now();
        let context = match mode {
            Mode::FactsSupplied => prompt::facts_supplied(self.world, question, &pinned_keys),
            Mode::SearchOnly | Mode::Full => {
                let found =
                    search::relevant(ai, &tier.embedding, self.world, self.world_file, question)?;
                if found.is_empty() && question.expect.is_none() {
                    return Ok(self.weak_match(started));
                }
                self.fitting(&found, &pinned, &pinned_keys, question, wording, variant)?
            }
            Mode::LoreAssistant => return self.assistant(&pinned),
        };
        let prompt = prompt::build(
            self.world_file,
            self.ids,
            &pinned,
            &context,
            question,
            wording,
            variant,
        )?;
        if mode == Mode::SearchOnly {
            let mut record = self.blank(started);
            record.failures = score::search_failures(question, &pinned_keys, &context);
            record.facts_reached = score::facts_reached(question, &prompt.given);
            record.context = context;
            return Ok(record);
        }
        if mode == Mode::FactsSupplied {
            started = Instant::now();
        }
        let (reply, extraction) = if question.expect.is_some() {
            self.building_reply(&question.text, &question.text, &prompt.request)?
        } else {
            (self.generate(&prompt.request)?, None)
        };
        let mut record = self.blank(started);
        record.extraction = extraction;
        if reply.cancelled {
            record.context = context;
            record.reply = reply.text;
            record.error = Some(format!(
                "timed out after {} s",
                self.reply_limit.as_secs_f64()
            ));
            return Ok(record);
        }
        if question.expect.is_some() {
            build::judge(&mut record, self.world, self.ids, reply.text);
        } else {
            judge(&mut record, self.world, self.ids, &prompt, reply.text);
        }
        record.context = context;
        Ok(record)
    }

    /// The keys of the `found` Nodes that fit the prompt of `question` (`prompt::fitting`).
    fn fitting(
        &self,
        found: &[i64],
        pinned: &PinnedContext,
        pinned_keys: &[String],
        question: &Question,
        wording: Wording,
        variant: prompt::Variant,
    ) -> Result<Vec<String>, BenchError> {
        // As in the Lore Assistant, a rule in the system message is not sent again.
        let mut ranked = self.keys(found);
        ranked.retain(|key| !pinned_keys.contains(key));
        prompt::fitting(
            self.world_file,
            self.ids,
            pinned,
            &ranked,
            question,
            self.loaded.tier.context_length as usize,
            wording,
            variant,
        )
    }

    /// Holds the conversation of a multi-step building task to its end (`conversation::next_message`) and scores the last
    /// reply. A turn that fails or times out ends it: the record then has that `error` and is not scored, as for a
    /// question, but keeps the turns.
    fn conversation(
        &self,
        pinned: &PinnedContext,
        pinned_keys: &[String],
    ) -> Result<Record, BenchError> {
        let began = Instant::now();
        let mut turns = vec![Turn::new(self.question.text.clone())];
        let mut context = Vec::new();
        // The changes held so far under `Aid::RunningList`: the steps of each reply are added to them (`merge`).
        let mut held: Vec<serde_json::Value> = Vec::new();
        let error = loop {
            let started = Instant::now();
            let replied = self.turn(&turns, &held, pinned, pinned_keys);
            let at = turns.len() - 1;
            turns[at].ms = millis(started);
            let (given, reply, extraction) = match replied {
                Ok(replied) => replied,
                Err(BenchError::Ai(e)) => break Some(e.to_string()),
                Err(e) => return Err(e),
            };
            context = given;
            turns[at].reply = reply.text;
            turns[at].extraction = extraction;
            if reply.cancelled {
                break Some(format!(
                    "timed out after {} s",
                    self.reply_limit.as_secs_f64()
                ));
            }
            if self.aids.contains(&Aid::RunningList) {
                turns[at].reply = conversation::merge(&mut held, &turns[at].reply);
            }
            turns[at].question = conversation::question_in(&turns[at].reply);
            match conversation::next_message(self.question, &turns) {
                Some(message) => turns.push(Turn::new(message)),
                None => break None,
            }
        };
        let mut record = self.blank(began);
        let last = &turns[turns.len() - 1];
        let reply = last.reply.clone();
        record.extraction = last.extraction.clone();
        record.context = context;
        record.turns = turns;
        if error.is_some() {
            record.reply = reply;
            record.error = error;
        } else {
            build::judge(&mut record, self.world, self.ids, reply);
        }
        Ok(record)
    }

    /// The reply to the last of `turns`, with the keys of the entries in its prompt and the extraction as in
    /// `building_reply`. The request shows the whole conversation. Full searches for all of the DM's messages together,
    /// and the aids read the request from the same. Under `Aid::RunningList`, from the second message on, the request
    /// shows `held` (`conversation::list_request`).
    fn turn(
        &self,
        turns: &[Turn],
        held: &[serde_json::Value],
        pinned: &PinnedContext,
        pinned_keys: &[String],
    ) -> Result<(Vec<String>, Reply, Option<String>), BenchError> {
        let with_text = |text: String| Question {
            text,
            ..self.question.clone()
        };
        let said = with_text(conversation::said(turns));
        let asked = with_text(conversation::transcript(turns));
        let hints = if self.aids.contains(&Aid::Names) {
            build::named_hints(&said.text, self.world, self.ids)
        } else {
            String::new()
        };
        let variant = prompt::Variant {
            aids: self.aids,
            hints: &hints,
        };
        let context = if self.ask.mode == Mode::FactsSupplied {
            prompt::facts_supplied(self.world, &asked, pinned_keys)
        } else {
            let found = search::relevant(
                &self.loaded.ai,
                &self.loaded.tier.embedding,
                self.world,
                self.world_file,
                &said,
            )?;
            self.fitting(&found, pinned, pinned_keys, &asked, self.wording, variant)?
        };
        let prompt = prompt::build(
            self.world_file,
            self.ids,
            pinned,
            &context,
            &asked,
            self.wording,
            variant,
        )?;
        let mut request = prompt.request;
        if self.aids.contains(&Aid::RunningList) && turns.len() > 1 {
            conversation::list_request(&mut request, held);
        }
        let (reply, extraction) =
            self.building_reply(&said.text, &conversation::outline(turns), &request)?;
        Ok((context, reply, extraction))
    }

    /// Asks the Lore Assistant and scores what it shows. Fails with BenchError::Ai when the AI does.
    ///
    /// `embeddings::ask`, as the app calls it: the tier's embedding model, `embeddings::MIN_SCORE`, and a new
    /// `Conversation` (no turns) with the question's `secrets` as `include_secrets`. Cut off after `reply_limit`
    /// (`Cancel::with_deadline`, as in `generate`). The record is timed around that call alone, so make it with
    /// `blank` before the prompt is rebuilt for scoring.
    ///
    /// By the answer:
    ///
    /// - `cancelled`: `error` is `timed out after <seconds> s`, as in `reply`, with the text so far as `reply` and the
    ///   sources as `context`. Nothing is scored.
    /// - `AnswerKind::Keyword`: the embedding model failed. BenchError::Ai(AiError::Unavailable(None)), as in
    ///   `search::relevant`.
    /// - `AnswerKind::NotInWorld`: the record of `weak_match`, whether or not the model was asked.
    /// - `AnswerKind::Answer`: scored by `judge` against `prompt::assistant` of its sources; `context` is the sources'
    ///   keys, in order.
    ///
    /// `AskError::Engine` becomes BenchError::Engine and `AskError::Ai` BenchError::Ai.
    fn assistant(&self, pinned: &PinnedContext) -> Result<Record, BenchError> {
        let question = self.question;
        let conversation = Conversation {
            include_secrets: question.secrets,
            ..Conversation::default()
        };
        let cancel = Cancel::with_deadline(Instant::now() + self.reply_limit);
        let started = Instant::now();
        let answer = embeddings::ask(
            &self.loaded.ai,
            &self.loaded.tier.embedding,
            self.world_file,
            &conversation,
            &question.text,
            MIN_SCORE,
            &mut |_| {},
            &cancel,
        )
        .map_err(|e| match e {
            AskError::Engine(e) => BenchError::Engine(e),
            AskError::Ai(e) => BenchError::Ai(e),
        })?;
        let mut record = self.blank(started);
        if answer.cancelled {
            record.context = self.keys(&source_ids(&answer.sources));
            record.reply = answer.text;
            record.error = Some(format!(
                "timed out after {} s",
                self.reply_limit.as_secs_f64()
            ));
            return Ok(record);
        }
        match answer.kind {
            AnswerKind::Keyword => Err(BenchError::Ai(AiError::Unavailable(None))),
            AnswerKind::NotInWorld => Ok(self.weak_match(started)),
            AnswerKind::Answer => {
                let ids = source_ids(&answer.sources);
                let prompt = prompt::assistant(self.world_file, pinned, &ids, question)?;
                judge(&mut record, self.world, self.ids, &prompt, answer.text);
                record.context = self.keys(&ids);
                Ok(record)
            }
        }
    }

    /// The reply to a building task whose request is `base`, with the aids of the run that change it. With none, it is
    /// `generate(base)`. `Aid::Steps` asks first for the kinds of change and then fills in only those kinds. `Aid::Retry`
    /// asks once more, with the reason, when `build::retry_reason` finds one in the reply.
    ///
    /// `said` is what the DM said, where names are looked for, and `outline` what the calls that show only the request
    /// give. Both are the request itself for a single-message task (`conversation::said`, `conversation::outline`).
    fn building_reply(
        &self,
        said: &str,
        outline: &str,
        base: &GenerateRequest,
    ) -> Result<(Reply, Option<String>), BenchError> {
        let mut extraction = None;
        let mut reply = if self.aids.contains(&Aid::Resolve) {
            let extract = self.generate(&build::extract_request(
                outline,
                self.question.multi_step().is_some(),
            ))?;
            if extract.cancelled {
                return Ok((extract, None));
            }
            let text = build::resolve_reply(&extract.text, self.world, self.ids);
            extraction = Some(extract.text.clone());
            Reply { text, ..extract }
        } else if self.aids.contains(&Aid::Vote) {
            self.building_vote(base)?
        } else {
            self.building_steps(base)?
        };
        if reply.cancelled {
            return Ok((reply, extraction));
        }
        if self.aids.contains(&Aid::Numeric) {
            if let Some(text) = build::numeric_ids(&reply.text) {
                reply.text = text;
            }
        }
        if self.aids.contains(&Aid::Ground) {
            if let Some(text) = build::ground_reply(&reply.text, said, self.world, self.ids) {
                reply.text = text;
            }
        }
        if self.aids.contains(&Aid::Complete) && !reply.cancelled {
            if let Some((created, candidates)) =
                build::unlinked(&reply.text, said, self.world, self.ids)
            {
                let answer =
                    self.generate(&build::relations_request(outline, &created, &candidates))?;
                if answer.cancelled {
                    return Ok((answer, extraction));
                }
                if let Some(text) = build::apply_relations(&reply.text, &created, &answer.text) {
                    reply.text = text;
                }
            }
        }
        Ok((reply, extraction))
    }

    /// Three replies from `building_steps`, of which only the steps at least two agree on are kept (`Aid::Vote`). When no
    /// step is agreed on, the first reply is kept.
    fn building_vote(&self, base: &GenerateRequest) -> Result<Reply, BenchError> {
        let first = self.building_steps(base)?;
        if first.cancelled {
            return Ok(first);
        }
        let mut texts = vec![first.text.clone()];
        for _ in 1..3 {
            let more = self.building_steps(base)?;
            if more.cancelled {
                return Ok(more);
            }
            texts.push(more.text);
        }
        match build::vote(&texts, self.world, self.ids) {
            Some(text) => Ok(Reply { text, ..first }),
            None => Ok(first),
        }
    }

    /// The steps of a building task as `base`, with the aids Steps and Retry (`building_reply` takes the rest).
    fn building_steps(&self, base: &GenerateRequest) -> Result<Reply, BenchError> {
        let mut request = base.clone();
        if self.aids.contains(&Aid::Steps) {
            let choice = self.generate(&build::choose_request(base))?;
            if choice.cancelled {
                return Ok(choice);
            }
            request = build::fill_request(base, &build::chosen_kinds(&choice.text));
        }
        let reply = self.generate(&request)?;
        if reply.cancelled || !self.aids.contains(&Aid::Retry) {
            return Ok(reply);
        }
        let Some(reason) = build::retry_reason(&reply.text, self.world, self.ids) else {
            return Ok(reply);
        };
        let mut again = request;
        again.messages.push(inference::Message {
            role: "assistant".into(),
            content: reply.text.clone(),
        });
        again.messages.push(inference::Message::user(format!(
            "{reason} Reply again in the same JSON format, keeping what was right and changing only what is needed."
        )));
        self.generate(&again)
    }

    /// The model's reply to `request` at the asked temperature, `cancelled` when it is not complete within
    /// `reply_limit` (`Cancel::with_deadline`).
    fn generate(&self, request: &GenerateRequest) -> Result<Reply, BenchError> {
        let request = GenerateRequest {
            temperature: self.ask.temperature,
            ..request.clone()
        };
        let cancel = Cancel::with_deadline(Instant::now() + self.reply_limit);
        self.loaded
            .ai
            .generate(&request, &mut |_| {}, &cancel)
            .map_err(BenchError::Ai)
    }

    /// The record of a question for which retrieval found nothing relevant, and of any the Lore Assistant refuses.
    /// In Full the model is not asked: it gives the refusal, as the Lore Assistant does, and nothing reached the
    /// context, World Rules included.
    fn weak_match(&self, started: Instant) -> Record {
        let (mode, question) = (self.ask.mode, self.question);
        let mut record = self.blank(started);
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
    fn blank(&self, started: Instant) -> Record {
        let mut record = Record::blank(self.world, self.question);
        record.model = self.loaded.tier.id.clone();
        record.generation = self.loaded.tier.generation.clone();
        record.mode = self.ask.mode;
        record.wording = self.wording;
        if self.question.expect.is_some() {
            record.aids = self.aids.to_vec();
        }
        record.temperature = self.ask.temperature;
        record.repeat = self.ask.repeat;
        record.setup = Some(self.loaded.setup.clone());
        record.ms = millis(started);
        record
    }

    fn keys(&self, ids: &[i64]) -> Vec<String> {
        self.ids.keys(ids)
    }
}

/// The milliseconds since `started`.
fn millis(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// The Node ids of the Lore Assistant's sources, in order.
fn source_ids(sources: &[embeddings::Citation]) -> Vec<i64> {
    sources.iter().map(|c| c.id).collect()
}

/// Scores a complete `reply` to `record.question`, asked with `prompt`, by the fixed rules: sets the record's `reply`,
/// `cited`, `failures`, `invented` and `leaks`. The same for a local and a reference model.
fn judge(record: &mut Record, world: &WorldFolder, ids: &NodeIds, prompt: &Prompt, reply: String) {
    let question = &record.question;
    let cited = ids.keys(&score::cited(&reply, &prompt.citable));
    let failures = score::failures(question, &reply, &cited);
    let invented = score::invented(question, &reply, &prompt.unworded_text());
    let leaks = score::leaks(question, &reply, &world.telltales());
    record.cited = cited;
    record.failures = failures;
    record.invented = invented;
    record.leaks = leaks;
    record.reply = reply;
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
