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
        writeln!(f, "| World | Model | Mode | Correct |")?;
        writeln!(f, "| --- | --- | --- | --- |")?;
        for s in &self.scores {
            let mode = match s.mode {
                Mode::SearchOnly => "Search only",
                Mode::FactsSupplied => "Facts supplied",
                Mode::Full => "Full",
            };
            writeln!(
                f,
                "| {} | {} | {mode} | {}/{} |",
                s.world, s.model, s.correct, s.asked
            )?;
        }
        Ok(())
    }
}

/// The report for these records.
pub fn report(records: &[Record]) -> Report {
    let mut scores: Vec<Score> = Vec::new();
    for record in records {
        let at = scores.iter().position(|s| {
            s.world == record.world && s.model == record.model && s.mode == record.mode
        });
        let index = match at {
            Some(index) => index,
            None => {
                scores.push(Score {
                    world: record.world.clone(),
                    model: record.model.clone(),
                    mode: record.mode,
                    asked: 0,
                    correct: 0,
                });
                scores.len() - 1
            }
        };
        let score = &mut scores[index];
        score.asked += 1;
        if record.correct() {
            score.correct += 1;
        }
    }
    Report { scores }
}
