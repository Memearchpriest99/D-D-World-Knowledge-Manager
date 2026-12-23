//! Reference models (ADR 0033): hosted models that answer the Facts supplied prompts outside this crate, by hand or
//! through a Claude Code subagent, to show whether a question is fair and how far the local models are behind.
//!
//! `export` writes the prompts to a file and `score_answers` reads the answers from one. Nothing here reaches a
//! model or the network. The only World files used are those generated from a World folder, so no user's World can
//! end up in a prompt.

use std::path::{Path, PathBuf};

use crate::{BenchError, RunOutput};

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

/// Writes the Facts supplied prompt of every question of the World `folders` to PROMPTS_FILE in `out`, and returns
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
    let _ = (folders, out);
    todo!("ticket 09")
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
/// - as `RecordFile::open` does, on records of other content;
/// - BenchError::Answers when this model has a record of the same question with another reply. The text names the id
///   and says to use another model name or output folder.
pub fn score_answers(
    folders: &[PathBuf],
    answers: &Path,
    out: &Path,
    lock_file: &Path,
) -> Result<RunOutput, BenchError> {
    let _ = (folders, answers, out, lock_file);
    todo!("ticket 09")
}
