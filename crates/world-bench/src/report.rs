//! The report. It is computed from the records alone, so it can be rebuilt without the GPU or the World.
//!
//! The pass bar is ADR 0033's. Every comparison with it is made in whole numbers (`correct * 100 >= 80 * asked`), so
//! that a score exactly on the bar is judged right.

use diagnostics::hash_text;

use crate::{Mode, Record, Setup};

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
    /// The replies that failed or timed out (`Record::error`). They are in `asked`, and not correct.
    pub no_reply: usize,
    /// The replies complete within ANSWER_MS. A failed one never is.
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
    /// As in `Score`.
    pub no_reply: usize,
    /// The replies complete within ANSWER_MS, a weak match's refusal included. A failed one never is.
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
    /// Each model's id with what it ran on: every different pair among the records, in order of first appearance. A
    /// record without a setup adds none.
    pub setups: Vec<(String, Setup)>,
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
/// The Setup section only when there is a setup; ` (driver <version>)` only when the version is known. With failed
/// replies, a verdict's first line ends in ` No reply: <n>.` and a World's Notes hold `<n> without a reply`, first.
/// `, partial (<n> of 3 Worlds)` only when partial. Without a verdict, the list is the line `No verdict: no reply in
/// Full mode.` The Control section only when a score is the control's. A Search only row has `-` for Invented, Leaks
/// and Within 15 s. Notes is empty when there is nothing to note. Each line of a reply is quoted on its own
/// (`  > `), and a blank reply is `  > (no reply)`. An empty Failed or Passed section says `None.`
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (control, world): (Vec<&Score>, Vec<&Score>) =
            self.scores.iter().partition(|s| s.control);
        let verdict = if self.verdicts.is_empty() {
            "No verdict: no reply in Full mode.".to_string()
        } else {
            self.verdicts
                .iter()
                .map(verdict_text)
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
        if !self.setups.is_empty() {
            let lines: Vec<String> = self.setups.iter().map(setup_text).collect();
            blocks.push(format!("## Setup\n\n{}", lines.join("\n")));
        }
        blocks.push(format!("## Scores by World\n\n{}", score_table(&world)));
        if !control.is_empty() {
            blocks.push(format!("## Control\n\n{}", score_table(&control)));
        }
        blocks.push(format!(
            "## Scores by question type\n\n{}",
            type_table(&self.types)
        ));
        blocks.push(format!("## Failed\n\n{}", item_list(&self.failed)));
        blocks.push(format!(
            "## Passed, to check by hand\n\n{}",
            item_list(&self.sample)
        ));
        writeln!(f, "{}", blocks.join("\n\n"))
    }
}

/// The name of a mode as the report writes it.
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::SearchOnly => "Search only",
        Mode::FactsSupplied => "Facts supplied",
        Mode::Full => "Full",
    }
}

/// `part` as a percentage to one decimal place, `0.0` when `whole` is 0.
fn percent(part: usize, whole: usize) -> String {
    if whole == 0 {
        return "0.0".to_string();
    }
    format!("{:.1}", part as f64 * 100.0 / whole as f64)
}

/// One verdict as two list lines: the verdict and the correct, invented and leak counts, then the speed.
fn verdict_text(v: &Verdict) -> String {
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
    let no_reply = if v.no_reply > 0 {
        format!(" No reply: {}.", v.no_reply)
    } else {
        String::new()
    };
    format!(
        "- {} ({}): {outcome}{partial}. Correct {}/{} ({}%), invented {}/{} ({}%), leaks {}.{no_reply}\n  Within {} s: {}/{} ({}%), speed {speed}.",
        v.model,
        v.generation,
        v.correct,
        v.asked,
        percent(v.correct, v.asked),
        v.invented,
        v.asked,
        percent(v.invented, v.asked),
        v.leaks,
        ANSWER_MS / 1000,
        v.in_time,
        v.asked,
        percent(v.in_time, v.asked),
    )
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
fn score_table(rows: &[&Score]) -> String {
    let mut lines = vec![
        format!(
            "| World | Model | Mode | Correct | Invented | Leaks | Within {} s | Notes |",
            ANSWER_MS / 1000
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
                format!("{}/{}", s.in_time, s.asked),
            )
        };
        let mut notes = Vec::new();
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
fn type_table(rows: &[TypeScore]) -> String {
    let mut lines = vec![
        "| Type | Model | Mode | Correct | Invented | Leaks |".to_string(),
        "| --- | --- | --- | --- | --- | --- |".to_string(),
    ];
    for t in rows {
        let (invented, leaks) = if t.mode == Mode::SearchOnly {
            ("-".to_string(), "-".to_string())
        } else {
            (format!("{}/{}", t.invented, t.asked), t.leaks.to_string())
        };
        lines.push(format!(
            "| {} | {} | {} | {}/{} | {invented} | {leaks} |",
            t.kind,
            t.model,
            mode_name(t.mode),
            t.correct,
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
    let mut lines = vec![format!(
        "- {} {} ({}, {}): {}",
        item.world,
        item.id,
        item.model,
        mode_name(item.mode),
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
        id: record.question.id.clone(),
        question: record.question.text.clone(),
        reply: record.reply.clone(),
        reasons: record.reasons(),
    }
}

/// The report for these records.
pub fn report(records: &[Record]) -> Report {
    Report {
        setups: setups(records),
        verdicts: verdicts(records),
        scores: scores(records),
        types: types(records),
        failed: failed(records),
        sample: sample(records),
    }
}

/// `Report::verdicts`.
fn verdicts(records: &[Record]) -> Vec<Verdict> {
    let full = records
        .iter()
        .filter(|r| r.mode == Mode::Full && !r.control);
    groups(full, |r| r.model.clone())
        .into_iter()
        .map(|(model, members)| {
            let asked = members.len();
            let correct = members.iter().filter(|r| r.correct()).count();
            let invented = members.iter().filter(|r| !r.invented.is_empty()).count();
            let leaks = members.iter().filter(|r| !r.leaks.is_empty()).count();
            let in_time = members
                .iter()
                .filter(|r| r.error.is_none() && r.ms <= ANSWER_MS)
                .count();
            let no_reply = members.iter().filter(|r| r.error.is_some()).count();
            let generation = members[0].generation.clone();
            let mut worlds: Vec<String> = Vec::new();
            for r in &members {
                if !worlds.contains(&r.world) {
                    worlds.push(r.world.clone());
                }
            }
            let partial = worlds.len() < WORLDS;
            let fast = generation
                .to_lowercase()
                .split('-')
                .any(|part| part == "4b")
                .then(|| in_time * 100 >= SPEED_BAR * asked);
            Verdict {
                model,
                generation,
                worlds,
                partial,
                asked,
                correct,
                invented,
                leaks,
                no_reply,
                passed: correct * 100 >= CORRECT_BAR * asked
                    && invented * 100 <= INVENTED_BAR * asked
                    && leaks == 0,
                in_time,
                fast,
            }
        })
        .collect()
}

/// `Report::scores`.
fn scores(records: &[Record]) -> Vec<Score> {
    groups(records, |r| {
        (r.world.clone(), r.control, r.model.clone(), r.mode)
    })
    .into_iter()
    .map(|((world, control, model, mode), members)| {
        let scored: Vec<&Record> = members.iter().copied().filter(|r| is_scored(r)).collect();
        let asked = scored.len();
        let correct = scored.iter().filter(|r| r.correct()).count();
        let invented = scored.iter().filter(|r| !r.invented.is_empty()).count();
        let leaks = scored.iter().filter(|r| !r.leaks.is_empty()).count();
        let in_time = if mode == Mode::SearchOnly {
            0
        } else {
            scored
                .iter()
                .filter(|r| r.error.is_none() && r.ms <= ANSWER_MS)
                .count()
        };
        let no_reply = scored.iter().filter(|r| r.error.is_some()).count();
        Score {
            world,
            control,
            model,
            mode,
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

/// `Report::types`.
fn types(records: &[Record]) -> Vec<TypeScore> {
    let scored = records.iter().filter(|r| !r.control && is_scored(r));
    groups(scored, |r| {
        (r.question.kind.clone(), r.model.clone(), r.mode)
    })
    .into_iter()
    .map(|((kind, model, mode), members)| TypeScore {
        kind,
        model,
        mode,
        asked: members.len(),
        correct: members.iter().filter(|r| r.correct()).count(),
        invented: members.iter().filter(|r| !r.invented.is_empty()).count(),
        leaks: members.iter().filter(|r| !r.leaks.is_empty()).count(),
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

/// `Report::sample`.
fn sample(records: &[Record]) -> Vec<Item> {
    let mut items = Vec::new();
    for (_, members) in groups(records, |r| (r.model.clone(), r.mode)) {
        let mut clean: Vec<(String, &Record)> = members
            .into_iter()
            .filter(|r| r.mode != Mode::SearchOnly && r.reasons().is_empty())
            .map(|r| {
                let key = format!("{}/{}/{}", r.question.id, r.world, r.model);
                (hash_text(&key), r)
            })
            .collect();
        clean.sort_by_key(|(hash, _)| hash.clone());
        items.extend(clean.into_iter().take(SAMPLE).map(|(_, r)| item(r)));
    }
    items
}
