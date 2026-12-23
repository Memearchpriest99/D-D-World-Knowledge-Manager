//! The report. It is computed from the records alone, so it can be rebuilt without the GPU or the World.

use crate::{Mode, Record};

/// How one model did on one World in one mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    pub world: String,
    pub model: String,
    pub mode: Mode,
    pub asked: usize,
    pub correct: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// One per World, model and mode, in order of first appearance in the records.
    pub scores: Vec<Score>,
}

/// Markdown: a table with one row per score, holding the World, model, mode and `<correct>/<asked>`.
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        todo!()
    }
}

/// The report for these records.
pub fn report(records: &[Record]) -> Report {
    todo!()
}
