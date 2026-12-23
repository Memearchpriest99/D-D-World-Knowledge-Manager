//! The records file of a run, which is also what an interrupted run continues from.

use std::fs::File;
use std::path::{Path, PathBuf};

use crate::plan::Ask;
use crate::world::WorldFolder;
use crate::{BenchError, Record};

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
    pub fn open(_path: &Path, _worlds: &[WorldFolder]) -> Result<RecordFile, BenchError> {
        todo!("ticket 07")
    }

    /// Whether there is a record of this question for this model: the same World name, question id, model, mode,
    /// temperature and repeat. A record of a failed reply counts, so it is not asked again.
    pub fn has(&self, _worlds: &[WorldFolder], _model: &str, _ask: &Ask) -> bool {
        todo!("ticket 07")
    }

    /// Adds a record: one JSON line, written and flushed before this returns.
    pub fn push(&mut self, _record: Record) -> Result<(), BenchError> {
        let _ = (&self.path, &self.file);
        todo!("ticket 07")
    }
}
