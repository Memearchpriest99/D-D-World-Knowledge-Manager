//! The secrets setting is gone (ADR 0034): a question of type `secret` marked `"secrets": false` tested "secrets off", so
//! it is never asked. Any other question with that mark is asked with secrets on. What is skipped is counted, and records and reports say when they are of the question set from before that.
use crate::common::{backend, tiers, tiny, who_rules};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use embeddings::ASSISTANT_KIND;
use inference::FakeBackend;
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    export, judge_lines, read_records, report, rescore, run, score_answers, sweep, write_requests,
    Answering, BenchError, Contexts, Mode, Models, Record, RunOutput, RunPlan, BENCH_KIND,
    BUILD_KIND, HARNESS_FILE, RECORDS_FILE, REPORT_FILE,
};

/// What every report of the new question set says, whatever was skipped.
const NEW_SET: &str = "Question set: every question is asked with secrets on (ADR 0034). The question set changed, so \
                       do not compare these scores with a report without this line. A question once asked with secrets off is now \
                       asked with them on, so one meant to have no answer may have one in a secret.";
/// What a report says instead when any of its records is from before the change.
const OLD_SET: &str =
    "Warning: the question set changed. Some of these records are from before that, when secrets \
                       could be off, so do not compare these scores with a newer report.";

struct Rig {
    dir: TempDir,
    fake: Arc<FakeBackend>,
}

fn rig() -> Rig {
    Rig {
        dir: tempfile::tempdir().unwrap(),
        fake: backend(),
    }
}

/// Facts supplied, by the large tier.
fn plan() -> RunPlan {
    RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into()],
        modes: vec![Mode::FactsSupplied],
        ..RunPlan::default()
    }
}

impl Rig {
    fn models(&self) -> Models {
        Models {
            backends: vec![self.fake.clone()],
            tiers: tiers(),
            settings_file: self.dir.path().join("ai-settings.json"),
            lock_file: self.dir.path().join("run.lock"),
        }
    }

    fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    /// The World folder `name`: the fixture's facts, as a 300-Node World, and these questions.
    fn folder(&self, name: &str, questions: &Value) -> PathBuf {
        let folder = self.dir.path().join(name);
        fs::create_dir_all(&folder).unwrap();
        let text = fs::read_to_string(tiny().join("facts.json")).unwrap();
        let mut facts: Value = serde_json::from_str(&text).unwrap();
        facts["sizeClass"] = json!(300);
        fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
        fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
        folder
    }

    fn run(&self, folders: &[PathBuf], plan: &RunPlan) -> RunOutput {
        run(&self.models(), folders, plan, &self.out()).unwrap()
    }

    fn report_file(&self) -> String {
        fs::read_to_string(self.out().join(REPORT_FILE)).unwrap()
    }
}

fn question(id: &str) -> Value {
    let mut question = who_rules();
    question["id"] = json!(id);
    question
}

fn marked(mut question: Value, secrets: bool) -> Value {
    question["secrets"] = json!(secrets);
    question
}

fn task(id: &str) -> Value {
    json!({ "id": id, "type": "building", "question": "Change the coast.", "needs": ["vare"],
            "expect": { "actions": [{ "do": "editNode", "node": "vare" }] } })
}

/// A question of type `secret`.
fn secret(id: &str) -> Value {
    json!({ "id": id, "type": "secret", "question": "What lies beneath the palace in Vare?",
            "facts": [["drowned bell"]], "cite": ["ilse"] })
}

/// Each type and mark. Skipped are `c4` and `c6` alone: of type `secret`, and marked as asked with secrets off.
fn mixed() -> Value {
    json!([
        question("c1"),
        marked(question("c2"), false),
        marked(secret("c3"), true),
        marked(secret("c4"), false),
        secret("c5"),
        marked(secret("c6"), false),
        marked(task("b1"), false),
    ])
}

fn ids(records: &[Record]) -> Vec<&str> {
    records.iter().map(|r| r.question.id.as_str()).collect()
}

/// A passed record of a World, as a run writes it, with `skipped` as given. None is a record from before the change.
fn record(world: &str, skipped: Option<usize>) -> Record {
    let mut record = json!({
        "world": world, "control": false, "model": "large", "generation": "qwen3.5-4b", "mode": "full",
        "question": question("c1"), "context": ["ilse"], "reply": "Queen Ilse [1].", "cited": ["ilse"],
        "failures": [], "ms": 1000
    });
    if let Some(count) = skipped {
        record["skipped"] = json!(count);
    }
    serde_json::from_value(record).unwrap()
}

/// Turns the records file in `out` into one from before the change: no record has `skipped`.
fn make_old(out: &Path) -> String {
    let path = out.join(RECORDS_FILE);
    let mut text = String::new();
    for line in fs::read_to_string(&path).unwrap().lines() {
        let mut record: Value = serde_json::from_str(line).unwrap();
        let removed = record.as_object_mut().unwrap().remove("skipped");
        assert!(removed.is_some(), "a new record says how many were skipped");
        text.push_str(&format!("{record}\n"));
    }
    fs::write(&path, &text).unwrap();
    text
}

// Skipping.

#[test]
fn only_a_secret_question_marked_secrets_off_is_not_asked_in_any_mode() {
    let rig = rig();
    let folder = rig.folder("case", &mixed());
    let modes = [
        Mode::SearchOnly,
        Mode::FactsSupplied,
        Mode::Full,
        Mode::LoreAssistant,
    ];
    let plan = RunPlan {
        modes: modes.to_vec(),
        ..plan()
    };
    let output = rig.run(&[folder], &plan);
    for mode in modes {
        let of_mode: Vec<Record> = output
            .records
            .iter()
            .filter(|r| r.mode == mode && r.question.expect.is_none())
            .cloned()
            .collect();
        assert_eq!(ids(&of_mode), ["c1", "c2", "c3", "c5"], "{mode:?}");
    }
    assert!(output
        .records
        .iter()
        .all(|r| !["c4", "c6"].contains(&r.question.id.as_str())));
    assert!(output.records.iter().any(|r| r.question.id == "b1"));
    assert!(output.records.iter().all(|r| r.skipped == Some(2)));
}

#[test]
fn a_run_counts_what_it_skipped_in_its_records_and_its_report() {
    let rig = rig();
    let folders = [
        rig.folder("case", &mixed()),
        rig.folder("plain", &json!([question("c1")])),
    ];
    let output = rig.run(&folders, &plan());
    assert_eq!(
        output.report.skipped,
        [("case".to_string(), 2), ("plain".to_string(), 0)]
    );
    assert!(!output.report.old_question_set);
    let text = rig.report_file();
    let block = format!(
        "# Lore benchmark\n\n{NEW_SET}\n\n\
         Skipped 2 secret questions marked as asked with secrets off: case 2.\n\n## Verdict\n"
    );
    assert!(text.starts_with(&block), "{text}");
    // Kept in the file, a zero included, so that the report can be made again from the records.
    let saved = read_records(&rig.out().join(RECORDS_FILE)).unwrap();
    assert_eq!(saved, output.records);
    assert_eq!(saved.last().unwrap().skipped, Some(0));
}

#[test]
fn a_world_whose_questions_are_all_skipped_is_still_counted() {
    let rig = rig();
    let off = json!([marked(secret("c1"), false), marked(secret("c2"), false)]);
    let folders = [
        rig.folder("case", &json!([question("c1")])),
        rig.folder("off", &off),
    ];
    let output = rig.run(&folders, &plan());
    assert_eq!(ids(&output.records), ["c1"]);
    assert_eq!(
        output.report.skipped,
        [("case".to_string(), 0), ("off".to_string(), 2)]
    );
    let line = "Skipped 2 secret questions marked as asked with secrets off: off 2.";
    assert!(rig.report_file().contains(line), "{}", rig.report_file());

    // Alone, it needs no model at all.
    let rig = self::rig();
    let folder = rig.folder("off", &off);
    let output = rig.run(&[folder], &plan());
    assert!(output.records.is_empty() && rig.fake.loads().is_empty());
    assert_eq!(output.report.skipped, [("off".to_string(), 2)]);
}

#[test]
fn the_sweep_skips_too() {
    let rig = rig();
    let folder = rig.folder("case", &mixed());
    let output = sweep(
        &rig.models(),
        &folder,
        &["large".to_string()],
        Duration::from_secs(120),
        &rig.out(),
    )
    .unwrap();
    // Two modes, seven runs each: one at temperature 0 and three at each of 0.3 and 0.6.
    assert_eq!(output.records.len(), 5 * 2 * 7);
    assert_eq!(output.report.skipped, [("case".to_string(), 2)]);
}

#[test]
fn a_skipped_question_has_no_reference_prompt_and_needs_no_answer() {
    let rig = rig();
    let folders = [rig.folder("case", &mixed())];
    let prompts = export(&folders, &rig.out()).unwrap();
    let named: Vec<&str> = prompts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(named, ["case/c1", "case/c2", "case/c3", "case/c5"]);

    let answers = rig.dir.path().join("answers.json");
    let replies = json!({ "model": "claude-sonnet",
        "answers": { "case/c1": "Queen Ilse [3].", "case/c2": "Queen Ilse [3].",
                     "case/c3": "A drowned bell [3].", "case/c5": "A drowned bell [3]." } });
    fs::write(&answers, replies.to_string()).unwrap();
    let lock = rig.dir.path().join("run.lock");
    let output = score_answers(&folders, &answers, &rig.out(), &lock).unwrap();
    assert_eq!(ids(&output.records), ["c1", "c2", "c3", "c5"]);
    assert_eq!(output.report.skipped, [("case".to_string(), 2)]);
}

#[test]
fn a_skipped_question_has_no_request_line_and_cannot_be_judged() {
    let rig = rig();
    let folders = [rig.folder("case", &mixed())];
    let file = rig.dir.path().join("requests.jsonl");
    write_requests(
        &folders,
        &file,
        &Contexts::default(),
        &[],
        Answering::default(),
    )
    .unwrap();
    let written: Vec<Value> = fs::read_to_string(&file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let named: Vec<&str> = written.iter().map(|l| l["id"].as_str().unwrap()).collect();
    assert_eq!(named, ["c1", "c2", "c3", "c5", "b1"]);

    let input = json!({ "world": "case", "id": "c4", "reply": "A drowned bell [3]." });
    let mut output = Vec::new();
    judge_lines(
        &folders,
        false,
        format!("{input}\n").as_bytes(),
        &mut output,
    )
    .unwrap();
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("has no question c4"), "{output}");
}

// Every request has secrets on.

#[test]
fn each_question_that_is_asked_has_the_secrets_in_its_prompt() {
    for question in [
        secret("c1"),
        marked(secret("c1"), true),
        question("c1"),
        marked(question("c1"), false),
    ] {
        let rig = rig();
        let folder = rig.folder("case", &json!([question]));
        rig.run(&[folder], &plan());
        let sent: Vec<_> = rig
            .fake
            .requests()
            .into_iter()
            .filter(|r| r.kind == BENCH_KIND)
            .collect();
        assert_eq!(sent.len(), 1, "{question}");
        let (system, user) = (&sent[0].messages[0].content, &sent[0].messages[1].content);
        assert!(user.contains("A drowned bell lies"), "{question}: {user}");
        assert!(system.contains("kept in a ledger"), "{question}: {system}");
    }
}

#[test]
fn every_request_has_the_secrets_of_the_world_rules_and_the_eras() {
    let rig = rig();
    let folder = rig.folder("case", &mixed());
    let plan = RunPlan {
        modes: vec![Mode::FactsSupplied, Mode::Full, Mode::LoreAssistant],
        ..plan()
    };
    rig.run(&[folder], &plan);
    let requests: Vec<_> = rig
        .fake
        .requests()
        .into_iter()
        .filter(|r| [BENCH_KIND, BUILD_KIND, ASSISTANT_KIND].contains(&r.kind.as_str()))
        .collect();
    for kind in [BENCH_KIND, BUILD_KIND] {
        assert!(requests.iter().any(|r| r.kind == kind), "no {kind}");
    }
    for request in &requests {
        let system = &request.messages[0].content;
        for secret in [
            "The lost names are kept in a ledger",
            "The tide took the true king",
        ] {
            assert!(
                system.contains(secret),
                "{}: no {secret:?} in\n{system}",
                request.kind
            );
        }
    }
}

// The report's text.

#[test]
fn the_text_counts_the_skipped_questions_per_world() {
    let cases = [
        (
            vec![("one", 0), ("two", 0)],
            "Skipped 0 secret questions marked as asked with secrets off.",
        ),
        (
            vec![("one", 1), ("two", 0)],
            "Skipped 1 secret question marked as asked with secrets off: one 1.",
        ),
        (
            vec![("one", 3), ("two", 0), ("three", 1)],
            "Skipped 4 secret questions marked as asked with secrets off: one 3, three 1.",
        ),
    ];
    for (worlds, line) in cases {
        let records: Vec<Record> = worlds.iter().map(|(w, n)| record(w, Some(*n))).collect();
        let report = report(&records);
        let expected: Vec<(String, usize)> =
            worlds.iter().map(|(w, n)| (w.to_string(), *n)).collect();
        assert_eq!(report.skipped, expected);
        let text = report.to_string();
        let block = format!("# Lore benchmark\n\n{NEW_SET}\n\n{line}\n\n## Verdict\n");
        assert!(text.starts_with(&block), "{text}");
    }
}

#[test]
fn a_world_is_counted_once_as_its_last_record_says() {
    // Questions were added to `one` between two runs.
    let records = [
        record("one", Some(1)),
        record("two", Some(2)),
        record("one", Some(4)),
    ];
    assert_eq!(
        report(&records).skipped,
        [("one".to_string(), 4), ("two".to_string(), 2)]
    );
}

// The question set changed.

#[test]
fn a_report_of_old_records_warns_that_the_question_set_changed() {
    // One old record among new ones is enough.
    for records in [
        vec![record("one", None)],
        vec![record("one", Some(2)), record("two", None)],
    ] {
        let report = report(&records);
        assert!(report.old_question_set);
        let text = report.to_string();
        let block = format!("# Lore benchmark\n\n{OLD_SET}\n\n## Verdict\n");
        assert!(text.starts_with(&block), "{text}");
        assert!(!text.contains("Question set:"), "{text}");
        assert!(!text.contains("Skipped "), "{text}");
    }
    assert!(!report(&[]).old_question_set);
}

#[test]
fn an_old_record_with_a_leak_and_a_secrets_setting_is_still_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(RECORDS_FILE);
    let mut old = serde_json::to_value(record("one", None)).unwrap();
    old["leaks"] = json!(["DM Secret: ledger"]);
    old["question"]["secrets"] = json!(false);
    fs::write(&path, format!("{old}\n")).unwrap();
    let records = read_records(&path).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].skipped, None);
    // The leak is no reason any more.
    assert!(records[0].reasons().is_empty());
}

#[test]
fn a_run_does_not_continue_old_records() {
    let rig = rig();
    let folders = [rig.folder("case", &mixed())];
    rig.run(&folders, &plan());
    // The same records continue as they are.
    let requests = rig.fake.requests().len();
    rig.run(&folders, &plan());
    assert_eq!(rig.fake.requests().len(), requests);

    let before = make_old(&rig.out());
    let loads = rig.fake.loads().len();
    // Also when the records are of a World that is not in this run.
    for folders in [folders, [rig.folder("other", &mixed())]] {
        let error = run(&rig.models(), &folders, &plan(), &rig.out()).unwrap_err();
        assert!(matches!(error, BenchError::World(_)), "{error:?}");
        let text = error.to_string();
        for part in ["question set", "another output folder"] {
            assert!(text.contains(part), "no {part:?} in {text}");
        }
    }
    let after = fs::read_to_string(rig.out().join(RECORDS_FILE)).unwrap();
    assert_eq!(after, before);
    assert_eq!(rig.fake.loads().len(), loads, "no model was loaded");
}

#[test]
fn old_records_are_not_scored_again_with_the_harness_rules() {
    let rig = rig();
    let folders = [rig.folder("case", &mixed())];
    rig.run(&folders, &plan());
    make_old(&rig.out());
    let error = rescore(&folders, &rig.out(), false).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    assert!(error.to_string().contains("question set"), "{error}");
    assert!(!rig.out().join(HARNESS_FILE).exists());
}

// The Worlds in the repository. The held-out ones are never read by a test.

fn world_file(world: &str, file: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/worlds")
        .join(world)
        .join(file);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn verrin_reach_skips_nothing_and_its_control_asks_the_same_questions() {
    let questions = world_file("verrin-reach", "questions.json");
    let questions = questions.as_array().unwrap();
    assert!(questions
        .iter()
        .all(|q| q["type"] != "secret" || q["secrets"] != json!(false)));
    let without_tasks: Vec<Value> = questions
        .iter()
        .filter(|q| q.get("expect").is_none())
        .cloned()
        .collect();
    assert_eq!(without_tasks.len(), 39);
    assert_eq!(
        world_file("verrin-reach-control", "questions.json"),
        json!(without_tasks)
    );
}
