//! `world-bench requests` (ADR 0033): the request each question of some World folders sends a model, one JSON line
//! each, with no model and no GPU. A line holds exactly what a run sends in Facts supplied (`prompt::build`), so an
//! outside model can be asked the same and its reply judged by `judge_lines`.
//!
//! The World files are generated once each, in a temporary folder that is gone afterwards. A building task's line is
//! its main request only: the aids that ask more (`Aid::Steps`, `Aid::Resolve`, `Aid::Vote`, `Aid::Complete`,
//! `Aid::Retry`) send further requests that are not written here.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use world_engine::pinned_context;

use crate::aids::Aid;
use crate::answering::Answering;
use crate::build;
use crate::prompt::{self, Variant};
use crate::reference::largest_pinned_budget;
use crate::wording::Wording;
use crate::world::{self, NodeIds, WorldFolder};
use crate::{io_at, BenchError};

/// Exact contexts of some questions, from `--contexts`: the folder path as given, then the question id, then the keys
/// of its context Nodes in prompt order. A question that is not here gets the Facts supplied context.
pub type Contexts = BTreeMap<String, BTreeMap<String, Vec<String>>>;

/// Reads a contexts file (`Contexts`). Fails with BenchError::Io or BenchError::Json on a file that is not one.
pub fn read_contexts(path: &Path) -> Result<Contexts, BenchError> {
    let text = fs::read_to_string(path).map_err(io_at(path))?;
    serde_json::from_str(&text).map_err(|e| BenchError::Json(path.to_path_buf(), e))
}

/// Writes one JSON line per question of `folders` that is not multi-step, to `out`, and returns how many lines. Each
/// line is `{"world", "id", "type", "messages", "schema", "maxTokens", "ids"}`: the folder path as given, the question
/// id and type, the messages of the request (`role`, `content`), its JSON schema or null, its `max_tokens`, and the
/// database id of every Node of the World by key.
///
/// The prompt is that of a run in Facts supplied, with the wording `Current`, the `aids` (for a building task) and the
/// `answering` rules, and the largest pinned budget of the Model Tiers (`largest_pinned_budget`), as the reference
/// models have. `contexts` replaces the context of the questions it names. A question it names that its folder does
/// not have is BenchError::World, and so is a context key that no Node has.
///
/// Nothing is written when any folder fails: the whole output is built first. Fails as `world::load_all` does on a
/// mistake in a folder.
pub fn write_requests(
    folders: &[PathBuf],
    out: &Path,
    contexts: &Contexts,
    aids: &[Aid],
    answering: Answering,
) -> Result<usize, BenchError> {
    let worlds = world::load_all(folders)?;
    let budget = largest_pinned_budget()?;
    let dir = tempfile::tempdir().map_err(|e| BenchError::Io(std::env::temp_dir(), e))?;
    let mut lines: Vec<String> = Vec::new();
    for (at, world) in worlds.iter().enumerate() {
        let folder = folders[at].to_string_lossy().into_owned();
        let file = dir.path().join(format!("{at}.world"));
        let ids = world::generate(world, &file)?;
        let given = contexts.get(&folder);
        if let Some(given) = given {
            for id in given.keys() {
                if !world.questions.iter().any(|q| q.id == *id) {
                    return Err(BenchError::World(format!(
                        "--contexts names the question {id} of {folder}, which has no such question"
                    )));
                }
            }
        }
        for question in &world.questions {
            if question.multi_step().is_some() {
                continue;
            }
            let pinned = pinned_context(&file, question.secrets, budget)?;
            let pinned_keys = ids.keys(&pinned.ids());
            let context = match given.and_then(|g| g.get(&question.id)) {
                Some(keys) => keys.clone(),
                None => prompt::facts_supplied(world, question, &pinned_keys),
            };
            let hints = if question.expect.is_some() && aids.contains(&Aid::Names) {
                build::named_hints(&question.text, world, &ids)
            } else {
                String::new()
            };
            let variant = Variant {
                aids: if question.expect.is_some() { aids } else { &[] },
                hints: &hints,
            };
            let built = prompt::build(
                &file,
                &ids,
                &pinned,
                &context,
                question,
                Wording::Current,
                variant,
                answering,
                &[],
            )?;
            let request = built.request;
            let line = json!({
                "world": folder,
                "id": question.id,
                "type": question.kind,
                "messages": request.messages.iter()
                    .map(|m| json!({"role": m.role, "content": m.content}))
                    .collect::<Vec<Value>>(),
                "schema": request.json_schema,
                "maxTokens": request.max_tokens,
                "ids": node_ids(&ids),
            });
            lines.push(line.to_string());
        }
    }
    write_lines(out, &lines)?;
    Ok(lines.len())
}

/// Every Node of the World by key, with its database id.
fn node_ids(ids: &NodeIds) -> Map<String, Value> {
    ids.0
        .iter()
        .map(|(key, id)| (key.clone(), json!(id)))
        .collect()
}

/// Writes `lines` to `out`, one per line, creating the folder of `out` when it is missing.
fn write_lines(out: &Path, lines: &[String]) -> Result<(), BenchError> {
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(io_at(parent))?;
    }
    let file = File::create(out).map_err(io_at(out))?;
    let mut writer = BufWriter::new(file);
    for line in lines {
        writeln!(writer, "{line}").map_err(io_at(out))?;
    }
    writer.flush().map_err(io_at(out))
}

/// Generates the World files of `worlds` in `dir`, one per World named by its index, and gives each with its ids.
pub(crate) fn generate_all(
    worlds: &[WorldFolder],
    dir: &Path,
) -> Result<Vec<(PathBuf, NodeIds)>, BenchError> {
    worlds
        .iter()
        .enumerate()
        .map(|(at, world)| {
            let file = dir.join(format!("{at}.world"));
            let ids = world::generate(world, &file)?;
            Ok((file, ids))
        })
        .collect()
}
