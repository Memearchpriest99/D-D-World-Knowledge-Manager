//! `rescore`: saved replies scored again with the harness rules, over the fake backend.
use crate::common::{backend, tiers};
use std::fs;
use std::path::PathBuf;

use inference::{Ai, AiState, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    parse_args, rescore, run, BenchError, Command, HarnessRow, Mode, Models, RunPlan, Scored,
    DEFAULT_OUT, HARNESS_FILE, RECORDS_FILE, REPORT_FILE,
};

/// Ids are the places in the list, from 1. Two Nodes share a title, and one is a World Rule.
fn facts() -> Value {
    json!({ "name": "Case", "nodes": [
        { "key": "vare", "title": "Vare", "hook": "A city." },
        { "key": "ilse", "title": "Queen Ilse", "hook": "A ruler." },
        { "key": "guild", "title": "The Salt Guild", "hook": "Traders." },
        { "key": "tam", "title": "Tam Oake", "hook": "A pilot." },
        { "key": "mill_north", "title": "Mill", "hook": "North." },
        { "key": "mill_south", "title": "The Mill", "hook": "South." },
        { "key": "law", "title": "The Tide Law", "labels": ["World Rules"], "hook": "No sailing." }
    ] })
}

fn question(id: &str, cite: &str) -> Value {
    json!({ "id": id, "type": "direct", "question": "Who rules Vare?", "facts": [["Vare"]],
            "cite": [cite], "needs": ["vare", "ilse", "guild", "mill_north", "mill_south"] })
}

/// A task that wants an Edge from Tam Oake to the Salt Guild.
fn task(id: &str) -> Value {
    json!({ "id": id, "type": "building", "question": "Tam Oake joins the Salt Guild.",
            "needs": ["tam", "guild"],
            "expect": { "actions": [{ "do": "addEdge", "source": "tam", "target": "guild" }] } })
}

fn add_edge(from: Value, to: Value) -> Value {
    json!({ "do": "addEdge", "from": from, "predicate": "serves", "to": to, "trueNow": true,
            "unconfirmed": false, "validFrom": null, "validTo": null })
}

fn built(steps: Value) -> String {
    json!({ "found": [], "reply": "Done.", "steps": steps }).to_string()
}

struct Rig {
    dir: TempDir,
}

impl Rig {
    fn folder(&self) -> PathBuf {
        self.dir.path().join("case")
    }

    fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    fn write_facts(&self, facts: &Value) {
        fs::create_dir_all(self.folder()).unwrap();
        fs::write(self.folder().join("facts.json"), facts.to_string()).unwrap();
    }

    fn rescore(&self) -> Result<Vec<HarnessRow>, BenchError> {
        rescore(&[self.folder()], &self.out(), false)
    }
}

/// A rig whose output folder holds a run of these questions, answered with these replies in order.
fn ran(questions: Value, replies: &[String], modes: &[Mode]) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let fake = backend();
    let settings = dir.path().join("ai-settings.json");
    let ai = Ai::new(fake.clone(), tiers(), settings.clone());
    assert_eq!(ai.start().state, AiState::Ready);
    let rig = Rig { dir };
    rig.write_facts(&facts());
    fs::write(rig.folder().join("questions.json"), questions.to_string()).unwrap();
    for reply in replies {
        fake.push_reply(Scripted::Reply(reply.clone()));
    }
    let models = Models {
        backends: vec![fake],
        tiers: tiers(),
        settings_file: settings,
        lock_file: rig.dir.path().join("run.lock"),
    };
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into()],
        modes: modes.to_vec(),
        ..RunPlan::default()
    };
    run(&models, &[rig.folder()], &plan, &rig.out()).unwrap();
    rig
}

fn only_row(questions: Value, replies: &[String]) -> HarnessRow {
    let mut rows = ran(questions, replies, &[Mode::FactsSupplied])
        .rescore()
        .unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows.remove(0)
}

fn scored(without: usize, with: usize) -> Scored {
    Scored { without, with }
}

#[test]
fn an_entry_named_by_its_title_is_cited() {
    let cases = [
        // (cite, reply, correct with the rules)
        ("ilse", "Queen Ilse rules Vare.", 1),
        // Without the leading "The".
        ("guild", "The salt guild of Vare: Salt Guild.", 1),
        ("guild", "Salt Guild, Vare.", 1),
        // A pinned World Rule is in the prompt too.
        ("law", "Vare keeps the Tide Law.", 1),
        // Two entries share the title, so neither is added.
        ("mill_north", "The Mill at Vare.", 0),
        // Not a whole word.
        ("ilse", "Vare has Queen Ilses.", 0),
    ];
    for (cite, reply, correct) in cases {
        let row = only_row(json!([question("q1", cite)]), &[reply.to_string()]);
        assert_eq!(row.correct, scored(0, correct), "{reply}");
        assert_eq!((row.replies, row.titles, row.duplicates), (1, 0, 0));
    }
}

#[test]
fn the_models_own_citations_are_kept() {
    let row = only_row(json!([question("q1", "ilse")]), &["Vare [2].".to_string()]);
    assert_eq!(row.correct, scored(1, 1));
}

#[test]
fn a_title_in_a_step_becomes_the_nodes_number() {
    let reply = built(json!([add_edge(
        json!("Tam Oake"),
        json!("The Salt Guild")
    )]));
    let row = only_row(json!([task("b1")]), &[reply]);
    assert!(row.building);
    assert_eq!(row.correct, scored(0, 1));
    assert_eq!(row.invented, scored(1, 0));
    assert_eq!((row.citations, row.titles, row.duplicates), (0, 1, 0));
}

#[test]
fn a_duplicate_is_dropped_and_its_references_go_to_the_existing_node() {
    let create = json!({ "do": "createNode", "hook": "Traders.", "inside": null,
                         "labels": [], "title": "Salt Guild" });
    let reply = built(json!([create, add_edge(json!(4), json!("Salt Guild"))]));
    let row = only_row(json!([task("b1")]), &[reply]);
    assert_eq!(row.correct, scored(0, 1));
    assert_eq!(row.invented, scored(1, 0));
    assert_eq!((row.citations, row.titles, row.duplicates), (0, 0, 1));
}

#[test]
fn rescore_writes_its_own_report_and_leaves_the_run_as_it_is() {
    let rig = ran(
        json!([question("q1", "ilse")]),
        &["Queen Ilse rules Vare.".to_string()],
        &[Mode::SearchOnly, Mode::FactsSupplied],
    );
    let read = |name: &str| fs::read_to_string(rig.out().join(name)).unwrap();
    let before = (read(RECORDS_FILE), read(REPORT_FILE));
    let rows = rig.rescore().unwrap();
    // Search only has no reply to repair.
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].mode, Mode::FactsSupplied);
    assert_eq!((read(RECORDS_FILE), read(REPORT_FILE)), before);
    let report = read(HARNESS_FILE);
    assert!(
        report.contains("| large | Facts supplied at 0 | 1 | 0 | 1 |"),
        "{report}"
    );
    // The same line as in the run's report: these scores are of the new question set too.
    assert!(
        report.contains("\n\nQuestion set: every question is asked with secrets on"),
        "{report}"
    );
    let warning = "A question once asked with secrets off is now asked with them on, so one meant to have no answer \
                   may have one in a secret.\n\n";
    assert!(report.contains(warning), "{report}");
}

#[test]
fn rescore_refuses_records_of_other_facts() {
    let rig = ran(
        json!([question("q1", "ilse")]),
        &["Vare.".to_string()],
        &[Mode::FactsSupplied],
    );
    let mut changed = facts();
    changed["nodes"][0]["hook"] = json!("A town.");
    rig.write_facts(&changed);
    assert!(matches!(rig.rescore(), Err(BenchError::World(_))));
    assert!(!rig.out().join(HARNESS_FILE).exists());
}

#[test]
fn rescore_takes_world_folders_and_an_output_folder() {
    let parse = |line: &str| {
        let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        parse_args(&args)
    };
    let expected = Command::Rescore {
        folders: vec!["a".into(), "b".into()],
        out: DEFAULT_OUT.into(),
        hedge: false,
    };
    assert_eq!(parse("rescore a b"), Ok(expected));
    assert!(parse("rescore a --models large").is_err());
}
