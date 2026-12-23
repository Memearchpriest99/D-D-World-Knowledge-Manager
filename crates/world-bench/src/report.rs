//! The report. It is computed from the records alone, so it can be rebuilt without the GPU or the World.
//!
//! The pass bar is ADR 0033's. Every comparison with it is made in whole numbers (`correct * 100 >= 80 * asked`), so
//! that a score exactly on the bar is judged right.

use crate::{Mode, Record};

/// The least share of correct replies a model passes with, in percent.
const CORRECT_BAR: usize = 80;
/// The largest share of replies with invented content a model passes with, in percent.
const INVENTED_BAR: usize = 5;
/// A World with a smaller share of correct replies in Full mode is flagged, in percent.
const WORLD_BAR: usize = 70;
/// How many Worlds a whole verdict covers, the control not counted.
const WORLDS: usize = 3;
/// How long an answer may take, in milliseconds, this much included.
const ANSWER_MS: u64 = 15_000;
/// The least share of answers within ANSWER_MS, in percent.
const SPEED_BAR: usize = 95;
/// How many clean passes are listed for hand-checking, per model and mode.
const SAMPLE: usize = 10;

/// How one model did on one World in one mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Score {
    pub world: String,
    /// Whether the World is the control: reported apart, and never pooled.
    pub control: bool,
    pub model: String,
    pub mode: Mode,
    /// The replies scored. For Search only, without those in `nothing_needed`.
    pub asked: usize,
    pub correct: usize,
    /// The replies with any invented content.
    pub invented: usize,
    /// The replies that leak a DM Secret.
    pub leaks: usize,
    /// The replies complete within ANSWER_MS.
    pub in_time: usize,
    /// Search only: the questions that need no Node (`Question::needed` is empty). They always pass, which says
    /// nothing about retrieval, so they are in no other count. 0 in the other modes.
    pub nothing_needed: usize,
    /// Full only: less than WORLD_BAR of the replies are correct. The control is flagged like any World.
    pub weak: bool,
}

/// How one model did on one question type in one mode, over every World but the control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeScore {
    /// The question type, as `Question::kind`.
    pub kind: String,
    pub model: String,
    pub mode: Mode,
    /// As in `Score`: Search only leaves out the questions that need no Node.
    pub asked: usize,
    pub correct: usize,
    pub invented: usize,
    pub leaks: usize,
}

/// Whether a model meets the pass bar: Full mode, pooled over every World but the control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub model: String,
    /// The tier's generation model, as `Record::generation`.
    pub generation: String,
    /// The Worlds it covers, in order of first appearance.
    pub worlds: Vec<String>,
    /// Fewer than WORLDS Worlds.
    pub partial: bool,
    pub asked: usize,
    pub correct: usize,
    pub invented: usize,
    pub leaks: usize,
    /// At least CORRECT_BAR correct, at most INVENTED_BAR invented, and no leak. Speed is not part of it.
    pub passed: bool,
    /// The replies complete within ANSWER_MS, a weak match's refusal included.
    pub in_time: usize,
    /// Whether at least SPEED_BAR of the replies are in time. Only for the 4B model (`4b` is one of the parts of
    /// `generation` between hyphens, ignoring case); None for any other.
    pub fast: Option<bool>,
}

/// One reply listed for reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub world: String,
    pub model: String,
    pub mode: Mode,
    /// The question's id.
    pub id: String,
    /// The question's text.
    pub question: String,
    pub reply: String,
    /// `Record::reasons`; empty for a clean pass.
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// One per model with a Full record on a World other than the control, in order of first appearance.
    pub verdicts: Vec<Verdict>,
    /// One per World, model and mode, in order of first appearance in the records.
    pub scores: Vec<Score>,
    /// One per question type, model and mode, in order of first appearance. A Search only group in which no question
    /// needs a Node is left out.
    pub types: Vec<TypeScore>,
    /// Every record with a reason (`Record::reasons`), in record order: wrong, invented or leaking, in any mode, the
    /// control included.
    pub failed: Vec<Item>,
    /// A random sample of the clean passes (no reason) for hand-checking: up to SAMPLE per model and mode, the
    /// control included. Never Search only, which has no reply.
    ///
    /// Repeatable, so a rebuilt report lists the same ones whatever the order of the records: the lowest by
    /// `diagnostics::hash_text("<question id>/<world>/<model>")`, in that order. The id stands first because that
    /// hash spreads the last characters of a text badly. Models and modes in order of first appearance.
    pub sample: Vec<Item>,
}

/// Markdown, in this order, with a blank line around each heading, paragraph, table and list:
///
/// ```text
/// # Lore benchmark
///
/// ## Verdict
///
/// Full mode, over every World but the control. The bar: at least 80% correct, at most 5% invented, no leak.
///
/// - large (qwen3.5-4b-q4_k_m): PASS, partial (2 of 3 Worlds). Correct 80/100 (80.0%), invented 5/100 (5.0%), leaks 0.
///   Within 15 s: 95/100 (95.0%), speed PASS.
/// - small (qwen3.5-2b-q4_k_m): FAIL. Correct 70/100 (70.0%), invented 5/100 (5.0%), leaks 1.
///   Within 15 s: 99/100 (99.0%), speed not judged (4B model only).
///
/// ## Scores by World
///
/// | World | Model | Mode | Correct | Invented | Leaks | Within 15 s | Notes |
/// | --- | --- | --- | --- | --- | --- | --- | --- |
/// | tiny | large | Search only | 4/5 | - | - | - | 1 needs no Node |
/// | tiny | large | Full | 3/6 | 1/6 | 0 | 6/6 | under 70% |
///
/// ## Control
///
/// (the same table, for the control's scores)
///
/// ## Scores by question type
///
/// | Type | Model | Mode | Correct | Invented | Leaks |
/// | --- | --- | --- | --- | --- | --- |
/// | direct | large | Full | 3/6 | 1/6 | 0 |
///
/// ## Failed
///
/// - tiny q002 (large, Full): Which kingdom holds the city that Queen Ilse rules?
///   - missing fact: Harrow
///   - invented: not in the prompt: Gorlan
///
///   > Gorlan holds it [1].
///
/// ## Passed, to check by hand
///
/// - tiny q001 (large, Full): Who rules Vare?
///
///   > Queen Ilse [3].
/// ```
///
/// `, partial (<n> of 3 Worlds)` only when partial. Without a verdict, the list is the line `No verdict: no reply in
/// Full mode.` The Control section only when a score is the control's. A Search only row has `-` for Invented, Leaks
/// and Within 15 s. Notes is empty when there is nothing to note. Each line of a reply is quoted on its own
/// (`  > `), and a blank reply is `  > (no reply)`. An empty Failed or Passed section says `None.`
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let _ = (WORLDS, f);
        todo!("ticket 06")
    }
}

/// The report for these records.
pub fn report(records: &[Record]) -> Report {
    Report {
        verdicts: verdicts(records),
        scores: scores(records),
        types: types(records),
        failed: failed(records),
        sample: sample(records),
    }
}

/// `Report::verdicts`.
fn verdicts(records: &[Record]) -> Vec<Verdict> {
    let _ = (records, CORRECT_BAR, INVENTED_BAR, ANSWER_MS, SPEED_BAR);
    todo!("ticket 06")
}

/// `Report::scores`.
fn scores(records: &[Record]) -> Vec<Score> {
    let _ = (records, WORLD_BAR);
    todo!("ticket 06")
}

/// `Report::types`.
fn types(records: &[Record]) -> Vec<TypeScore> {
    let _ = records;
    todo!("ticket 06")
}

/// `Report::failed`.
fn failed(records: &[Record]) -> Vec<Item> {
    let _ = records;
    todo!("ticket 06")
}

/// `Report::sample`.
fn sample(records: &[Record]) -> Vec<Item> {
    let _ = (records, SAMPLE);
    todo!("ticket 06")
}
