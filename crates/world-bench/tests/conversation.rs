//! Multi-step building tasks (ADR 0033) through the crate's public operations, over the fake backend and the tiny
//! fixture World. How `check` treats them is in `check.rs`.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use inference::{Ai, AiState, FakeBackend, GenerateRequest, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    read_records, report, rescore, run, Aid, Mode, Models, MultiStep, Record, RunOutput, RunPlan,
    BUILD_KIND, HARNESS_FILE, RECORDS_FILE,
};
use world_engine::{parse_model_tiers, ModelTiers};

const MIB: u64 = 1024 * 1024;
/// The sentence that only these tasks have in their instructions.
const SENTENCE: &str = "\"steps\" is the whole list of changes the DM wants so far";

fn tiny_facts() -> Value {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny");
    serde_json::from_str(&fs::read_to_string(folder.join("facts.json")).unwrap()).unwrap()
}

/// The id a fixture Node gets: Nodes are created in the facts file's order in a new World.
fn id(key: &str) -> i64 {
    let facts = tiny_facts();
    let nodes = facts["nodes"].as_array().unwrap();
    let at = nodes.iter().position(|n| n["key"] == key);
    at.unwrap_or_else(|| panic!("no fixture Node {key}")) as i64 + 1
}

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

struct Rig {
    dir: TempDir,
    fake: Arc<FakeBackend>,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let gpu = FakeBackend::gpu(1, "Test GPU", 7899 * MIB, 7131 * MIB, false);
    let fake = Arc::new(FakeBackend::new(vec![gpu]));
    // The first load of a tier asks the model a self-test, which would take a scripted reply. The settings file
    // remembers that it was done.
    let ai = Ai::new(fake.clone(), tiers(), dir.path().join("ai-settings.json"));
    assert_eq!(ai.start().state, AiState::Ready);
    Rig { dir, fake }
}

fn plan(modes: &[Mode]) -> RunPlan {
    RunPlan {
        models: vec!["large".into()],
        modes: modes.to_vec(),
        ..RunPlan::default()
    }
}

impl Rig {
    fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("case")
    }

    /// Runs these questions about the fixture World, with these replies in order.
    fn run(&self, questions: &Value, plan: &RunPlan, replies: &[String]) -> RunOutput {
        fs::create_dir_all(self.folder()).unwrap();
        fs::write(self.folder().join("facts.json"), tiny_facts().to_string()).unwrap();
        fs::write(self.folder().join("questions.json"), questions.to_string()).unwrap();
        for reply in replies {
            self.fake.push_reply(Scripted::Reply(reply.clone()));
        }
        let models = Models {
            backends: vec![self.fake.clone()],
            tiers: tiers(),
            settings_file: self.dir.path().join("ai-settings.json"),
            lock_file: self.dir.path().join("run.lock"),
        };
        run(&models, &[self.folder()], plan, &self.out()).unwrap()
    }

    /// The record of one task in Facts supplied.
    fn one(&self, task: Value, replies: &[String]) -> Record {
        let plan = plan(&[Mode::FactsSupplied]);
        let mut records = self.run(&json!([task]), &plan, replies).records;
        assert_eq!(records.len(), 1);
        records.remove(0)
    }

    fn sent(&self) -> Vec<GenerateRequest> {
        let requests = self.fake.requests().into_iter();
        requests.filter(|r| r.kind == BUILD_KIND).collect()
    }
}

/// The request leaves out where the smith lives and how he looks.
fn asks() -> Value {
    json!({ "id": "a1", "type": "building-asks", "question": "Add a smith who is in the Salt Guild.",
            "needs": ["vare", "salt_guild", "harrow"],
            "dmKnows": [
                { "answer": "He lives in Vare.", "about": ["where", "live"], "values": [["Vare"]] },
                { "answer": "He is a giant.", "about": ["look", "looks"], "values": [["giant"]] }],
            "expect": { "actions": [
                { "do": "createNode", "key": "smith", "labels": ["Person"], "inside": "vare" },
                { "do": "addEdge", "source": "smith", "target": "salt_guild" }] } })
}

/// The DM adds a second change and then corrects the first.
fn follow_ups() -> Value {
    json!({ "id": "f1", "type": "building-follow-ups", "question": "Mirren now serves Harrow.",
            "needs": ["mirren", "harrow", "vare", "lantern"],
            "followUps": ["The Lantern has left Vare.", "No, Mirren serves Vare."],
            "expect": { "actions": [
                { "do": "addEdge", "source": "mirren", "target": "vare" },
                { "do": "endEdge", "source": "lantern", "target": "vare" }] } })
}

/// A single-message task.
fn single() -> Value {
    json!({ "id": "b1", "type": "building", "question": "Mirren now serves Harrow.",
            "needs": ["mirren", "harrow"],
            "expect": { "actions": [{ "do": "addEdge", "source": "mirren", "target": "harrow" }] } })
}

fn reply(steps: Value) -> String {
    json!({ "found": [], "reply": "Done.", "steps": steps }).to_string()
}

fn ask(question: &str) -> String {
    reply(
        json!([{ "do": "ask", "question": question, "suggestions": ["One", "Two"], "top": null }]),
    )
}

fn serves(from: &str, to: &str) -> Value {
    json!({ "do": "addEdge", "from": id(from), "predicate": "serves", "to": id(to), "trueNow": true,
            "unconfirmed": false, "validFrom": null, "validTo": null })
}

fn leaves() -> Value {
    json!({ "do": "endEdge", "from": id("lantern"), "predicate": "moored at", "to": id("vare"), "validTo": null })
}

/// The smith the DM wants, in this place and with this hook.
fn smith(inside: Option<&str>, hook: &str) -> String {
    reply(json!([
        { "do": "createNode", "hook": hook, "inside": inside.map(id), "labels": ["Person"], "title": "Orrin" },
        { "do": "addEdge", "from": "Orrin", "predicate": "member of", "to": id("salt_guild"), "trueNow": true,
          "unconfirmed": false, "validFrom": null, "validTo": null }]))
}

fn assert_clean(record: &Record) {
    assert_eq!(record.reasons(), Vec::<String>::new());
    assert!(record.correct());
}

/// What the DM said, in order.
fn dm(record: &Record) -> Vec<&str> {
    record.turns.iter().map(|t| t.dm.as_str()).collect()
}

/// The user message of a request from `Request: ` on.
fn request_text(request: &GenerateRequest) -> &str {
    let user = &request.messages[1].content;
    &user[user.find("Request: ").unwrap()..]
}

// The model asks.

#[test]
fn a_model_that_asks_is_answered_and_its_last_reply_is_scored() {
    let rig = rig();
    let replies = [
        ask("Where does he live?"),
        smith(Some("vare"), "A new smith."),
    ];
    let record = rig.one(asks(), &replies);
    assert_clean(&record);
    assert_eq!(record.reply, replies[1]);
    assert_eq!(
        dm(&record),
        ["Add a smith who is in the Salt Guild.", "He lives in Vare."]
    );
    assert_eq!(record.turns[0].reply, replies[0]);
    assert_eq!(
        record.turns[0].question.as_deref(),
        Some("Where does he live?")
    );
    assert_eq!(record.turns[1].reply, replies[1]);
    assert_eq!(record.turns[1].question, None);

    let sent = rig.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        request_text(&sent[0]),
        "Request: Add a smith who is in the Salt Guild."
    );
    assert_eq!(
        request_text(&sent[1]),
        format!(
            "Request: Add a smith who is in the Salt Guild.\n\nYou: {}\n\nDM: He lives in Vare.",
            replies[0]
        )
    );
    assert!(sent
        .iter()
        .all(|r| r.messages[0].content.contains(SENTENCE)));

    // The turns are in the file too.
    let saved = read_records(&rig.out().join(RECORDS_FILE)).unwrap();
    assert_eq!(saved, [record]);
}

#[test]
fn a_question_gets_every_answer_it_is_about_by_whole_words_or_no_preference() {
    for (question, answer) in [
        (
            "WHERE is he, and what does he look like?",
            "He lives in Vare. He is a giant.",
        ),
        ("How should he look?", "He is a giant."),
        ("What is his name?", "No preference."),
        // "live" is no whole word here.
        ("Does he keep livestock?", "No preference."),
    ] {
        let replies = [ask(question), smith(None, "A new smith.")];
        let record = rig().one(asks(), &replies);
        assert_eq!(dm(&record)[1..], [answer], "{question}");
    }
}

#[test]
fn three_questions_are_answered_and_a_fourth_ends_the_task_as_a_failure() {
    let mut replies = vec![ask("What is his name?"); 3];
    replies[1] = ask("Where does he live?");
    replies.push(smith(Some("vare"), "A new smith."));
    let record = rig().one(asks(), &replies);
    assert_clean(&record);
    assert_eq!(record.turns.len(), 4);

    let rig = rig();
    replies[3] = ask("How old is he?");
    replies.push(smith(Some("vare"), "Never asked for."));
    let record = rig.one(asks(), &replies);
    assert_eq!(rig.sent().len(), 4);
    assert_eq!(record.failures, ["asked more than 3 questions"]);
    assert_eq!(record.invented, Vec::<String>::new());
    assert_eq!(record.error, None);
}

#[test]
fn a_value_the_dm_never_told_is_invented_even_when_it_is_right() {
    // By the number of a Node, and in a text.
    let record = rig().one(asks(), &[smith(Some("vare"), "A giant of a smith.")]);
    assert!(record.correct());
    assert_eq!(
        record.invented,
        ["not told: Vare", "not told: giant"].map(String::from)
    );
    assert_eq!(record.turns.len(), 1);

    // Told, so not invented.
    let replies = [
        ask("Where does he live and how does he look?"),
        smith(Some("vare"), "A giant of a smith."),
    ];
    assert_clean(&rig().one(asks(), &replies));

    // Another place than the one the script holds is only wrong.
    let record = rig().one(asks(), &[smith(Some("harrow"), "A smith.")]);
    assert!(!record.correct());
    let not_told = record.invented.iter().any(|l| l.starts_with("not told"));
    assert!(!not_told, "{:?}", record.invented);
}

// The DM follows up.

#[test]
fn a_dm_who_follows_up_is_scored_on_the_last_reply_alone() {
    let rig = rig();
    let replies = [
        // A mistake that is dropped later costs nothing.
        reply(json!([serves("tam", "vare")])),
        // A question stops nothing: the DM says the next thing.
        ask("Where did it go?"),
        reply(json!([serves("mirren", "vare"), leaves()])),
    ];
    let record = rig.one(follow_ups(), &replies);
    assert_clean(&record);
    assert_eq!(
        dm(&record),
        [
            "Mirren now serves Harrow.",
            "The Lantern has left Vare.",
            "No, Mirren serves Vare."
        ]
    );
    let sent = rig.sent();
    assert_eq!(sent.len(), 3);
    assert_eq!(
        request_text(&sent[2]),
        format!(
            "Request: Mirren now serves Harrow.\n\nYou: {}\n\nDM: The Lantern has left Vare.\n\nYou: {}\n\n\
             DM: No, Mirren serves Vare.",
            replies[0], replies[1]
        )
    );
}

#[test]
fn a_last_reply_that_gives_only_the_latest_change_lacks_the_others() {
    let replies = [
        reply(json!([serves("mirren", "harrow")])),
        reply(json!([leaves()])),
        reply(json!([serves("mirren", "vare")])),
    ];
    let record = rig().one(follow_ups(), &replies);
    assert_eq!(record.failures, ["missing: endEdge lantern -> vare"]);
}

#[test]
fn full_mode_searches_for_all_the_dm_said() {
    let rig = rig();
    let mut task = follow_ups();
    task["question"] = json!("Zyx.");
    // The words of Tam Oake's own entry, so that the search finds him.
    task["followUps"] = json!(["Tam Oake, a one-eyed pilot.", "A one-eyed pilot."]);
    let replies = vec![reply(json!([])); 3];
    rig.run(&json!([task]), &plan(&[Mode::Full]), &replies);
    let found: Vec<bool> = rig
        .sent()
        .iter()
        .map(|r| r.messages[1].content.contains("] Tam Oake (Person)"))
        .collect();
    assert_eq!(found, [false, true, true]);
}

#[test]
fn a_turn_that_fails_ends_the_task_and_keeps_its_turns() {
    let rig = rig();
    let first = reply(json!([serves("mirren", "harrow")]));
    rig.fake.push_reply(Scripted::Reply(first.clone()));
    rig.fake.push_reply(Scripted::Crash);
    let record = rig.one(follow_ups(), &[]);
    assert!(record.error.is_some() && !record.correct());
    assert!(record.failures.is_empty() && record.invented.is_empty());
    assert_eq!(record.turns.len(), 2);
    assert_eq!(record.turns[0].reply, first);
    assert_eq!(record.turns[1].reply, "");
}

// The aids.

#[test]
fn the_aids_read_the_whole_conversation_each_turn() {
    let rig = rig();
    let aided = RunPlan {
        aids: vec![Aid::Names, Aid::Ground],
        ..plan(&[Mode::FactsSupplied])
    };
    let replies = [
        // Nothing the DM said yet refers to the Lantern, so that step is dropped.
        reply(json!([serves("mirren", "harrow"), leaves()])),
        reply(json!([serves("mirren", "harrow"), leaves()])),
        reply(json!([serves("mirren", "vare"), leaves()])),
    ];
    let output = rig.run(&json!([follow_ups()]), &aided, &replies);
    let record = &output.records[0];
    assert_clean(record);
    assert_eq!(record.aids, aided.aids);
    let steps = |at: usize| -> usize {
        let reply: Value = serde_json::from_str(&record.turns[at].reply).unwrap();
        reply["steps"].as_array().unwrap().len()
    };
    assert_eq!([steps(0), steps(1), steps(2)], [1, 2, 2]);
    let lantern = format!("[{}] The Lantern;", id("lantern"));
    let hinted: Vec<bool> = rig
        .sent()
        .iter()
        .map(|r| {
            let user = &r.messages[1].content;
            let at = user.find("Named in the request").unwrap();
            // The hint ends with "The Lantern." or goes on after it.
            let hint = user[at..].split("\n\n").next().unwrap();
            hint.replace("The Lantern.", "The Lantern;")
                .contains(&lantern)
        })
        .collect();
    assert_eq!(hinted, [false, true, true]);
}

/// The plan with `Aid::RunningList` alone.
fn running_plan() -> RunPlan {
    RunPlan {
        aids: vec![Aid::RunningList],
        ..plan(&[Mode::FactsSupplied])
    }
}

/// A reply under `Aid::RunningList` from the second message on: the steps to add and the numbers to remove.
fn edit(adds: Value, remove: &[u64]) -> String {
    json!({ "found": [], "reply": "Done.", "steps": adds, "remove": remove }).to_string()
}

/// The steps of a reply as they are scored.
fn steps_of(record_reply: &str) -> Vec<Value> {
    let value: Value = serde_json::from_str(record_reply).unwrap();
    value["steps"].as_array().unwrap().clone()
}

#[test]
fn running_list_holds_the_changes_and_each_later_reply_adds_to_or_removes_from_them() {
    let rig = rig();
    let output = rig.run(
        &json!([follow_ups()]),
        &running_plan(),
        &[
            reply(json!([serves("mirren", "harrow")])),
            edit(json!([leaves()]), &[]),
            // Changing one change is removing it (by its number) and adding its replacement.
            edit(json!([serves("mirren", "vare")]), &[1]),
        ],
    );
    let record = &output.records[0];
    assert_clean(record);
    assert_eq!(
        steps_of(&record.turns[2].reply),
        [leaves(), serves("mirren", "vare")]
    );
    let sent = rig.sent();
    assert!(!request_text(&sent[0]).contains("Changes so far"));
    assert!(sent[0].json_schema.as_ref().unwrap()["properties"]
        .get("remove")
        .is_none());
    let shown = format!(
        "Changes so far, numbered:\n1. {}\n2. {}",
        serves("mirren", "harrow"),
        leaves()
    );
    assert!(request_text(&sent[2]).contains(&shown));
    assert_eq!(
        sent[2].json_schema.as_ref().unwrap()["properties"]["remove"]["items"]["enum"],
        json!([1, 2])
    );
}

#[test]
fn without_the_aid_no_list_is_shown_and_no_remove_is_asked() {
    let rig = rig();
    rig.one(
        follow_ups(),
        &[
            reply(json!([serves("mirren", "harrow")])),
            reply(json!([leaves()])),
            reply(json!([serves("mirren", "vare"), leaves()])),
        ],
    );
    for request in rig.sent() {
        assert!(!request_text(&request).contains("Changes so far"));
        assert!(request.json_schema.as_ref().unwrap()["properties"]
            .get("remove")
            .is_none());
    }
}

#[test]
fn running_list_keeps_one_of_an_identical_readd_and_ground_drops_only_the_new_step() {
    let rig = rig();
    let plan = RunPlan {
        aids: vec![Aid::RunningList, Aid::Ground],
        ..plan(&[Mode::FactsSupplied])
    };
    let output = rig.run(
        &json!([follow_ups()]),
        &plan,
        &[
            // The Lantern is not named until the second message, so Ground drops this step from the first reply.
            reply(json!([serves("mirren", "harrow"), leaves()])),
            // The first change is restated, which keeps one copy; the Lantern step is now grounded.
            edit(json!([serves("mirren", "harrow"), leaves()]), &[]),
            edit(json!([]), &[]),
        ],
    );
    let record = &output.records[0];
    let counts: Vec<usize> = record
        .turns
        .iter()
        .map(|turn| steps_of(&turn.reply).len())
        .collect();
    assert_eq!(counts, [1, 2, 2]);
    assert_eq!(
        steps_of(&record.turns[2].reply),
        [serves("mirren", "harrow"), leaves()]
    );
}

#[test]
fn running_list_holds_no_ask_and_a_list_starts_empty_after_one() {
    let rig = rig();
    let smith_steps =
        serde_json::from_str::<Value>(&smith(Some("vare"), "A smith.")).unwrap()["steps"].clone();
    let output = rig.run(
        &json!([asks()]),
        &running_plan(),
        &[ask("Where should he live?"), reply(smith_steps.clone())],
    );
    let record = &output.records[0];
    assert!(record.turns[0].question.is_some());
    assert_eq!(
        steps_of(&record.turns[1].reply),
        smith_steps.as_array().unwrap().clone()
    );
    let sent = rig.sent();
    assert!(request_text(&sent[1]).contains("Changes so far: none."));
    assert!(sent[1].json_schema.as_ref().unwrap()["properties"]
        .get("remove")
        .is_none());
}

#[test]
fn the_resolve_aid_extracts_from_the_conversation_and_its_ask_is_answered() {
    let rig = rig();
    let change = |kind: &str, name: &str, target: &str, place: &str| {
        json!({ "kind": kind, "name": name, "target": target, "predicate": "member of", "value": "",
                "field": "hook", "place": place, "labels": ["Person"], "question": "Where does he live?",
                "options": ["Vare", "Harrow"] })
    };
    let first = json!({ "changes": [change("ask", "", "", "")] }).to_string();
    let second = json!({ "changes": [
        change("createNode", "Orrin", "", "Vare"),
        change("addEdge", "Orrin", "The Salt Guild", "")] })
    .to_string();
    let aided = RunPlan {
        aids: vec![Aid::Resolve],
        ..plan(&[Mode::FactsSupplied])
    };
    let output = rig.run(&json!([asks()]), &aided, &[first.clone(), second.clone()]);
    let record = &output.records[0];
    assert_clean(record);
    assert_eq!(record.turns[0].extraction.as_ref(), Some(&first));
    assert_eq!(record.extraction.as_ref(), Some(&second));
    let sent = rig.sent();
    assert_eq!(
        sent[1].messages[1].content,
        "Request: Add a smith who is in the Salt Guild.\n\nYou asked: Where does he live?\n\nDM: He lives in Vare."
    );
    assert!(sent[1].messages[0]
        .content
        .contains("the whole list of changes"));
}

// Running them, and the report.

/// All three kinds of building task, with replies that are right.
fn all_kinds(rig: &Rig) -> RunOutput {
    let replies = [
        reply(json!([serves("mirren", "harrow")])),
        ask("What is his name?"),
        ask("Where does he live?"),
        smith(Some("vare"), "A new smith."),
        reply(json!([serves("mirren", "harrow")])),
        reply(json!([serves("mirren", "harrow"), leaves()])),
        reply(json!([serves("mirren", "vare"), leaves()])),
    ];
    let tasks = json!([single(), asks(), follow_ups()]);
    rig.run(&tasks, &plan(&[Mode::Full]), &replies)
}

#[test]
fn each_kind_of_task_can_be_run_alone_and_a_single_message_is_sent_as_ever() {
    let tasks = json!([single(), asks(), follow_ups()]);
    let ids = |plan: RunPlan| -> (Rig, Vec<String>) {
        let rig = rig();
        let records = rig.run(&tasks, &plan, &[]).records;
        let ids = records.into_iter().map(|r| r.question.id).collect();
        (rig, ids)
    };
    let facts = plan(&[Mode::FactsSupplied]);
    let (rig, asked) = ids(RunPlan {
        building_only: true,
        ..facts.clone()
    });
    assert_eq!(asked, ["b1"]);
    let sent = rig.sent();
    assert_eq!(request_text(&sent[0]), "Request: Mirren now serves Harrow.");
    assert!(!sent[0].messages[0].content.contains(SENTENCE));
    let (_, asked) = ids(RunPlan {
        multi_step_only: true,
        ..facts.clone()
    });
    assert_eq!(asked, ["a1", "f1"]);
    let (_, asked) = ids(facts);
    assert_eq!(asked, ["b1", "a1", "f1"]);
}

#[test]
fn the_report_shows_each_kind_apart_with_the_questions_asked() {
    let output = all_kinds(&rig());
    let report = &output.report;
    for building in [&report.building, &report.asks, &report.follow_ups] {
        assert_eq!(building.verdicts.len(), 1);
        assert_eq!(building.verdicts[0].asked, 1);
        assert!(building.verdicts[0].passed, "{:?}", output.records);
    }
    assert_eq!(report.building.scores[0].questions, None);
    let asked = report.asks.scores[0].questions.unwrap();
    assert_eq!((asked.questions, asked.unanswered), (2, 1));
    let asked = report.follow_ups.scores[0].questions.unwrap();
    assert_eq!((asked.questions, asked.unanswered), (0, 0));

    let text = report.to_string();
    let (_, rest) = text.split_once("\n## Building tasks\n").unwrap();
    let (single, rest) = rest
        .split_once("\n## Multi-step building tasks: model asks\n")
        .unwrap();
    let (asks, rest) = rest
        .split_once("\n## Multi-step building tasks: DM follows up\n")
        .unwrap();
    assert!(!single.contains("questions asked"), "{single}");
    assert!(
        asks.contains("| at 0; 2 questions asked, 1 without an answer |"),
        "{asks}"
    );
    assert!(rest.contains("| at 0; 0 questions asked |"), "{rest}");
    // The clean passes are listed with their conversation.
    assert!(
        rest.contains("  > DM: No preference.\n") && rest.contains("  > DM: He lives in Vare.\n"),
        "{rest}"
    );
}

#[test]
fn each_turn_has_45_seconds() {
    let mut records = all_kinds(&rig()).records;
    records.retain(|r| r.question.id == "f1");
    let mut in_time = |ms: [u64; 3]| {
        for (turn, ms) in records[0].turns.iter_mut().zip(ms) {
            turn.ms = ms;
        }
        records[0].ms = ms.iter().sum();
        report(&records).follow_ups.scores[0].in_time
    };
    assert_eq!(in_time([45_000, 45_000, 45_000]), 1);
    assert_eq!(in_time([1_000, 45_001, 1_000]), 0);
}

#[test]
fn rescore_keeps_the_kinds_apart_and_what_the_dm_told() {
    let rig = rig();
    all_kinds(&rig);
    let rows = rescore(&[rig.folder()], &rig.out()).unwrap();
    let kinds: Vec<Option<MultiStep>> = rows.iter().map(|r| r.multi_step).collect();
    assert_eq!(
        kinds,
        [None, Some(MultiStep::Asks), Some(MultiStep::FollowUps)]
    );
    for row in &rows {
        assert!(row.building);
        assert_eq!((row.correct.without, row.correct.with), (1, 1), "{row:?}");
        assert_eq!((row.invented.without, row.invented.with), (0, 0), "{row:?}");
    }
    let text = fs::read_to_string(rig.out().join(HARNESS_FILE)).unwrap();
    assert!(
        text.contains("\n## Multi-step building tasks: model asks\n"),
        "{text}"
    );
}

#[test]
fn rescore_repairs_the_last_reply_by_the_rules_of_a_conversation() {
    let rig = rig();
    // The place is untold, and the guild is named by its title.
    let mut last: Value = serde_json::from_str(&smith(Some("vare"), "A new smith.")).unwrap();
    last["steps"][1]["to"] = json!("The Salt Guild");
    let record = rig.one(asks(), &[last.to_string()]);
    assert!(!record.correct());
    let rows = rescore(&[rig.folder()], &rig.out()).unwrap();
    assert_eq!((rows[0].correct.without, rows[0].correct.with), (0, 1));
    assert_eq!(rows[0].invented.with, 1, "still not told: Vare");
}
