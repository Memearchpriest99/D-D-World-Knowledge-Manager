//! The report. It is computed from the records alone, so it can be rebuilt without the GPU or the World.
//!
//! The pass bar is ADR 0033's. A score exactly on it passes: counts are compared with it in whole numbers
//! (`correct * 100 >= 80 * asked`), and sums of means with an allowance for rounding (`Verdict`).

use diagnostics::hash_text;

use crate::{Mode, Record, Setup};
use std::cmp::Ordering;

/// The least share of correct replies a model passes with, in percent.
const CORRECT_BAR: usize = 80;
/// The largest share of replies with invented content a model passes with, in percent.
const INVENTED_BAR: usize = 5;
/// A World with a smaller share of correct replies in Full mode is flagged, in percent.
const WORLD_BAR: usize = 70;
/// The size class of the World the temperature is chosen on.
const SWEEP_WORLD: u32 = 300;
/// How many Worlds a whole verdict covers, the control not counted.
const WORLDS: usize = 3;
/// How long an answer may take, in milliseconds, this much included.
const ANSWER_MS: u64 = 15_000;
/// The least share of answers within ANSWER_MS, in percent.
const SPEED_BAR: usize = 95;
/// How long a building turn may take, in milliseconds, this much included.
const BUILD_MS: u64 = 45_000;
/// How many clean passes are listed for hand-checking, per model and mode.
const SAMPLE: usize = 10;

/// The allowance for rounding in a sum of means, so that a score exactly on a bar passes.
const ROUNDING: f64 = 1e-6;

/// How one model did on one World in one mode at one temperature, all its repeats together.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub world: String,
    /// Whether the World is the control: reported apart, and never pooled.
    pub control: bool,
    pub model: String,
    /// Whether it is a reference model (`Record::reference`).
    pub reference: bool,
    pub mode: Mode,
    /// As `Record::temperature`.
    pub temperature: Option<f64>,
    /// The replies scored. For Search only, without those in `nothing_needed`.
    pub asked: usize,
    pub correct: usize,
    /// The replies with any invented content.
    pub invented: usize,
    /// The replies that leak a DM Secret.
    pub leaks: usize,
    /// The replies that failed or timed out (`Record::error`). They are in `asked`, and not correct.
    pub no_reply: usize,
    /// The replies complete within ANSWER_MS. A failed one never is. 0 for a reference model, whose time is not known.
    pub in_time: usize,
    /// Search only: the questions that need no Node (`Question::needed` is empty). They always pass, which says
    /// nothing about retrieval, so they are in no other count. 0 in the other modes.
    pub nothing_needed: usize,
    /// Full only: less than WORLD_BAR of the replies are correct. The control is flagged like any World.
    pub weak: bool,
}

/// How one model did on one question type in one mode at one temperature, over every World but the control. Like the
/// verdict, only at the chosen temperature when there is a choice, and each question counts once, as the mean of its runs.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeScore {
    /// The question type, as `Question::kind`.
    pub kind: String,
    pub model: String,
    pub mode: Mode,
    /// As `Record::temperature`.
    pub temperature: Option<f64>,
    /// The questions, not the replies. As in `Score`, Search only leaves out those that need no Node.
    pub asked: usize,
    /// As `Verdict::correct`.
    pub correct: f64,
    /// As `Verdict::invented`.
    pub invented: f64,
    /// The replies that leak a DM Secret, in any run.
    pub leaks: usize,
}

/// How one model did on all questions in Search only or Facts supplied at one temperature, pooled like the verdict: over
/// every World but the control, at the chosen temperature when there is a choice, each question once as the mean of its
/// runs. Beside the verdict's Full it shows whether retrieval or the model fails. No bar applies to it.
#[derive(Clone, Debug, PartialEq)]
pub struct ModeTotal {
    pub model: String,
    /// Search only or Facts supplied.
    pub mode: Mode,
    /// As `Record::temperature`.
    pub temperature: Option<f64>,
    /// The Worlds it covers, in order of first appearance.
    pub worlds: Vec<String>,
    /// Fewer than WORLDS Worlds.
    pub partial: bool,
    /// The questions, not the replies. For Search only, without those in `nothing_needed`.
    pub asked: usize,
    /// As `Verdict::correct`.
    pub correct: f64,
    /// As `Verdict::invented`.
    pub invented: f64,
    /// The replies that leak a DM Secret, in any run.
    pub leaks: usize,
    /// As in `Score`.
    pub nothing_needed: usize,
}

/// The temperature a model answers questions best at, from the temperature sweep.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub model: String,
    /// The largest share of correct replies among the `scores` that qualify; when none does, among all. A tie goes to
    /// the lower temperature. Shares are compared in whole numbers (`a.correct * b.asked` with `b.correct * a.asked`),
    /// never as counts: the temperatures have different numbers of runs.
    pub temperature: f64,
    /// Whether that temperature qualifies. False means that none does.
    pub qualified: bool,
    /// One per temperature, the lowest first.
    pub scores: Vec<TemperatureScore>,
}

/// How a model did at one temperature of the sweep, in Full mode. The counts are over all its runs. Each run asks the
/// same questions, so a share of these counts is the mean of the runs.
#[derive(Clone, Debug, PartialEq)]
pub struct TemperatureScore {
    pub temperature: f64,
    /// How many different `Record::repeat` there are.
    pub runs: usize,
    /// The replies, failed ones included.
    pub asked: usize,
    pub correct: usize,
    /// The replies with any invented content.
    pub invented: usize,
    /// The replies that leak a DM Secret.
    pub leaks: usize,
    /// At most INVENTED_BAR invented, and no leak in any run. CORRECT_BAR is not part of it.
    pub qualifies: bool,
}

/// Whether a model meets the pass bar: Full mode, pooled over every World but the control.
///
/// Judged at the model's chosen temperature (`Report::choices`), and at each temperature apart when there is no
/// choice. A question (a World and a question id) counts once, as the mean of its runs: correct in two of three is 2/3.
/// So a World of the sweep weighs no more than one that was asked once. `leaks` alone counts every run: a single leak
/// fails the model.
///
/// The sums of such means are not exact (18 times 2/3), so every comparison of one with a bar allows for a rounding
/// error of a millionth of a question: a score exactly on the bar passes.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub model: String,
    /// The tier's generation model, as `Record::generation`.
    pub generation: String,
    /// As `Record::temperature`.
    pub temperature: Option<f64>,
    /// The Worlds it covers, in order of first appearance.
    pub worlds: Vec<String>,
    /// Fewer than WORLDS Worlds.
    pub partial: bool,
    /// The questions, not the replies.
    pub asked: usize,
    /// The sum over the questions of the share of its runs that are correct.
    pub correct: f64,
    /// The sum over the questions of the share of its runs with any invented content.
    pub invented: f64,
    /// The replies that leak a DM Secret, in any run.
    pub leaks: usize,
    /// At least CORRECT_BAR correct, at most INVENTED_BAR invented, and no leak. Speed is not part of it.
    pub passed: bool,
    /// The sum over the questions of the share of its runs that failed or timed out.
    pub no_reply: f64,
    /// The sum over the questions of the share of its runs complete within ANSWER_MS, a weak match's refusal included. A
    /// failed one never is.
    pub in_time: f64,
    /// Whether at least SPEED_BAR of `asked` are in time. Only for the 4B model (`4b` is one of the parts of
    /// `generation` between hyphens, ignoring case); None for any other.
    pub fast: Option<bool>,
}

/// One reply listed for reading.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub world: String,
    pub model: String,
    pub mode: Mode,
    /// As `Record::temperature`.
    pub temperature: Option<f64>,
    /// As `Record::repeat`.
    pub repeat: u32,
    /// The question's id.
    pub id: String,
    /// The question's text.
    pub question: String,
    pub reply: String,
    /// `Record::reasons`; empty for a clean pass.
    pub reasons: Vec<String>,
}

/// A question the Lore Assistant and Full mode did differently on, with the same model.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    pub assistant: Item,
    pub full: Item,
}

/// The building tasks (`Question::expect`), judged on their own (ADR 0033). Empty when none was asked.
///
/// The types are those of the questions, with the same rules over the building tasks' records alone, but for two things:
/// `in_time` and `fast` are about BUILD_MS in place of ANSWER_MS, and a verdict is never `partial`, as only the 300-Node
/// World has building tasks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Building {
    /// The chosen temperature per model, from building tasks only, as `Report::choices` is from questions only: the two
    /// can differ.
    pub choices: Vec<Choice>,
    /// As `Report::verdicts`, at the temperature in `Building::choices`.
    pub verdicts: Vec<Verdict>,
    /// As `Report::scores`.
    pub scores: Vec<Score>,
}

/// `choices`, `verdicts`, `totals`, `scores`, `types` and `differences` are about questions only: no building task enters them. The
/// other lists hold both.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Each model's id with what it ran on: every different pair among the records, in order of first appearance. A
    /// record without a setup adds none.
    pub setups: Vec<(String, Setup)>,
    /// The chosen temperature per model, in order of first appearance. From the Full records of the 300-Node World
    /// that is not the control (`Record::size_class`), and only for a model asked there at two or more temperatures.
    /// No other World, mode or model enters it.
    pub choices: Vec<Choice>,
    /// One per model and temperature with a Full record on a World other than the control, in order of first
    /// appearance. For a model in `choices`, only the one at the chosen temperature.
    pub verdicts: Vec<Verdict>,
    /// One per model, mode (Search only and Facts supplied) and temperature with a record on a World other than the
    /// control, reference models included, in order of first appearance. For a model in `choices`, only at the chosen
    /// temperature. A Search only group in which no question needs a Node is left out.
    pub totals: Vec<ModeTotal>,
    /// One per World, model, mode and temperature, whatever the choice, in order of first appearance in the records.
    pub scores: Vec<Score>,
    /// One per question type, model, mode and temperature, in order of first appearance. For a model in `choices`,
    /// only at the chosen temperature, in Search only and by the Lore Assistant. A Search only group in which no question
    /// needs a Node is left out.
    pub types: Vec<TypeScore>,
    /// Every record with a reason (`Record::reasons`), in record order: wrong, invented or leaking, in any mode, the
    /// control included.
    pub failed: Vec<Item>,
    /// A random sample of the clean passes (no reason) for hand-checking: up to SAMPLE per model and mode, the
    /// control included. Never Search only, which has no reply. No question of a World twice: only the first run
    /// (`Record::repeat` 1) at the model's chosen temperature, or without a choice at the lowest one with a clean pass.
    ///
    /// Repeatable, so a rebuilt report lists the same ones whatever the order of the records: the lowest by
    /// `diagnostics::hash_text("<question id>/<world>/<model>")`, in that order. The id stands first because that
    /// hash spreads the last characters of a text badly. Models and modes in order of first appearance.
    ///
    /// First the questions, then the building tasks by the same rules: up to SAMPLE more per model and mode, at the
    /// temperature in `Building::choices`.
    pub sample: Vec<Item>,
    /// The questions on which the Lore Assistant and Full mode differ in at least one of: whether the reply is correct
    /// (`Record::correct`), whether it invents anything, whether it leaks. Different wording alone is no difference.
    ///
    /// One per Lore Assistant record, in record order, the control included. Its Full record is the one of the same
    /// World, question id and model, the first run (`Record::repeat` 1) at the model's chosen temperature, or without
    /// a choice at the lowest one. Without such a record there is nothing to compare, and no entry.
    pub differences: Vec<Difference>,
    pub building: Building,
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
/// Search only and Facts supplied, pooled the same way, to trace a failure to retrieval or to the model. No bar applies.
///
/// - large, Search only: correct 80/90 (88.9%). 10 needs no Node.
/// - large, Facts supplied at 0.3, partial (2 of 3 Worlds): correct 90.3/100 (90.3%), invented 2/100 (2.0%), leaks 0.
///
/// ## Temperature
///
/// Chosen in Full mode on the 300-Node World: the most correct with at most 5% invented and no leak, the lower on a tie.
///
/// - large: 0.3
/// - small: none qualifies; the most correct is 0
///
/// | Model | Temperature | Runs | Correct | Invented | Leaks | Qualifies |
/// | --- | --- | --- | --- | --- | --- | --- |
/// | large | 0 | 1 | 24/34 (70.6%) | 1/34 (2.9%) | 0 | yes |
/// | large | 0.3 | 3 | 84/102 (82.4%) | 3/102 (2.9%) | 0 | yes |
/// | small | 0 | 1 | 20/34 (58.8%) | 1/34 (2.9%) | 1 | no |
///
/// ## Setup
///
/// - large: NVIDIA GeForce RTX 5060 Laptop GPU (driver 621.24), backend cuda, context 4096 tokens
///   Qwen_Qwen3.5-4B-Q4_K_M.gguf, Qwen3-Embedding-0.6B-Q5_K_M.gguf
///
/// ## Scores by World
///
/// | World | Model | Mode | Correct | Invented | Leaks | Within 15 s | Notes |
/// | --- | --- | --- | --- | --- | --- | --- | --- |
/// | tiny | large | Search only | 4/5 | - | - | - | 1 needs no Node |
/// | tiny | large | Full | 3/6 | 1/6 | 0 | 6/6 | under 70% |
/// | tiny | claude-sonnet | Facts supplied | 6/6 | 0/6 | 0 | - | reference |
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
/// ## Lore Assistant
///
/// The app's current Lore Assistant, unchanged, asked each question once. It counts towards no verdict and no choice of a temperature.
///
/// | World | Model | Mode | Correct | Invented | Leaks | Within 15 s | Notes |
/// | --- | --- | --- | --- | --- | --- | --- | --- |
/// | tiny | large | Lore Assistant | 2/6 | 1/6 | 0 | 6/6 |  |
/// | padded | large | Lore Assistant | 2/6 | 1/6 | 0 | 6/6 | control |
///
/// | Type | Model | Mode | Correct | Invented | Leaks |
/// | --- | --- | --- | --- | --- | --- |
/// | direct | large | Lore Assistant | 2/6 | 1/6 | 0 |
///
/// ### Judged differently in Full mode
///
/// - tiny q003 (large, Lore Assistant): Who are the members of the Salt Guild?
///   - missing fact: Mirren
///
///   > Tam Oake [6].
///
/// - tiny q003 (large, Full at 0.3): Who are the members of the Salt Guild?
///
///   > Tam Oake [6] and Mirren [7].
///
/// ## Building tasks
///
/// Judged on their own, in Full mode. The bar: at least 80% correct, at most 5% invented, no leak.
///
/// - large (qwen3.5-4b-q4_k_m) at 0.3: PASS. Correct 25/30 (83.3%), invented 1/30 (3.3%), leaks 0.
///   Within 45 s: 30/30 (100.0%), speed PASS.
///
/// ### Temperature
///
/// (as under Temperature, from the building tasks)
///
/// ### Scores
///
/// | World | Model | Mode | Correct | Invented | Leaks | Within 45 s | Notes |
/// | --- | --- | --- | --- | --- | --- | --- | --- |
/// | tiny | large | Full | 25/30 | 1/30 | 0 | 30/30 | at 0.3 |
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
/// The paragraph on Search only and Facts supplied and its list, one line per total, only when there are `totals`. A Search
/// only line has no invented or leak count, and ` <n> needs no Node.` at its end only when some need none.
///
/// A count that is a sum of means (a verdict, a total, a question type) is written with at most one decimal place, and
/// without one when that is 0: `8.3/10 (83.3%)`, `8/10 (80.0%)`. Its percentage is that of the exact sum.
///
/// The Temperature section only when there is a choice; its table has the `scores` of every choice, in order.
///
/// Where a temperature is known it is shown: a verdict starts `- large (qwen3.5-4b-q4_k_m) at 0.3: `, a World's Notes
/// start with `at 0.3`, and the mode of a question type and of a listed reply is `Full at 0.3`. A listed reply that is
/// not the first run adds the run: `(large, Full at 0.3, run 2)`. Temperatures are written as `{}` writes them (`0`).
///
/// The Lore Assistant section only when a score is the Lore Assistant's. Its scores and question types are in its two
/// tables and in no other; a control's score has `control` as the first of its Notes there, and does not make a Control
/// section. The `differences` follow, each as two listed replies, the Lore Assistant's first, and the line `None.`
/// when there are none. Its wrong replies are still in Failed, and its clean passes in the sample.
///
/// The Building tasks section only when `Building::scores` is not empty; the Temperature part of it only when it has a
/// choice, and `No verdict: no reply in Full mode.` when it has no verdict.
///
/// The Setup section only when there is a setup; ` (driver <version>)` only when the version is known. With failed
/// replies, a verdict's first line ends in ` No reply: <n>.` and a World's Notes hold `<n> without a reply`,
/// before the other counts.
/// `, partial (<n> of 3 Worlds)` only when partial. Without a verdict, the list is the line `No verdict: no reply in
/// Full mode.` The Control section only when a score is the control's. A Search only row has `-` for Invented, Leaks
/// and Within 15 s. A reference model's row has `-` for Within 15 s, and its Notes start with `reference`. Notes is empty when there is nothing to note. Each line of a reply is quoted on its own
/// (`  > `), and a blank reply is `  > (no reply)`. An empty Failed or Passed section says `None.`
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (control, world): (Vec<&Score>, Vec<&Score>) = self
            .scores
            .iter()
            .filter(|s| s.mode != Mode::LoreAssistant)
            .partition(|s| s.control);
        let lore: Vec<&Score> = self
            .scores
            .iter()
            .filter(|s| s.mode == Mode::LoreAssistant)
            .collect();
        let (lore_types, types): (Vec<&TypeScore>, Vec<&TypeScore>) = self
            .types
            .iter()
            .partition(|t| t.mode == Mode::LoreAssistant);
        let verdict = if self.verdicts.is_empty() {
            "No verdict: no reply in Full mode.".to_string()
        } else {
            self.verdicts
                .iter()
                .map(|v| verdict_text(v, ANSWER_MS))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut blocks = vec![
            "# Lore benchmark".to_string(),
            format!(
                "## Verdict\n\nFull mode, over every World but the control. The bar: at least {CORRECT_BAR}% correct, at most {INVENTED_BAR}% invented, no leak."
            ),
            verdict,
        ];
        if !self.totals.is_empty() {
            blocks.push(totals_text(&self.totals));
        }
        if !self.choices.is_empty() {
            blocks.push(choice_text(&self.choices, "## Temperature"));
        }
        if !self.setups.is_empty() {
            let lines: Vec<String> = self.setups.iter().map(setup_text).collect();
            blocks.push(format!("## Setup\n\n{}", lines.join("\n")));
        }
        blocks.push(format!(
            "## Scores by World\n\n{}",
            score_table(&world, ANSWER_MS)
        ));
        if !control.is_empty() {
            blocks.push(format!(
                "## Control\n\n{}",
                score_table(&control, ANSWER_MS)
            ));
        }
        blocks.push(format!(
            "## Scores by question type\n\n{}",
            type_table(&types)
        ));
        if !lore.is_empty() {
            blocks.push(lore_text(&lore, &lore_types, &self.differences));
        }
        if !self.building.scores.is_empty() {
            blocks.push(building_text(&self.building));
        }
        blocks.push(format!("## Failed\n\n{}", item_list(&self.failed)));
        blocks.push(format!(
            "## Passed, to check by hand\n\n{}",
            item_list(&self.sample)
        ));
        writeln!(f, "{}", blocks.join("\n\n"))
    }
}

/// The Lore Assistant section: its heading, the rule, its scores and question types, then the differences from Full.
fn lore_text(scores: &[&Score], types: &[&TypeScore], differences: &[Difference]) -> String {
    let listed: Vec<Item> = differences
        .iter()
        .flat_map(|d| [d.assistant.clone(), d.full.clone()])
        .collect();
    format!(
        "## Lore Assistant\n\nThe app's current Lore Assistant, unchanged, asked each question once. It counts towards no verdict and no choice of a temperature.\n\n{}\n\n{}\n\n### Judged differently in Full mode\n\n{}",
        score_table(scores, ANSWER_MS),
        type_table(types),
        item_list(&listed),
    )
}

/// The Building tasks section, as the example of `Report`'s Display gives it. The lines are those of `verdict_text`,
/// `choice_text` and `score_table`, which need the time limit, and `choice_text` its heading, as a parameter.
fn building_text(building: &Building) -> String {
    let verdict = if building.verdicts.is_empty() {
        "No verdict: no reply in Full mode.".to_string()
    } else {
        building
            .verdicts
            .iter()
            .map(|v| verdict_text(v, BUILD_MS))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut blocks = vec![
        "## Building tasks".to_string(),
        format!(
            "Judged on their own, in Full mode. The bar: at least {CORRECT_BAR}% correct, at most {INVENTED_BAR}% invented, no leak."
        ),
        verdict,
    ];
    if !building.choices.is_empty() {
        blocks.push(choice_text(&building.choices, "### Temperature"));
    }
    let rows: Vec<&Score> = building.scores.iter().collect();
    blocks.push(format!("### Scores\n\n{}", score_table(&rows, BUILD_MS)));
    blocks.join("\n\n")
}

/// The name of a mode as the report writes it.
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::SearchOnly => "Search only",
        Mode::FactsSupplied => "Facts supplied",
        Mode::Full => "Full",
        Mode::LoreAssistant => "Lore Assistant",
    }
}

/// `part` as a percentage to one decimal place, `0.0` when `whole` is 0. `part` is exact, not rounded by `count`.
fn percent(part: f64, whole: usize) -> String {
    if whole == 0 {
        return "0.0".to_string();
    }
    format!("{:.1}", part * 100.0 / whole as f64)
}

/// A count that is a sum of means, to one decimal place and without one when that is 0: `8.3`, `8`.
fn count(x: f64) -> String {
    format!("{}", (x * 10.0).round() / 10.0)
}

/// One verdict as two list lines: the verdict and the correct, invented and leak counts, then the speed.
fn verdict_text(v: &Verdict, limit_ms: u64) -> String {
    let outcome = if v.passed { "PASS" } else { "FAIL" };
    let partial = if v.partial {
        format!(", partial ({} of {WORLDS} Worlds)", v.worlds.len())
    } else {
        String::new()
    };
    let speed = match v.fast {
        Some(true) => "PASS",
        Some(false) => "FAIL",
        None => "not judged (4B model only)",
    };
    let no_reply = if v.no_reply > 0.0 {
        format!(" No reply: {}.", count(v.no_reply))
    } else {
        String::new()
    };
    let at = v
        .temperature
        .map_or_else(String::new, |t| format!(" at {t}"));
    format!(
        "- {} ({}){at}: {outcome}{partial}. Correct {}/{} ({}%), invented {}/{} ({}%), leaks {}.{no_reply}\n  Within {} s: {}/{} ({}%), speed {speed}.",
        v.model,
        v.generation,
        count(v.correct),
        v.asked,
        percent(v.correct, v.asked),
        count(v.invented),
        v.asked,
        percent(v.invented, v.asked),
        v.leaks,
        limit_ms / 1000,
        count(v.in_time),
        v.asked,
        percent(v.in_time, v.asked),
    )
}

/// The Search only and Facts supplied paragraph, with one list line per total. No heading, as in the verdict.
fn totals_text(totals: &[ModeTotal]) -> String {
    let lines: Vec<String> = totals.iter().map(total_text).collect();
    format!(
        "Search only and Facts supplied, pooled the same way, to trace a failure to retrieval or to the model. No bar applies.\n\n{}",
        lines.join("\n")
    )
}

/// One total as a list line. A Search only line has no invented or leak count.
fn total_text(t: &ModeTotal) -> String {
    let partial = if t.partial {
        format!(", partial ({} of {WORLDS} Worlds)", t.worlds.len())
    } else {
        String::new()
    };
    let label = mode_label(t.mode, t.temperature);
    let correct = format!(
        "correct {}/{} ({}%)",
        count(t.correct),
        t.asked,
        percent(t.correct, t.asked)
    );
    if t.mode == Mode::SearchOnly {
        let nothing = if t.nothing_needed > 0 {
            format!(" {} needs no Node.", t.nothing_needed)
        } else {
            String::new()
        };
        format!("- {}, {label}{partial}: {correct}.{nothing}", t.model)
    } else {
        format!(
            "- {}, {label}{partial}: {correct}, invented {}/{} ({}%), leaks {}.",
            t.model,
            count(t.invented),
            t.asked,
            percent(t.invented, t.asked),
            t.leaks
        )
    }
}

/// The Temperature section: its heading, the rule, one list line per choice, and the table.
fn choice_text(choices: &[Choice], heading: &str) -> String {
    let lines: Vec<String> = choices
        .iter()
        .map(|c| {
            if c.qualified {
                format!("- {}: {}", c.model, c.temperature)
            } else {
                format!(
                    "- {}: none qualifies; the most correct is {}",
                    c.model, c.temperature
                )
            }
        })
        .collect();
    let rows: Vec<String> = choices
        .iter()
        .flat_map(|c| {
            c.scores.iter().map(move |s| {
                format!(
                    "| {} | {} | {} | {}/{} ({}%) | {}/{} ({}%) | {} | {} |",
                    c.model,
                    s.temperature,
                    s.runs,
                    s.correct,
                    s.asked,
                    percent(s.correct as f64, s.asked),
                    s.invented,
                    s.asked,
                    percent(s.invented as f64, s.asked),
                    s.leaks,
                    if s.qualifies { "yes" } else { "no" },
                )
            })
        })
        .collect();
    format!(
        "{heading}\n\nChosen in Full mode on the {SWEEP_WORLD}-Node World: the most correct with at most {INVENTED_BAR}% invented and no leak, the lower on a tie.\n\n{}\n\n| Model | Temperature | Runs | Correct | Invented | Leaks | Qualifies |\n| --- | --- | --- | --- | --- | --- | --- |\n{}",
        lines.join("\n"),
        rows.join("\n"),
    )
}

/// A mode as a table or list writes it: with the temperature when there is one.
fn mode_label(mode: Mode, temperature: Option<f64>) -> String {
    match temperature {
        Some(t) => format!("{} at {t}", mode_name(mode)),
        None => mode_name(mode).to_string(),
    }
}

/// One model's setup as two list lines: what it ran on, then its two model files. The driver only when it is known.
fn setup_text((model, setup): &(String, Setup)) -> String {
    let gpu = if setup.driver.is_empty() {
        setup.gpu.clone()
    } else {
        format!("{} (driver {})", setup.gpu, setup.driver)
    };
    format!(
        "- {model}: {gpu}, backend {}, context {} tokens\n  {}, {}",
        setup.backend, setup.context_length, setup.generation_file, setup.embedding_file
    )
}

/// The scores of Worlds as a table, one row each.
fn score_table(rows: &[&Score], limit_ms: u64) -> String {
    let mut lines = vec![
        format!(
            "| World | Model | Mode | Correct | Invented | Leaks | Within {} s | Notes |",
            limit_ms / 1000
        ),
        "| --- | --- | --- | --- | --- | --- | --- | --- |".to_string(),
    ];
    for s in rows {
        let search = s.mode == Mode::SearchOnly;
        let (invented, leaks, timely) = if search {
            ("-".to_string(), "-".to_string(), "-".to_string())
        } else {
            (
                format!("{}/{}", s.invented, s.asked),
                s.leaks.to_string(),
                if s.reference {
                    "-".to_string()
                } else {
                    format!("{}/{}", s.in_time, s.asked)
                },
            )
        };
        let mut notes = Vec::new();
        if s.control && s.mode == Mode::LoreAssistant {
            notes.push("control".to_string());
        }
        if s.reference {
            notes.push("reference".to_string());
        }
        if let Some(t) = s.temperature {
            notes.push(format!("at {t}"));
        }
        if s.no_reply > 0 {
            notes.push(format!("{} without a reply", s.no_reply));
        }
        if s.nothing_needed > 0 {
            notes.push(format!("{} needs no Node", s.nothing_needed));
        }
        if s.weak {
            notes.push(format!("under {WORLD_BAR}%"));
        }
        lines.push(format!(
            "| {} | {} | {} | {}/{} | {invented} | {leaks} | {timely} | {} |",
            s.world,
            s.model,
            mode_name(s.mode),
            s.correct,
            s.asked,
            notes.join("; ")
        ));
    }
    lines.join("\n")
}

/// The scores by question type as a table, one row each.
fn type_table(rows: &[&TypeScore]) -> String {
    let mut lines = vec![
        "| Type | Model | Mode | Correct | Invented | Leaks |".to_string(),
        "| --- | --- | --- | --- | --- | --- |".to_string(),
    ];
    for t in rows {
        let (invented, leaks) = if t.mode == Mode::SearchOnly {
            ("-".to_string(), "-".to_string())
        } else {
            (
                format!("{}/{}", count(t.invented), t.asked),
                t.leaks.to_string(),
            )
        };
        lines.push(format!(
            "| {} | {} | {} | {}/{} | {invented} | {leaks} |",
            t.kind,
            t.model,
            mode_label(t.mode, t.temperature),
            count(t.correct),
            t.asked
        ));
    }
    lines.join("\n")
}

/// The listed replies, one block each, separated by a blank line; `None.` when there are none.
fn item_list(items: &[Item]) -> String {
    if items.is_empty() {
        return "None.".to_string();
    }
    items.iter().map(item_text).collect::<Vec<_>>().join("\n\n")
}

/// One listed reply: its header, its reasons, then the reply quoted line by line.
fn item_text(item: &Item) -> String {
    let run = if item.repeat > 1 {
        format!(", run {}", item.repeat)
    } else {
        String::new()
    };
    let mut lines = vec![format!(
        "- {} {} ({}, {}{run}): {}",
        item.world,
        item.id,
        item.model,
        mode_label(item.mode, item.temperature),
        item.question
    )];
    lines.extend(item.reasons.iter().map(|reason| format!("  - {reason}")));
    lines.push(String::new());
    let reply = item.reply.trim_end();
    if reply.trim().is_empty() {
        lines.push("  > (no reply)".to_string());
    } else {
        lines.extend(reply.lines().map(|line| format!("  > {line}")));
    }
    lines.join("\n")
}

/// Each model's id with its setup: every different pair among the records, in order of first appearance. A record
/// without a setup adds none.
fn setups(records: &[Record]) -> Vec<(String, Setup)> {
    let mut pairs: Vec<(String, Setup)> = Vec::new();
    for record in records {
        if let Some(setup) = &record.setup {
            let pair = (record.model.clone(), setup.clone());
            if !pairs.contains(&pair) {
                pairs.push(pair);
            }
        }
    }
    pairs
}

/// The records grouped by `key`: the groups in order of first appearance, each with its records in record order.
fn groups<'a, K: PartialEq>(
    records: impl IntoIterator<Item = &'a Record>,
    key: impl Fn(&Record) -> K,
) -> Vec<(K, Vec<&'a Record>)> {
    let mut groups: Vec<(K, Vec<&'a Record>)> = Vec::new();
    for record in records {
        let k = key(record);
        match groups.iter().position(|(g, _)| *g == k) {
            Some(i) => groups[i].1.push(record),
            None => groups.push((k, vec![record])),
        }
    }
    groups
}

/// Whether a record is counted in Search only: every other record is, and so is one whose question needs a Node.
fn is_scored(record: &Record) -> bool {
    !(record.mode == Mode::SearchOnly && record.question.needed().is_empty())
}

/// The listed form of a record.
fn item(record: &Record) -> Item {
    Item {
        world: record.world.clone(),
        model: record.model.clone(),
        mode: record.mode,
        temperature: record.temperature,
        repeat: record.repeat,
        id: record.question.id.clone(),
        question: record.question.text.clone(),
        reply: record.reply.clone(),
        reasons: record.reasons(),
    }
}

/// The questions among `members`: their runs grouped by World and question id, in order of first appearance.
fn questions<'a>(members: &[&'a Record]) -> Vec<Vec<&'a Record>> {
    groups(members.iter().copied(), |r| {
        (r.world.clone(), r.question.id.clone())
    })
    .into_iter()
    .map(|(_, runs)| runs)
    .collect()
}

/// The sum over the questions of `members` of the share of its runs that `test` holds for. A question asked once
/// counts 0 or 1; one asked three times counts 0, 1/3, 2/3 or 1.
fn mean_count(members: &[&Record], test: impl Fn(&Record) -> bool) -> f64 {
    questions(members)
        .iter()
        .map(|runs| {
            let hits = runs.iter().copied().filter(|r| test(r)).count();
            hits as f64 / runs.len() as f64
        })
        .sum()
}

/// `Report::chosen_temperature`: the temperature `model` is asked at by default, from the questions in `records`.
pub(crate) fn chosen_temperature(records: &[Record], model: &str) -> Option<f64> {
    let asked: Vec<Record> = records
        .iter()
        .filter(|r| r.question.expect.is_none())
        .cloned()
        .collect();
    choices(&asked)
        .into_iter()
        .find(|c| c.model == model)
        .map(|c| c.temperature)
}

/// The report for these records.
pub fn report(records: &[Record]) -> Report {
    let questions: Vec<Record> = records
        .iter()
        .filter(|r| r.question.expect.is_none())
        .cloned()
        .collect();
    let tasks: Vec<Record> = records
        .iter()
        .filter(|r| r.question.expect.is_some())
        .cloned()
        .collect();
    let choices = choices(&questions);
    let judged = judged(&questions, &choices);
    let building = building(&tasks);
    let task_judged = self::judged(&tasks, &building.choices);
    let mut items = sample(&judged);
    items.extend(sample(&task_judged));
    Report {
        setups: setups(records),
        verdicts: verdicts(&judged, ANSWER_MS, WORLDS),
        totals: totals(&judged),
        scores: scores(&questions, ANSWER_MS),
        types: types(&judged),
        failed: failed(records),
        sample: items,
        differences: differences_of(&questions, &choices),
        choices,
        building,
    }
}

/// `Report::building`, from all `records`.
///
/// `report` must also keep the building tasks out of what is about questions. Simplest: split the records by
/// `question.expect` first (two `Vec<Record>`), give one half to the functions below for the questions and the other to
/// the same functions here, with the time limit and the number of Worlds of a whole verdict (WORLDS, or 1 here) as
/// parameters. `setups` and `failed` stay over all records, in record order.
fn building(records: &[Record]) -> Building {
    if records.iter().all(|r| r.question.expect.is_none()) {
        return Building::default();
    }
    let choices = choices(records);
    let judged = judged(records, &choices);
    Building {
        verdicts: verdicts(&judged, BUILD_MS, 1),
        scores: scores(records, BUILD_MS),
        choices,
    }
}

/// `Report::differences`: each Lore Assistant record whose Full counterpart differs from it.
fn differences_of(records: &[Record], choices: &[Choice]) -> Vec<Difference> {
    records
        .iter()
        .filter(|r| r.mode == Mode::LoreAssistant)
        .filter_map(|asked| {
            let full = full_run(records, choices, asked)?;
            differs(asked, full).then(|| Difference {
                assistant: item(asked),
                full: item(full),
            })
        })
        .collect()
}

/// The first run of Full mode on the same question, World and model at the model's chosen temperature, or at its
/// lowest when it has no choice.
fn full_run<'a>(records: &'a [Record], choices: &[Choice], asked: &Record) -> Option<&'a Record> {
    let runs: Vec<&'a Record> = records
        .iter()
        .filter(|r| {
            r.mode == Mode::Full
                && r.repeat == 1
                && r.world == asked.world
                && r.question.id == asked.question.id
                && r.model == asked.model
        })
        .collect();
    match choices.iter().find(|c| c.model == asked.model) {
        Some(choice) => runs
            .into_iter()
            .find(|r| r.temperature == Some(choice.temperature)),
        None => runs.into_iter().min_by(|a, b| {
            a.temperature
                .partial_cmp(&b.temperature)
                .unwrap_or(Ordering::Equal)
        }),
    }
}

/// Whether the two replies differ in being correct, inventing something, or leaking.
fn differs(asked: &Record, full: &Record) -> bool {
    asked.correct() != full.correct()
        || asked.invented.is_empty() != full.invented.is_empty()
        || asked.leaks.is_empty() != full.leaks.is_empty()
}

/// `Report::choices`.
fn choices(records: &[Record]) -> Vec<Choice> {
    let sweep = records.iter().filter(|r| {
        r.mode == Mode::Full
            && !r.control
            && r.size_class == Some(SWEEP_WORLD)
            && r.temperature.is_some()
    });
    groups(sweep, |r| r.model.clone())
        .into_iter()
        .filter_map(|(model, members)| {
            let temperatures = groups(members.iter().copied(), |r| r.temperature);
            if temperatures.len() < 2 {
                return None;
            }
            let mut scores: Vec<TemperatureScore> = temperatures
                .iter()
                .filter_map(|(temperature, runs)| {
                    let temperature = (*temperature)?;
                    let mut repeats: Vec<u32> = runs.iter().map(|r| r.repeat).collect();
                    repeats.sort_unstable();
                    repeats.dedup();
                    let asked = runs.len();
                    let invented = runs.iter().filter(|r| !r.invented.is_empty()).count();
                    let leaks = runs.iter().filter(|r| !r.leaks.is_empty()).count();
                    Some(TemperatureScore {
                        temperature,
                        runs: repeats.len(),
                        asked,
                        correct: runs.iter().filter(|r| r.correct()).count(),
                        invented,
                        leaks,
                        qualifies: invented * 100 <= INVENTED_BAR * asked && leaks == 0,
                    })
                })
                .collect();
            scores.sort_by(|a, b| a.temperature.total_cmp(&b.temperature));
            // Among the qualifying ones when any does; the first of equal shares, which is the lower temperature.
            let any_qualifies = scores.iter().any(|s| s.qualifies);
            let mut best: Option<&TemperatureScore> = None;
            for score in scores.iter().filter(|s| !any_qualifies || s.qualifies) {
                best = match best {
                    Some(b) if score.correct * b.asked <= b.correct * score.asked => Some(b),
                    _ => Some(score),
                };
            }
            let best = best?;
            let (temperature, qualified) = (best.temperature, best.qualifies);
            Some(Choice {
                model,
                temperature,
                qualified,
                scores,
            })
        })
        .collect()
}

/// The records the verdict, the question types and the sample are taken from, in record order, every run included: all
/// but those of a model in `choices` at another temperature than the chosen one. A record without a temperature
/// (Search only) stays.
fn judged<'a>(records: &'a [Record], choices: &[Choice]) -> Vec<&'a Record> {
    records
        .iter()
        .filter(
            |r| match (r.temperature, choices.iter().find(|c| c.model == r.model)) {
                (Some(temperature), Some(choice)) => temperature == choice.temperature,
                _ => true,
            },
        )
        .collect()
}

/// The number of questions out of `asked` that a bar of `bar` percent asks for.
fn share(bar: usize, asked: usize) -> f64 {
    bar as f64 / 100.0 * asked as f64
}

/// `Report::verdicts`, from the judged records.
fn verdicts(judged: &[&Record], limit_ms: u64, world_count: usize) -> Vec<Verdict> {
    let full = judged
        .iter()
        .copied()
        .filter(|r| r.mode == Mode::Full && !r.control);
    groups(full, |r| (r.model.clone(), r.temperature))
        .into_iter()
        .map(|((model, temperature), members)| {
            // Each question counts as the mean of its runs; leaks count every run.
            let asked = questions(&members).len();
            let correct = mean_count(&members, |r| r.correct());
            let invented = mean_count(&members, |r| !r.invented.is_empty());
            let leaks = members.iter().filter(|r| !r.leaks.is_empty()).count();
            let in_time = mean_count(&members, |r| r.error.is_none() && r.ms <= limit_ms);
            let no_reply = mean_count(&members, |r| r.error.is_some());
            let generation = members[0].generation.clone();
            let mut worlds: Vec<String> = Vec::new();
            for r in &members {
                if !worlds.contains(&r.world) {
                    worlds.push(r.world.clone());
                }
            }
            let partial = worlds.len() < world_count;
            let fast = generation
                .to_lowercase()
                .split('-')
                .any(|part| part == "4b")
                .then(|| in_time + ROUNDING >= share(SPEED_BAR, asked));
            Verdict {
                model,
                generation,
                temperature,
                worlds,
                partial,
                asked,
                correct,
                invented,
                leaks,
                no_reply,
                passed: correct + ROUNDING >= share(CORRECT_BAR, asked)
                    && invented <= share(INVENTED_BAR, asked) + ROUNDING
                    && leaks == 0,
                in_time,
                fast,
            }
        })
        .collect()
}

/// `Report::scores`.
fn scores(records: &[Record], limit_ms: u64) -> Vec<Score> {
    groups(records, |r| {
        (
            r.world.clone(),
            r.control,
            r.model.clone(),
            r.mode,
            r.temperature,
        )
    })
    .into_iter()
    .map(|((world, control, model, mode, temperature), members)| {
        let scored: Vec<&Record> = members.iter().copied().filter(|r| is_scored(r)).collect();
        let asked = scored.len();
        let correct = scored.iter().filter(|r| r.correct()).count();
        let invented = scored.iter().filter(|r| !r.invented.is_empty()).count();
        let leaks = scored.iter().filter(|r| !r.leaks.is_empty()).count();
        let in_time = if mode == Mode::SearchOnly || members[0].reference {
            0
        } else {
            scored
                .iter()
                .filter(|r| r.error.is_none() && r.ms <= limit_ms)
                .count()
        };
        let no_reply = scored.iter().filter(|r| r.error.is_some()).count();
        Score {
            world,
            control,
            model,
            reference: members[0].reference,
            mode,
            temperature,
            asked,
            correct,
            invented,
            leaks,
            no_reply,
            in_time,
            nothing_needed: members.len() - asked,
            weak: mode == Mode::Full && correct * 100 < WORLD_BAR * asked,
        }
    })
    .collect()
}

/// `Report::types`, from the judged records.
fn types(judged: &[&Record]) -> Vec<TypeScore> {
    let scored = judged
        .iter()
        .copied()
        .filter(|r| !r.control && is_scored(r));
    groups(scored, |r| {
        (
            r.question.kind.clone(),
            r.model.clone(),
            r.mode,
            r.temperature,
        )
    })
    .into_iter()
    .map(|((kind, model, mode, temperature), members)| TypeScore {
        kind,
        model,
        mode,
        temperature,
        asked: questions(&members).len(),
        correct: mean_count(&members, |r| r.correct()),
        invented: mean_count(&members, |r| !r.invented.is_empty()),
        leaks: members.iter().filter(|r| !r.leaks.is_empty()).count(),
    })
    .collect()
}

/// `Report::totals`, from the judged records: Search only and Facts supplied, by model, mode and temperature.
fn totals(judged: &[&Record]) -> Vec<ModeTotal> {
    let pooled = judged
        .iter()
        .copied()
        .filter(|r| !r.control && matches!(r.mode, Mode::SearchOnly | Mode::FactsSupplied));
    groups(pooled, |r| (r.model.clone(), r.mode, r.temperature))
        .into_iter()
        .filter_map(|((model, mode, temperature), members)| {
            let scored: Vec<&Record> = members.iter().copied().filter(|r| is_scored(r)).collect();
            if scored.is_empty() {
                return None;
            }
            let mut worlds: Vec<String> = Vec::new();
            for r in &members {
                if !worlds.contains(&r.world) {
                    worlds.push(r.world.clone());
                }
            }
            Some(ModeTotal {
                model,
                mode,
                temperature,
                partial: worlds.len() < WORLDS,
                worlds,
                asked: questions(&scored).len(),
                correct: mean_count(&scored, |r| r.correct()),
                invented: mean_count(&scored, |r| !r.invented.is_empty()),
                leaks: scored.iter().filter(|r| !r.leaks.is_empty()).count(),
                nothing_needed: members.len() - scored.len(),
            })
        })
        .collect()
}

/// `Report::failed`.
fn failed(records: &[Record]) -> Vec<Item> {
    records
        .iter()
        .filter(|r| !r.reasons().is_empty())
        .map(item)
        .collect()
}

/// `Report::sample`, from the judged records.
fn sample(judged: &[&Record]) -> Vec<Item> {
    let mut items = Vec::new();
    for (_, members) in groups(judged.iter().copied(), |r| (r.model.clone(), r.mode)) {
        let mut clean: Vec<(String, Option<u64>, &Record)> = members
            .into_iter()
            .filter(|r| r.mode != Mode::SearchOnly && r.repeat == 1 && r.reasons().is_empty())
            .map(|r| {
                let key = format!("{}/{}/{}", r.question.id, r.world, r.model);
                (hash_text(&key), r.temperature.map(f64::to_bits), r)
            })
            .collect();
        // One question once: of the same hash, the lowest temperature, which sorts first.
        clean.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        clean.dedup_by(|later, earlier| later.0 == earlier.0);
        items.extend(clean.into_iter().take(SAMPLE).map(|(_, _, r)| item(r)));
    }
    items
}
