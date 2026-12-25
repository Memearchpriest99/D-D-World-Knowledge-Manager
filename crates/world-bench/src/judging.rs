//! `world-bench judge` (ADR 0033): judges replies one JSON line each, with the rules of a run and no model. It is the
//! reward of a reinforcement-learning loop, so a building task is judged in memory, with no SQLite opened per line:
//! the World files are generated once, and a question's prompt is built once per (World, question, context).

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{json, Value};
use world_engine::pinned_context;

use crate::answering::Answering;
use crate::build::{self, Expect};
use crate::harness;
use crate::prompt::{self, Prompt, Variant};
use crate::reference::largest_pinned_budget;
use crate::requests::generate_all;
use crate::score;
use crate::wording::Wording;
use crate::world::{self, NodeIds, WorldFolder};
use crate::{judge, BenchError, Record};

/// What a question's judgement needs that depends only on its World, id and context.
struct Built {
    prompt: Prompt,
    /// The keys of the pinned World Rules, which the harness's citation rule also reads.
    pinned_keys: Vec<String>,
}

/// Reads one reply per line of `input`, judges it and writes one line per reply to `output`, flushed as it is written:
/// first `{"ready": <number of Worlds>}`, once the Worlds are loaded, then per line
/// `{"id", "correct", "failures", "invented", "leaks", "expected", "matched"}`. A line that cannot be judged gives
/// `{"error": "..."}` and the next line is read. Returns how many lines were judged or refused.
///
/// A line is `{"world", "id", "reply", "context"}`: `world` is a folder of `folders` as given, `context` the keys of the
/// prompt's Nodes in order (questions only). A question is judged as a run judges it, with its prompt rebuilt from
/// `context` at the largest pinned budget (`requests`). A building task is judged by `build::judge`; `expected` is its
/// number of actions (0 for an Ask or a question) and `matched` how many of them the reply holds.
///
/// With `harness`, the repairs of the harness come first: for a building task no duplicate createNode, titles to
/// numbers and numeric ids; for a question the citations by name (`harness::named_keys`).
///
/// Fails before any line is read when a folder is a mistake (`world::load_all`) or cannot be generated. A multi-step
/// task is an error line: it needs its conversation.
pub fn judge_lines(
    folders: &[PathBuf],
    harness: bool,
    input: impl BufRead,
    mut output: impl Write,
) -> Result<usize, BenchError> {
    let worlds = world::load_all(folders)?;
    let budget = largest_pinned_budget()?;
    let dir = tempfile::tempdir().map_err(|e| BenchError::Io(std::env::temp_dir(), e))?;
    let generated = generate_all(&worlds, dir.path())?;
    let ready = json!({ "ready": worlds.len() });
    writeln!(output, "{ready}").map_err(|e| BenchError::Io(PathBuf::from("stdout"), e))?;
    output
        .flush()
        .map_err(|e| BenchError::Io(PathBuf::from("stdout"), e))?;

    let mut built: HashMap<(usize, String, Vec<String>), Built> = HashMap::new();
    let mut judged = 0;
    for line in input.lines() {
        let line = line.map_err(|e| BenchError::Io(PathBuf::from("stdin"), e))?;
        if line.trim().is_empty() {
            continue;
        }
        let verdict = match judge_one(
            &line, folders, &worlds, &generated, budget, harness, &mut built,
        ) {
            Ok(verdict) => verdict,
            Err(problem) => json!({ "error": problem }),
        };
        writeln!(output, "{verdict}").map_err(|e| BenchError::Io(PathBuf::from("stdout"), e))?;
        output
            .flush()
            .map_err(|e| BenchError::Io(PathBuf::from("stdout"), e))?;
        judged += 1;
    }
    Ok(judged)
}

/// The verdict line of one input line, or the reason it cannot be judged.
#[allow(clippy::too_many_arguments)]
fn judge_one(
    line: &str,
    folders: &[PathBuf],
    worlds: &[WorldFolder],
    generated: &[(PathBuf, NodeIds)],
    budget: usize,
    harness: bool,
    built: &mut HashMap<(usize, String, Vec<String>), Built>,
) -> Result<Value, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| format!("not a JSON line: {e}"))?;
    let text = |field: &str| -> Result<String, String> {
        value[field]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("the line has no {field} text"))
    };
    let world_text = text("world")?;
    let id = text("id")?;
    let reply = text("reply")?;
    let context: Vec<String> = match &value["context"] {
        Value::Null => Vec::new(),
        Value::Array(keys) => keys
            .iter()
            .map(|k| {
                k.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| "context holds a value that is not a key".to_string())
            })
            .collect::<Result<_, _>>()?,
        _ => return Err("context is not a list of keys".to_string()),
    };

    let at = folders
        .iter()
        .position(|f| f.to_string_lossy() == world_text)
        .or_else(|| worlds.iter().position(|w| w.name == world_text))
        .ok_or_else(|| format!("no World folder {world_text} was given"))?;
    let world = &worlds[at];
    let question = world
        .questions
        .iter()
        .find(|q| q.id == id)
        .ok_or_else(|| format!("{world_text} has no question {id}"))?;
    if question.multi_step().is_some() {
        return Err(format!(
            "{id} is a multi-step task, which needs its conversation: it is not judged from one reply"
        ));
    }
    let (file, ids) = &generated[at];
    let mut record = Record::blank(world, question);
    let mut expected = 0;
    let mut matched = 0;

    if let Some(expect) = &question.expect {
        let text = if harness {
            harness::repaired_building_reply(&reply, world, ids)
        } else {
            reply.clone()
        };
        build::judge(&mut record, world, ids, text);
        let Expect::Actions(actions) = expect else {
            return Ok(verdict(&id, &record, 0, 0));
        };
        expected = actions.len();
        let unreadable = record
            .failures
            .iter()
            .any(|f| f.starts_with("unreadable reply"));
        let missing = record
            .failures
            .iter()
            .filter(|f| f.starts_with("missing: "))
            .count();
        matched = if unreadable {
            0
        } else {
            expected.saturating_sub(missing)
        };
    } else {
        let key = (at, id.clone(), context.clone());
        if !built.contains_key(&key) {
            let pinned =
                pinned_context(file, question.secrets, budget).map_err(|e| e.to_string())?;
            let pinned_keys = ids.keys(&pinned.ids());
            let prompt = prompt::build(
                file,
                ids,
                &pinned,
                &context,
                question,
                Wording::Current,
                Variant::NONE,
                Answering::default(),
                &[],
            )
            .map_err(|e| e.to_string())?;
            built.insert(
                key.clone(),
                Built {
                    prompt,
                    pinned_keys,
                },
            );
        }
        let entry = &built[&key];
        judge(&mut record, world, ids, &entry.prompt, reply.clone());
        if harness {
            let mut entries = context.clone();
            entries.extend(entry.pinned_keys.iter().cloned());
            let named = harness::named_keys(&reply, &entries, world);
            let before = record.cited.len();
            for key in named {
                if !record.cited.contains(&key) {
                    record.cited.push(key);
                }
            }
            if record.cited.len() != before {
                record.failures = score::failures(question, &reply, &record.cited);
            }
        }
    }

    Ok(verdict(&id, &record, expected, matched))
}

/// The verdict line of a judged reply.
fn verdict(id: &str, record: &Record, expected: usize, matched: usize) -> Value {
    json!({
        "id": id,
        "correct": record.correct(),
        "failures": record.failures,
        "invented": record.invented,
        "leaks": record.leaks,
        "expected": expected,
        "matched": matched,
    })
}
