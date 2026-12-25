//! The report. It is computed from the records alone, so it can be rebuilt without the GPU or the World.
//!
//! The pass bar is ADR 0033's. A score exactly on it passes: counts are compared with it in whole numbers
//! (`correct * 100 >= 80 * asked`), and sums of means with an allowance for rounding (`Verdict`).

use diagnostics::hash_text;

use crate::{conversation, Mode, MultiStep, Record, Setup, Wording};
use std::cmp::Ordering;

mod text;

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
    /// The replies complete within ANSWER_MS (for a multi-step building task every one of them, within BUILD_MS). A failed one never is. 0 for a reference model, whose time is not known.
    pub in_time: usize,
    /// Search only: the questions that need no Node (`Question::needed` is empty). They always pass, which says
    /// nothing about retrieval, so they are in no other count. 0 in the other modes.
    pub nothing_needed: usize,
    /// Full only: less than WORLD_BAR of the replies are correct. The control is flagged like any World.
    pub weak: bool,
    /// Multi-step building tasks only: the questions the model asked in all the conversations.
    pub questions: Option<Asked>,
}

/// The questions a model asked the scripted DM.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub questions: usize,
    /// Those the script had no answer to ("No preference."), to be checked by hand (ADR 0033).
    pub unanswered: usize,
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

/// The building tasks of one kind (`Question::expect`, `Question::multi_step`), judged on their own (ADR 0033). Empty
/// when none was asked.
///
/// The types are those of the questions, with the same rules over the building tasks' records alone, but for two things:
/// `in_time` and `fast` are about BUILD_MS in place of ANSWER_MS, and a verdict is never `partial`, as only the 300-Node
/// World has single-message tasks and the multi-step ones have two Worlds.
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
    /// The wording of the records, which one output folder shares: `Current` unless one has another.
    pub wording: Wording,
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
    /// First the questions, then each kind of building task by the same rules: up to SAMPLE more per model and mode, at
    /// the temperature in its `Building::choices`.
    pub sample: Vec<Item>,
    /// The questions on which the Lore Assistant and Full mode differ in at least one of: whether the reply is correct
    /// (`Record::correct`), whether it invents anything, whether it leaks. Different wording alone is no difference.
    ///
    /// One per Lore Assistant record, in record order, the control included. Its Full record is the one of the same
    /// World, question id and model, the first run (`Record::repeat` 1) at the model's chosen temperature, or without
    /// a choice at the lowest one. Without such a record there is nothing to compare, and no entry.
    pub differences: Vec<Difference>,
    /// The single-message building tasks.
    pub building: Building,
    /// The multi-step ones in which the model may ask (`MultiStep::Asks`).
    pub asks: Building,
    /// The multi-step ones in which the DM follows up (`MultiStep::FollowUps`).
    pub follow_ups: Building,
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

/// Whether the reply is complete within `limit_ms`: for a multi-step building task, every turn's.
fn in_time(record: &Record, limit_ms: u64) -> bool {
    let fits = if record.turns.is_empty() {
        record.ms <= limit_ms
    } else {
        record.turns.iter().all(|turn| turn.ms <= limit_ms)
    };
    record.error.is_none() && fits
}

/// The listed form of a record. The reply of a multi-step building task is the whole conversation.
fn item(record: &Record) -> Item {
    Item {
        world: record.world.clone(),
        model: record.model.clone(),
        mode: record.mode,
        temperature: record.temperature,
        repeat: record.repeat,
        id: record.question.id.clone(),
        question: record.question.text.clone(),
        reply: if record.turns.is_empty() {
            record.reply.clone()
        } else {
            conversation::listing(&record.turns)
        },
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
    let tasks = |kind: Option<MultiStep>| -> Vec<Record> {
        records
            .iter()
            .filter(|r| r.question.expect.is_some() && r.question.multi_step() == kind)
            .cloned()
            .collect()
    };
    let choices = choices(&questions);
    let judged = judged(&questions, &choices);
    let mut items = sample(&judged);
    let mut of_kind = |kind: Option<MultiStep>| -> Building {
        let tasks = tasks(kind);
        let building = building(&tasks);
        items.extend(sample(&self::judged(&tasks, &building.choices)));
        building
    };
    let building = of_kind(None);
    let asks = of_kind(Some(MultiStep::Asks));
    let follow_ups = of_kind(Some(MultiStep::FollowUps));
    Report {
        wording: records
            .iter()
            .map(|r| r.wording)
            .find(|w| !w.is_current())
            .unwrap_or_default(),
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
        asks,
        follow_ups,
    }
}

/// `Report::building`, `asks` or `follow_ups`, from the `records` of its kind.
///
/// `report` keeps the building tasks out of what is about questions. The same functions serve both halves, with the
/// time limit and the number of Worlds of a whole verdict (WORLDS, or 1 here) as parameters. `setups` and `failed`
/// stay over all records, in record order.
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
            let in_time = mean_count(&members, |r| in_time(r, limit_ms));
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
        let timely = if mode == Mode::SearchOnly || members[0].reference {
            0
        } else {
            scored.iter().filter(|r| in_time(r, limit_ms)).count()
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
            in_time: timely,
            nothing_needed: members.len() - asked,
            weak: mode == Mode::Full && correct * 100 < WORLD_BAR * asked,
            questions: questions_asked(&members),
        }
    })
    .collect()
}

/// `Score::questions` of records of one kind.
fn questions_asked(members: &[&Record]) -> Option<Asked> {
    members.first()?.question.multi_step()?;
    let mut asked = Asked::default();
    for record in members {
        let (questions, unanswered) = conversation::asked(&record.question, &record.turns);
        asked.questions += questions;
        asked.unanswered += unanswered;
    }
    Some(asked)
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
