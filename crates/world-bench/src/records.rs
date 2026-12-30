//! The records file of a run, which is also what an interrupted run continues from.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::aids::Aid;
use crate::answering::Answering;
use crate::plan::Pending;
use crate::wording::Wording;
use crate::world::WorldFolder;
use crate::{BenchError, Mode, Record};

/// The records file, open for adding, and every record in it.
pub(crate) struct RecordFile {
    path: PathBuf,
    file: File,
    /// In file order: those of earlier runs, then this run's.
    pub records: Vec<Record>,
}

impl RecordFile {
    /// Opens the records file at `path`, or creates it, and reads what earlier runs left. Never loses a complete
    /// line.
    ///
    /// Text after the last line break is a record that was cut off when a run was killed. It is removed from the
    /// file, and its question is asked again. Any other line that is not a record fails (BenchError::Json), and the
    /// file is left as it is.
    ///
    /// Fails with BenchError::World, leaving the file as it is, when a record is of one of `worlds` (by name) and was
    /// asked about other content: its `facts_hash` is not the folder's, or the folder has a question with its id that
    /// is not equal to `Record::question`. Old and new replies would then be scored as one run. The text names the
    /// World, the question id when that is what changed, and says to use another output folder. A record of a World
    /// or a question that is not in `worlds` is kept and is no problem.
    ///
    /// Fails with BenchError::Plan, leaving the file as it is, when any record has another wording than `wording`,
    /// another answering rules than `answering` (a Facts supplied or Full record) or, for a building task, other aids
    /// than `aids`: one output folder holds one of each.
    pub fn open(
        path: &Path,
        worlds: &[WorldFolder],
        wording: Wording,
        aids: &[Aid],
        answering: Answering,
    ) -> Result<RecordFile, BenchError> {
        let Contents {
            records,
            complete_len,
            len,
        } = read(path, worlds)?;
        for record in &records {
            if record.question.expect.is_some() && record.aids != aids {
                return Err(BenchError::Plan(format!(
                    "{}: its building tasks were asked with the aids {:?}, and this would add {:?}. One output folder \
holds one set of aids: use another output folder.",
                    path.display(),
                    record.aids,
                    aids
                )));
            }
            if matches!(record.mode, Mode::FactsSupplied | Mode::Full)
                && record.answering != answering
            {
                return Err(BenchError::Plan(format!(
                    "{}: its records have the answering rules {}, and this would add {}. One output folder holds one \
set of answering rules: use another output folder.",
                    path.display(),
                    record.answering.name(),
                    answering.name()
                )));
            }
            if record.wording != wording {
                return Err(BenchError::Plan(format!(
                    "{}: its records have the wording {}, and this would add the wording {}. One output folder holds \
one wording: use another output folder.",
                    path.display(),
                    record.wording.name(),
                    wording.name()
                )));
            }
        }

        // Windows refuses set_len on a handle opened for append only, so the cut-off tail is removed through a
        // handle of its own, which is closed before the append handle is opened.
        if complete_len < len {
            let truncating = OpenOptions::new()
                .write(true)
                .open(path)
                .map_err(|e| BenchError::Io(path.to_path_buf(), e))?;
            truncating
                .set_len(complete_len as u64)
                .map_err(|e| BenchError::Io(path.to_path_buf(), e))?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| BenchError::Io(path.to_path_buf(), e))?;
        Ok(RecordFile {
            path: path.to_path_buf(),
            file,
            records,
        })
    }

    /// Whether there is a record of this question for this model: the same World name, question id, model, mode,
    /// temperature and repeat. A record of a failed reply counts, so it is not asked again.
    pub fn has(&self, worlds: &[WorldFolder], model: &str, ask: &Pending) -> bool {
        let Some(folder) = worlds.get(ask.world) else {
            return false;
        };
        let Some(question) = folder.questions.get(ask.question) else {
            return false;
        };
        self.records.iter().any(|r| {
            r.world == folder.name
                && r.question.id == question.id
                && r.model == model
                && r.mode == ask.mode
                && r.temperature == ask.temperature
                && r.repeat == ask.repeat
        })
    }

    /// Adds a record: one JSON line, written and flushed before this returns.
    pub fn push(&mut self, record: Record) -> Result<(), BenchError> {
        let mut line =
            serde_json::to_string(&record).map_err(|e| BenchError::Json(self.path.clone(), e))?;
        line.push('\n');
        self.file
            .write_all(line.as_bytes())
            .and_then(|()| self.file.sync_data())
            .map_err(|e| BenchError::Io(self.path.clone(), e))?;
        self.records.push(record);
        Ok(())
    }
}

/// What a records file holds.
pub(crate) struct Contents {
    pub records: Vec<Record>,
    /// The bytes up to and including the last line break, and all of them.
    complete_len: usize,
    len: usize,
}

/// Reads the records file at `path` without changing it; none when there is no file. Fails as `RecordFile::open`
/// does on a line that is no record, on a record of other content of one of `worlds`, and on a record from before the
/// question set changed (no `Record::skipped`), which names no skipped count.
pub(crate) fn read(path: &Path, worlds: &[WorldFolder]) -> Result<Contents, BenchError> {
    // Bytes, not text: a run killed in the middle of a multi-byte character leaves a last line that is not UTF-8,
    // and that line must be cut off, not fail the whole file.
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(BenchError::Io(path.to_path_buf(), e)),
    };
    let complete_len = bytes
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |at| at + 1);
    let text = std::str::from_utf8(&bytes[..complete_len]).map_err(|e| {
        BenchError::Io(
            path.to_path_buf(),
            std::io::Error::new(ErrorKind::InvalidData, e),
        )
    })?;
    let mut records = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let record: Record =
            serde_json::from_str(line).map_err(|e| BenchError::Json(path.to_path_buf(), e))?;
        if record.skipped.is_none() {
            return Err(BenchError::World(format!(
                "{}: a record was made before the question set changed (secrets are always on now, ADR 0034), so it \
cannot be continued or scored with these. Use another output folder.",
                path.display()
            )));
        }
        check_continues(&record, worlds)?;
        records.push(record);
    }
    Ok(Contents {
        records,
        complete_len,
        len: bytes.len(),
    })
}

/// Whether a record may be continued over the Worlds of this run: its World, if one has the record's name, must have
/// the same `facts.json` and the same question under the record's id. Otherwise old and new replies would be scored
/// as one run.
fn check_continues(record: &Record, worlds: &[WorldFolder]) -> Result<(), BenchError> {
    let Some(folder) = worlds.iter().find(|w| w.name == record.world) else {
        return Ok(());
    };
    let refuse = |what: String| {
        Err(BenchError::World(format!(
            "{}: {what}; the records of an earlier run cannot be continued with it. Use another output folder.",
            folder.name
        )))
    };
    if folder.facts_hash != record.facts_hash {
        return refuse("its facts.json is not the one the records were made from".into());
    }
    match folder.questions.iter().find(|q| q.id == record.question.id) {
        Some(question) if *question != record.question => refuse(format!(
            "the question {} is not the one the records were made from",
            question.id
        )),
        _ => Ok(()),
    }
}
