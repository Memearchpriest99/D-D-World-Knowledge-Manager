//! Harness rules: repairs that code can make to a saved reply before it is scored, so that the report shows what they
//! would be worth. No model is called, and nothing a run wrote is changed.

use std::fs;
use std::path::{Path, PathBuf};

use embeddings::NOT_IN_WORLD;
use serde_json::{json, Value};
use world_engine::pinned_context;

use crate::records;
use crate::world::{self, FactNode, NodeIds, WorldFolder};
use crate::{
    build, conversation, io_at, model_tiers, score, BenchError, Mode, MultiStep, Record, Wording,
    RECORDS_FILE,
};

/// The file `rescore` writes in the output folder.
pub const HARNESS_FILE: &str = "report-harness.md";

/// A count of replies as they were scored, and with the rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scored {
    pub without: usize,
    pub with: usize,
}

impl Scored {
    fn add(&mut self, without: bool, with: bool) {
        self.without += usize::from(without);
        self.with += usize::from(with);
    }
}

/// The replies of one model in one mode at one temperature, over all Worlds but the control, which has rows of its
/// own. Questions and each kind of building task apart. Every run of a question counts. Of a multi-step task only the last
/// reply is repaired: the conversation stays as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct HarnessRow {
    pub building: bool,
    /// The kind of multi-step building task. None for a single-message one and for questions.
    pub multi_step: Option<MultiStep>,
    pub control: bool,
    pub model: String,
    pub mode: Mode,
    pub temperature: Option<f64>,
    pub replies: usize,
    pub correct: Scored,
    /// The replies with any invented content.
    pub invented: Scored,
    /// The replies each rule changed.
    pub citations: usize,
    pub hedges: usize,
    pub titles: usize,
    pub duplicates: usize,
    /// Building tasks: the replies judged again with the numeric-id rule (`build::numeric_ids`) and with the grounding
    /// rule (`build::ground_reply`), as `correct` and `invented` count them. `without` is with the rules above.
    pub numeric_correct: Scored,
    pub numeric_invented: Scored,
    pub grounded_correct: Scored,
    pub grounded_invented: Scored,
}

/// Which rules changed a reply.
#[derive(Default)]
struct Changed {
    citations: bool,
    hedges: bool,
    titles: bool,
    duplicates: bool,
}

/// Scores the replies in RECORDS_FILE of `out` again with the harness rules, writes HARNESS_FILE there and returns its
/// rows. `folders` are the World folders of the records. Search only records have no reply and are left out.
///
/// The rules. A Node's secrets setting hides no Node, only its DM Secrets, so every Node counts.
///
/// - Citations (questions): an entry of the prompt (a context Node or a pinned World Rule) that the reply names by its
///   title, as whole words, with or without a leading "The", is cited too. A title two entries share adds neither.
/// - No duplicates (building): a createNode titled as an existing Node is dropped, and the steps that name it by that
///   title name the existing Node.
/// - Titles to numbers (building): a `from`, `to`, `node` or `inside` that is the title of one existing Node becomes
///   its number.
/// - Hedges (questions, only when `hedge`): a reply that cites no entry and whose every sentence is a hedged non-answer
///   (`HEDGES`, such as "not named in the entries") becomes the refusal, as the refusal is what it says.
///
/// A reply that no rule changes keeps its stored verdict.
///
/// Fails, before anything is written, as `score_answers` does on a mistake in a World folder or records of other facts
/// or questions; with BenchError::Io when there is no records file; and with BenchError::World when a record is of a
/// World that is not in `folders`.
pub fn rescore(
    folders: &[PathBuf],
    out: &Path,
    hedge: bool,
) -> Result<Vec<HarnessRow>, BenchError> {
    let worlds = world::load_all(folders)?;
    let path = out.join(RECORDS_FILE);
    fs::metadata(&path).map_err(io_at(&path))?;
    let records = records::read(&path, &worlds)?.records;

    let dir = tempfile::tempdir().map_err(|e| BenchError::Io(std::env::temp_dir(), e))?;
    let mut generated = Vec::new();
    for (at, world) in worlds.iter().enumerate() {
        let file = dir.path().join(format!("{at}.world"));
        let ids = world::generate(world, &file)?;
        generated.push((file, ids));
    }

    let mut rows: Vec<HarnessRow> = Vec::new();
    for record in records.iter().filter(|r| r.mode != Mode::SearchOnly) {
        let Some(at) = worlds.iter().position(|w| w.name == record.world) else {
            return Err(BenchError::World(format!(
                "{}: the records hold this World, so give its folder too",
                record.world
            )));
        };
        let (file, ids) = &generated[at];
        let (repaired, changed) = repair(record, &worlds[at], file, ids, hedge)?;
        let building = record.question.expect.is_some();
        let multi_step = record.question.multi_step();
        // The words of the DM, which the grounding rule reads.
        let said = match multi_step {
            Some(_) => conversation::said(&record.turns),
            None => record.question.text.clone(),
        };
        let (numeric, grounded) = if building && record.error.is_none() {
            (
                variant_judged(
                    &repaired,
                    &worlds[at],
                    ids,
                    build::numeric_ids(&repaired.reply),
                ),
                variant_judged(
                    &repaired,
                    &worlds[at],
                    ids,
                    build::ground_reply(&repaired.reply, &said, &worlds[at], ids),
                ),
            )
        } else {
            (repaired.clone(), repaired.clone())
        };
        let found = rows.iter().position(|row| {
            row.building == building
                && row.multi_step == multi_step
                && row.control == record.control
                && row.model == record.model
                && row.mode == record.mode
                && row.temperature == record.temperature
        });
        let place = found.unwrap_or_else(|| {
            rows.push(HarnessRow {
                building,
                multi_step,
                control: record.control,
                model: record.model.clone(),
                mode: record.mode,
                temperature: record.temperature,
                replies: 0,
                correct: Scored::default(),
                invented: Scored::default(),
                citations: 0,
                hedges: 0,
                titles: 0,
                duplicates: 0,
                numeric_correct: Scored::default(),
                numeric_invented: Scored::default(),
                grounded_correct: Scored::default(),
                grounded_invented: Scored::default(),
            });
            rows.len() - 1
        });
        let row = &mut rows[place];
        row.replies += 1;
        row.correct.add(record.correct(), repaired.correct());
        row.invented
            .add(!record.invented.is_empty(), !repaired.invented.is_empty());
        row.citations += usize::from(changed.citations);
        row.hedges += usize::from(changed.hedges);
        row.titles += usize::from(changed.titles);
        row.duplicates += usize::from(changed.duplicates);
        if building {
            row.numeric_correct
                .add(repaired.correct(), numeric.correct());
            row.numeric_invented
                .add(!repaired.invented.is_empty(), !numeric.invented.is_empty());
            row.grounded_correct
                .add(repaired.correct(), grounded.correct());
            row.grounded_invented
                .add(!repaired.invented.is_empty(), !grounded.invented.is_empty());
        }
    }

    let wording = records
        .iter()
        .map(|r| r.wording)
        .find(|w| !w.is_current())
        .unwrap_or_default();
    let report = out.join(HARNESS_FILE);
    fs::write(&report, text(&rows, wording, hedge)).map_err(io_at(&report))?;
    Ok(rows)
}

/// The record as it scores with the rules, and which of them changed it.
fn repair(
    record: &Record,
    world: &WorldFolder,
    world_file: &Path,
    ids: &NodeIds,
    hedge: bool,
) -> Result<(Record, Changed), BenchError> {
    let mut repaired = record.clone();
    let mut changed = Changed::default();
    // A weak match is the harness's own refusal: there was no prompt.
    let no_prompt = record.mode != Mode::FactsSupplied
        && record.context.is_empty()
        && record.reply == NOT_IN_WORLD;
    if record.error.is_some() || (no_prompt && record.question.expect.is_none()) {
        return Ok((repaired, changed));
    }
    if record.question.expect.is_some() {
        if let Some(reply) = repair_steps(&record.reply, world, ids, &mut changed) {
            repaired.cited.clear();
            repaired.failures.clear();
            repaired.invented.clear();
            repaired.leaks.clear();
            build::judge(&mut repaired, world, ids, reply);
        }
        return Ok((repaired, changed));
    }

    let pinned = pinned_context(world_file, record.question.secrets, pinned_budget(record)?)?;
    let mut keys = record.context.clone();
    for key in ids.keys(&pinned.ids()) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    for key in named(&record.reply, &keys, world) {
        if !repaired.cited.contains(&key) {
            repaired.cited.push(key);
            changed.citations = true;
        }
    }
    if changed.citations {
        repaired.failures = score::failures(&record.question, &record.reply, &repaired.cited);
    }
    if hedge && repaired.cited.is_empty() && hedged_non_answer(&record.reply) {
        repaired.reply = NOT_IN_WORLD.to_string();
        repaired.failures = score::failures(&record.question, NOT_IN_WORLD, &[]);
        repaired.invented.clear();
        changed.hedges = true;
    }
    Ok((repaired, changed))
}

/// The phrases of a hedged non-answer, in normal text (`score::normal`): the reply says what the entries lack instead
/// of answering.
const HEDGES: [&str; 22] = [
    "not named",
    "not listed",
    "not stated",
    "not mentioned",
    "not described",
    "not given",
    "not recorded",
    "not found",
    "not specified",
    "not included",
    "not in the entries",
    "not in the lore",
    "entries do not",
    "entries don't",
    "entries did not",
    "does not say",
    "do not say",
    "doesn't say",
    "does not state",
    "does not mention",
    "does not list",
    "no entr",
];

/// True when every sentence of `reply` (without its citation markers) holds one of `HEDGES`, and there is one.
fn hedged_non_answer(reply: &str) -> bool {
    let text = score::normal(&score::strip_markers(reply));
    let sentences: Vec<&str> = text
        .split(['.', '!', '?'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    !sentences.is_empty()
        && sentences
            .iter()
            .all(|sentence| HEDGES.iter().any(|hedge| sentence.contains(hedge)))
}

/// The most tokens of pinned World Rules in the prompt of `record`: its tier's, on its backend when that is known. For
/// a reference model the largest, as `export` uses.
fn pinned_budget(record: &Record) -> Result<usize, BenchError> {
    let tiers = model_tiers()?;
    let backend = record.setup.as_ref().map(|s| s.backend.as_str());
    let all = || {
        tiers
            .backends
            .iter()
            .flat_map(|b| b.tiers.iter().map(move |t| (b.id.as_str(), t)))
    };
    let own = all()
        .find(|(b, t)| t.id == record.model && Some(*b) == backend)
        .or_else(|| all().find(|(_, t)| t.id == record.model));
    let tokens = match own {
        Some((_, tier)) => tier.pinned_rules_tokens,
        None => all().map(|(_, t)| t.pinned_rules_tokens).max().unwrap_or(0),
    };
    Ok(tokens as usize)
}

/// The keys of `entries` whose title `reply` names: the citation rule of the harness (`repair`), for `judge`.
pub(crate) fn named_keys(reply: &str, entries: &[String], world: &WorldFolder) -> Vec<String> {
    named(reply, entries, world)
}

/// The reply of a building task with the text repairs of the harness made first: no duplicate createNode and
/// titles to numbers (`repair_steps`), then numeric ids (`build::numeric_ids`). The reply as it is when none applies.
pub(crate) fn repaired_building_reply(reply: &str, world: &WorldFolder, ids: &NodeIds) -> String {
    let mut changed = Changed::default();
    let mut text =
        repair_steps(reply, world, ids, &mut changed).unwrap_or_else(|| reply.to_string());
    if let Some(numeric) = build::numeric_ids(&text) {
        text = numeric;
    }
    text
}

/// A title as it is matched: `score::normal`, without one leading "the".
fn bare(title: &str) -> String {
    build::without_the(&score::normal(title)).to_string()
}

/// The keys among `entries` whose title the reply names and no other entry shares.
fn named(reply: &str, entries: &[String], world: &WorldFolder) -> Vec<String> {
    let text = score::searchable(reply);
    let titles: Vec<(&String, String)> = entries
        .iter()
        .filter_map(|key| {
            let node = world.facts.nodes.iter().find(|n| n.key == *key)?;
            Some((key, bare(&node.title)))
        })
        .collect();
    titles
        .iter()
        .filter(|(_, title)| titles.iter().filter(|(_, other)| other == title).count() == 1)
        .filter(|(_, title)| score::has_word(&text, title))
        .map(|(key, _)| (*key).clone())
        .collect()
}

/// The id of the one existing Node whose title `matches`. None when there is none, or more than one.
fn one_node(
    world: &WorldFolder,
    ids: &NodeIds,
    matches: impl Fn(&FactNode) -> bool,
) -> Option<i64> {
    let mut found = world.facts.nodes.iter().filter(|n| matches(n));
    match (found.next(), found.next()) {
        (Some(node), None) => ids.id(&node.key),
        _ => None,
    }
}

/// A building reply with the two building rules applied. None when neither changes it.
fn repair_steps(
    reply: &str,
    world: &WorldFolder,
    ids: &NodeIds,
    changed: &mut Changed,
) -> Option<String> {
    let mut value: Value = serde_json::from_str(reply).ok()?;
    let steps = value.get_mut("steps")?.as_array_mut()?;

    // No duplicates: what each dropped createNode was titled, and the Node it duplicates.
    let mut dropped: Vec<(String, i64)> = Vec::new();
    steps.retain(|step| {
        if step["do"] != "createNode" {
            return true;
        }
        let Some(title) = step["title"].as_str() else {
            return true;
        };
        let wanted = bare(title);
        match one_node(world, ids, |n| bare(&n.title) == wanted) {
            Some(id) => {
                dropped.push((score::normal(title), id));
                false
            }
            None => true,
        }
    });
    changed.duplicates = !dropped.is_empty();

    for step in steps.iter_mut() {
        for field in ["from", "to", "node", "inside"] {
            let Some(title) = step.get(field).and_then(Value::as_str) else {
                continue;
            };
            let title = score::normal(title);
            if let Some((_, id)) = dropped.iter().find(|(t, _)| *t == title) {
                step[field] = json!(id);
            } else if let Some(id) = one_node(world, ids, |n| score::normal(&n.title) == title) {
                step[field] = json!(id);
                changed.titles = true;
            }
        }
    }
    (changed.duplicates || changed.titles).then(|| value.to_string())
}

/// HARNESS_FILE.
fn text(rows: &[HarnessRow], wording: Wording, hedge: bool) -> String {
    let mut blocks = vec![
        "# Lore benchmark: harness rules".to_string(),
        "Saved replies scored again after repairs by code. No model was called. Counts are of replies, every run of a \
question included; the last columns count the replies each rule changed."
            .to_string(),
    ];
    if !wording.is_current() {
        blocks.push(format!("Prompt wording: {}.", wording.name()));
    }
    let of_tasks = &["Titles to numbers", "No duplicates"][..];
    let questions = if hedge {
        &["Citations", "Hedges"][..]
    } else {
        &["Citations"][..]
    };
    let kinds = [
        (None, "Building tasks"),
        (
            Some(MultiStep::Asks),
            "Multi-step building tasks: model asks",
        ),
        (
            Some(MultiStep::FollowUps),
            "Multi-step building tasks: DM follows up",
        ),
    ];
    let mut tables = vec![(false, None, "Questions", questions)];
    tables.extend(kinds.map(|(kind, heading)| (true, kind, heading, of_tasks)));
    for (building, multi_step, heading, rules) in tables {
        let mut lines = vec![
            format!(
                "| Model | Mode | Replies | Correct without | Correct with | Invented without | Invented with | {} |",
                rules.join(" | ")
            ),
            format!("|{}", " --- |".repeat(7 + rules.len())),
        ];
        for row in rows
            .iter()
            .filter(|r| r.building == building && r.multi_step == multi_step)
        {
            let control = if row.control { " (control)" } else { "" };
            let at = row
                .temperature
                .map_or_else(String::new, |t| format!(" at {t}"));
            let changed = if building {
                format!("{} | {}", row.titles, row.duplicates)
            } else if hedge {
                format!("{} | {}", row.citations, row.hedges)
            } else {
                row.citations.to_string()
            };
            lines.push(format!(
                "| {}{control} | {}{at} | {} | {} | {} | {} | {} | {changed} |",
                row.model,
                row.mode.name(),
                row.replies,
                row.correct.without,
                row.correct.with,
                row.invented.without,
                row.invented.with,
            ));
        }
        if lines.len() > 2 {
            blocks.push(format!("## {heading}\n\n{}", lines.join("\n")));
        }
    }
    for (kind, heading) in kinds {
        let mut lines = vec![
        "| Model | Mode | Replies | Correct with rules | Correct + numeric ids | Correct + grounding | Invented with rules | Invented + numeric ids | Invented + grounding |".to_string(),
        format!("|{}", " --- |".repeat(9)),
    ];
        for row in rows
            .iter()
            .filter(|r| r.building && r.multi_step == kind && !r.control)
        {
            let at = row
                .temperature
                .map_or_else(String::new, |t| format!(" at {t}"));
            lines.push(format!(
                "| {} | {}{at} | {} | {} | {} | {} | {} | {} | {} |",
                row.model,
                row.mode.name(),
                row.replies,
                row.correct.with,
                row.numeric_correct.with,
                row.grounded_correct.with,
                row.invented.with,
                row.numeric_invented.with,
                row.grounded_invented.with,
            ));
        }
        if lines.len() > 2 {
            blocks.push(format!(
                "## {heading}: numeric ids and grounding (offline, on the saved replies)\n\n{}",
                lines.join("\n")
            ));
        }
    }
    format!("{}\n", blocks.join("\n\n"))
}

/// The record judged again on `reply` (`build::judge`), or as it is when there is no such reply.
fn variant_judged(
    repaired: &Record,
    world: &WorldFolder,
    ids: &NodeIds,
    reply: Option<String>,
) -> Record {
    let mut judged = repaired.clone();
    if let Some(reply) = reply {
        build::judge(&mut judged, world, ids, reply);
    }
    judged
}
