//! Reference models (ADR 0033): hosted models that answer the Facts supplied prompts outside this crate, by hand or
//! through a Claude Code subagent, to show whether a question is fair and how far the local models are behind.
//!
//! `export` writes the prompts to a file and `score_answers` reads the answers from one. Nothing here reaches a
//! model or the network. The only World files used are those generated from a World folder, so no user's World can
//! end up in a prompt.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use world_engine::pinned_context;

use crate::answering::Answering;
use crate::models::lock_run;
use crate::prompt::{self, Prompt};
use crate::records::RecordFile;
use crate::wording::Wording;
use crate::world::{self, NodeIds, WorldFolder};
use crate::{finish, io_at, judge, model_tiers, BenchError, Mode, Record, RunOutput, RECORDS_FILE};

/// The file `export` writes in the output folder.
pub const PROMPTS_FILE: &str = "reference-prompts.md";

/// One Facts supplied prompt for a reference model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferencePrompt {
    /// `<World folder's name>/<question id>`, such as `tiny/q001`: question ids are unique only within a World.
    pub id: String,
    /// All the words the local model is given (`Prompt::text`): the system message, a blank line, the user message.
    pub text: String,
}

/// Writes the Facts supplied prompt of every question (no building task: `Question::expect`) of the World `folders` to PROMPTS_FILE in `out`, and returns
/// them in the same order: by World, then question, each as given. Creates `out`. A file from an earlier export is
/// replaced. Repeatable: the same folders give the same file.
///
/// Each prompt is, word for word, what `run` sends the model in Facts supplied. How many World Rules are pinned
/// depends on the Model Tier; here it is the largest `pinned_rules_tokens` in `model_tiers`, which is the 4B tier's.
///
/// The file is plain text for a reader that has nothing else: first how to answer, then each prompt under a line with
/// its id, with a blank line between all parts:
///
/// ```text
/// These are <n> separate prompts. Each starts after a line `===== <id> =====`.
/// Answer every prompt on its own, only from its own text: not from another prompt, another file or memory.
/// Write the answers to one JSON file, with each reply as plain text under its prompt's id:
///
/// {"model": "<the name to report you by>", "answers": {"<id>": "<reply>"}}
///
/// ===== tiny/q001 =====
///
/// <text>
///
/// ===== tiny/q002 =====
///
/// <text>
/// ```
///
/// It takes World folders only and fails as `run` does on a mistake in one (`world::load_all`). A path to a World file,
/// or a folder without `facts.json`, is BenchError::Io. The World files are generated in a temporary folder that is
/// gone afterwards, never in `out` or `folders`, and no other World file is opened. On any failure nothing is written,
/// and `out` is not created.
pub fn export(folders: &[PathBuf], out: &Path) -> Result<Vec<ReferencePrompt>, BenchError> {
    let generated = generate_prompts(folders)?;
    let text = prompts_file_text(&generated.asked);
    let path = out.join(PROMPTS_FILE);
    fs::create_dir_all(out).map_err(io_at(out))?;
    fs::write(&path, &text).map_err(io_at(&path))?;
    Ok(generated
        .asked
        .iter()
        .map(|asked| ReferencePrompt {
            id: asked.id.clone(),
            text: asked.prompt.text(),
        })
        .collect())
}

/// The most pinned World Rules tokens of any Model Tier (the 4B tier's): the budget the prompts of the reference
/// models, `export` and `requests` use, since no tier is chosen for them.
pub(crate) fn largest_pinned_budget() -> Result<usize, BenchError> {
    Ok(model_tiers()?
        .backends
        .iter()
        .flat_map(|backend| &backend.tiers)
        .map(|tier| tier.pinned_rules_tokens as usize)
        .max()
        .unwrap_or(0))
}

/// The prompts of the World `folders` and the Worlds they are of, made as `run` makes them in Facts supplied, with
/// the largest pinned budget of `model_tiers`. Questions only: a building task has no prompt here. Each World file is generated in a temporary folder that is gone when
/// this returns. Fails as `world::load_all` does, before anything is generated.
struct Generated {
    worlds: Vec<WorldFolder>,
    /// Per World, the ids of its Nodes in its generated file.
    ids: Vec<NodeIds>,
    asked: Vec<Asked>,
}

/// One question's prompt, with the World and question it is of (indexes into `Generated::worlds`).
struct Asked {
    id: String,
    world: usize,
    question: usize,
    context: Vec<String>,
    prompt: Prompt,
}

fn generate_prompts(folders: &[PathBuf]) -> Result<Generated, BenchError> {
    let worlds = world::load_all(folders)?;
    let budget = largest_pinned_budget()?;
    let dir = tempfile::tempdir().map_err(|e| BenchError::Io(std::env::temp_dir(), e))?;
    let mut ids_of = Vec::new();
    let mut asked = Vec::new();
    for (at, world) in worlds.iter().enumerate() {
        let file = dir.path().join(format!("{at}.world"));
        let ids = world::generate(world, &file)?;
        for (place, question) in world.questions.iter().enumerate() {
            // No building task: it has no reference prompt. `place` still counts every question.
            if question.expect.is_some() {
                continue;
            }
            let pinned = pinned_context(&file, question.secrets, budget)?;
            let pinned_keys = ids.keys(&pinned.ids());
            let context = prompt::facts_supplied(world, question, &pinned_keys);
            let prompt = prompt::build(
                &file,
                &ids,
                &pinned,
                &context,
                question,
                Wording::Current,
                prompt::Variant::NONE,
                Answering::default(),
                &[],
            )?;
            asked.push(Asked {
                id: format!("{}/{}", world.name, question.id),
                world: at,
                question: place,
                context,
                prompt,
            });
        }
        ids_of.push(ids);
    }
    Ok(Generated {
        worlds,
        ids: ids_of,
        asked,
    })
}

/// The text of PROMPTS_FILE for these prompts, as `export` writes it.
fn prompts_file_text(asked: &[Asked]) -> String {
    let how = format!(
        "These are {} separate prompts. Each starts after a line `===== <id> =====`.\n\
Answer every prompt on its own, only from its own text: not from another prompt, another file or memory.\n\
Write the answers to one JSON file, with each reply as plain text under its prompt's id:\n\n\
{{\"model\": \"<the name to report you by>\", \"answers\": {{\"<id>\": \"<reply>\"}}}}\n\n",
        asked.len()
    );
    let parts: Vec<String> = asked
        .iter()
        .map(|a| format!("===== {} =====\n\n{}", a.id, a.prompt.text()))
        .collect();
    format!("{how}{}\n", parts.join("\n\n"))
}

/// The answers file as `score_answers` reads it: no other field is allowed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswersFile {
    model: String,
    answers: BTreeMap<String, String>,
}

/// Scores the replies in the `answers` file by the rules every reply is scored by (`crate::judge`), adds a record per
/// reply to RECORDS_FILE in `out`, and writes REPORT_FILE over all records there, the local models' included.
///
/// The file is JSON: `{"model": "claude-sonnet", "answers": {"tiny/q001": "Queen Ilse [3].", ...}}`, with no other
/// field. The ids are those of `export`. One file per model.
///
/// `folders` are the folders that were exported to `out`, in the same order. The prompts are made again from them, and
/// must be those in PROMPTS_FILE, so that no reply is scored against a prompt the model did not see.
///
/// A record has `reference` true, the file's `model` as both `model` and `generation`, Facts supplied, no
/// temperature, repeat 1, no setup, the prompt's context Nodes, and `ms` 0. The other fields are as in a `run`.
/// Records are added in the order of the prompts, whatever the order in the file. A reply this model already has a
/// record of is not added again.
///
/// Fails, in this order and before anything in `out` changes:
///
/// - as `export` does, on a mistake in a World folder;
/// - BenchError::Io or BenchError::Json, naming the file, when `answers` cannot be read or has another shape;
/// - BenchError::Answers when `model` is blank, or is the id of a Model Tier or of a generation model of one
///   (`model_tiers`): its scores would be taken for a local model's. The text names it;
/// - BenchError::Io when `out` has no PROMPTS_FILE, and BenchError::World when that is not what the folders give now.
///   The text says to export again;
/// - BenchError::Answers when an answer's id is no prompt's, or a prompt has no answer. The text names every such id;
/// - BenchError::Busy when a run holds `lock_file` (`models::lock_run`), as both write the records file;
/// - as `RecordFile::open` does, on records of other content or of another wording than `current`;
/// - BenchError::Answers when this model has a record of the same question with another reply. The text names the id
///   and says to use another model name or output folder.
pub fn score_answers(
    folders: &[PathBuf],
    answers: &Path,
    out: &Path,
    lock_file: &Path,
) -> Result<RunOutput, BenchError> {
    let generated = generate_prompts(folders)?;
    let text = fs::read_to_string(answers).map_err(|e| BenchError::Io(answers.to_path_buf(), e))?;
    let file: AnswersFile =
        serde_json::from_str(&text).map_err(|e| BenchError::Json(answers.to_path_buf(), e))?;
    let model = file.model.as_str();

    if model.trim().is_empty() {
        return Err(BenchError::Answers(
            "the answers file names no model: give the name to report the reference model by"
                .to_string(),
        ));
    }
    let tiers = model_tiers()?;
    let local = tiers
        .backends
        .iter()
        .flat_map(|backend| &backend.tiers)
        .any(|tier| tier.id == model || tier.generation == model);
    if local {
        return Err(BenchError::Answers(format!(
            "{model} is the name of a local model (a Model Tier or its generation model): name the reference model another way"
        )));
    }

    let prompts_path = out.join(PROMPTS_FILE);
    let exported =
        fs::read_to_string(&prompts_path).map_err(|e| BenchError::Io(prompts_path.clone(), e))?;
    if exported != prompts_file_text(&generated.asked) {
        return Err(BenchError::World(format!(
            "the World folders give other prompts than {}: export them again to {}",
            prompts_path.display(),
            out.display()
        )));
    }

    let known: Vec<&str> = generated.asked.iter().map(|a| a.id.as_str()).collect();
    let unknown: Vec<&str> = file
        .answers
        .keys()
        .map(String::as_str)
        .filter(|id| !known.contains(id))
        .collect();
    let missing: Vec<&str> = known
        .iter()
        .copied()
        .filter(|id| !file.answers.contains_key(*id))
        .collect();
    if !unknown.is_empty() || !missing.is_empty() {
        let mut problems = Vec::new();
        if !unknown.is_empty() {
            problems.push(format!("no prompt has the id {}", unknown.join(", ")));
        }
        if !missing.is_empty() {
            problems.push(format!("no answer for {}", missing.join(", ")));
        }
        return Err(BenchError::Answers(format!(
            "{}: answer every prompt, under its id",
            problems.join("; ")
        )));
    }

    let _lock = lock_run(lock_file)?;
    // The exported prompts have the current wording.
    let mut records = RecordFile::open(
        &out.join(RECORDS_FILE),
        &generated.worlds,
        Wording::Current,
        &[],
        Answering::default(),
    )?;
    let mut to_add = Vec::new();
    for asked in &generated.asked {
        let world = &generated.worlds[asked.world];
        let question = &world.questions[asked.question];
        let reply = &file.answers[&asked.id];
        let earlier: Vec<&Record> = records
            .records
            .iter()
            .filter(|r| r.world == world.name && r.question.id == question.id && r.model == model)
            .collect();
        if earlier.iter().any(|r| r.reply != *reply) {
            return Err(BenchError::Answers(format!(
                "{model} already has another reply to {}: use another model name or output folder",
                asked.id
            )));
        }
        if earlier.is_empty() {
            to_add.push(asked);
        }
    }
    for asked in to_add {
        let world = &generated.worlds[asked.world];
        let question = &world.questions[asked.question];
        let mut record = Record::blank(world, question);
        record.model = model.to_string();
        record.generation = model.to_string();
        record.reference = true;
        record.mode = Mode::FactsSupplied;
        record.context = asked.context.clone();
        let reply = file.answers[&asked.id].clone();
        judge(
            &mut record,
            world,
            &generated.ids[asked.world],
            &asked.prompt,
            reply,
        );
        records.push(record)?;
    }
    finish(records, out)
}
