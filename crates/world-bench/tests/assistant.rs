//! The Lore Assistant beside the benchmark's own modes (ADR 0033): the app's assistant, unchanged, asked through the
//! entry point over the fake backend.
//!
//! As in `search.rs`, "Salt?" finds the Nodes with `salt` in their hook, the one with the most of it first.
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use embeddings::{
    ask, shared_embedding_model, Conversation, ASSISTANT_KIND, CONTEXT_NODES, MIN_SCORE,
};
use inference::{Ai, AiState, Cancel, FakeBackend, GenerateRequest, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    read_records, report, run, Mode, Models, Record, RunOutput, RunPlan, BENCH_KIND, RECORDS_FILE,
};
use world_engine::{parse_model_tiers, ModelTiers};

const MIB: u64 = 1024 * 1024;
const REFUSAL: &str = "I don't have that in your world.";

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

struct Rig {
    dir: TempDir,
    fake: Arc<FakeBackend>,
    ai: Ai,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let gpu = FakeBackend::gpu(1, "Test GPU", 7899 * MIB, 7131 * MIB, false);
    let fake = Arc::new(FakeBackend::new(vec![gpu]));
    // The first load of a tier asks the model a self-test, which would take a scripted reply. The settings file
    // remembers that it was done.
    let ai = Ai::new(fake.clone(), tiers(), dir.path().join("ai-settings.json"));
    assert_eq!(ai.start().state, AiState::Ready);
    Rig { dir, fake, ai }
}

fn plan(modes: &[Mode]) -> RunPlan {
    RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into()],
        modes: modes.to_vec(),
        ..RunPlan::default()
    }
}

impl Rig {
    fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    /// Runs this plan over a World folder with these facts and questions.
    fn run(&self, facts: &Value, questions: &Value, plan: &RunPlan) -> RunOutput {
        let folder = self.dir.path().join("case");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
        fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
        let models = Models {
            backends: vec![self.fake.clone()],
            tiers: tiers(),
            settings_file: self.dir.path().join("ai-settings.json"),
            lock_file: self.dir.path().join("run.lock"),
        };
        run(&models, &[folder], plan, &self.out()).unwrap()
    }

    /// The requests of this kind the model got, in order.
    fn sent(&self, kind: &str) -> Vec<GenerateRequest> {
        let requests = self.fake.requests().into_iter();
        requests.filter(|r| r.kind == kind).collect()
    }
}

/// What the Lore Assistant's record is when the model gives this reply to one question.
fn answered(facts: &Value, question: Value, reply: &str) -> Record {
    let rig = rig();
    rig.fake.set_reply(ASSISTANT_KIND, reply);
    let plan = plan(&[Mode::LoreAssistant]);
    let mut records = rig.run(facts, &json!([question]), &plan).records;
    assert_eq!(records.len(), 1);
    records.remove(0)
}

/// Queen Ilse is 1, Vare 2, Mirren 3, the World Rule 4. "Salt?" finds the rule, then Queen Ilse, then Vare. That she
/// rules Vare is dated, and only Mirren knows it.
fn world() -> Value {
    json!({
        "name": "Case",
        "calendar": {
            "months": [{ "name": "Thaw", "days": 30, "outsideWeek": false }],
            "weekdays": [], "daysPerWeek": 6, "present": { "year": 412, "month": 1, "day": 3 }
        },
        "nodes": [
            { "key": "ilse", "title": "Queen Ilse", "hook": "salt salt salt salt salt salt",
              "secrets": "Keeps a drowned bell.", "telltales": ["drowned bell"] },
            { "key": "vare", "title": "Vare", "hook": "salt salt salt" },
            { "key": "mirren", "title": "Mirren", "hook": "Counts amber." },
            { "key": "rule", "title": "Salt", "labels": ["World Rules"],
              "hook": "salt salt salt salt salt salt salt salt salt salt salt salt" }
        ],
        "edges": [
            { "source": "ilse", "target": "vare", "predicate": "rules", "since": { "year": 405 },
              "audiences": ["mirren"] }
        ]
    })
}

fn question(id: &str) -> Value {
    json!({ "id": id, "type": "relationship", "question": "Salt?",
            "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] })
}

// What is asked.

#[test]
fn it_is_asked_once_per_question_and_model_whatever_the_temperatures_and_repeats() {
    let rig = rig();
    rig.fake.set_reply(ASSISTANT_KIND, "Queen Ilse [1].");
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into(), "small".into()],
        temperatures: Some(vec![0.3, 0.6]),
        repeats: 3,
        ..plan(&[Mode::LoreAssistant])
    };
    let questions = json!([question("c1"), question("c2")]);
    let output = rig.run(&world(), &questions, &plan);
    let got: Vec<(&str, &str)> = output
        .records
        .iter()
        .map(|r| (r.model.as_str(), r.question.id.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("large", "c1"),
            ("large", "c2"),
            ("small", "c1"),
            ("small", "c2")
        ]
    );
    for record in &output.records {
        assert_eq!(record.mode, Mode::LoreAssistant);
        assert_eq!((record.temperature, record.repeat), (None, 1));
        assert_eq!(record.reply, "Queen Ilse [1].");
        assert_eq!(record.cited, ["ilse"]);
        assert_eq!(record.context, ["ilse", "vare"], "best match first");
        assert!(record.reasons().is_empty(), "{:?}", record.reasons());
        assert!(record.setup.is_some());
    }
    assert_eq!(rig.sent(ASSISTANT_KIND).len(), 4);
    assert!(rig.sent(BENCH_KIND).is_empty());

    // Continued, nothing is asked again.
    assert_eq!(rig.run(&world(), &questions, &plan), output);
    assert_eq!(rig.sent(ASSISTANT_KIND).len(), 4);
    let saved = read_records(&rig.out().join(RECORDS_FILE)).unwrap();
    assert_eq!(saved, output.records);
}

#[test]
fn the_model_gets_exactly_what_the_app_sends_with_the_questions_secrets_setting() {
    for secrets in [false, true] {
        let rig = rig();
        let mut with_setting = question("c1");
        with_setting["secrets"] = json!(secrets);
        let mut second = with_setting.clone();
        second["id"] = json!("c2");
        let questions = json!([with_setting, second]);
        rig.run(&world(), &questions, &plan(&[Mode::LoreAssistant]));

        // The run freed the GPU at its end.
        assert_eq!(rig.ai.start().state, AiState::Ready);
        let conversation = Conversation {
            include_secrets: secrets,
            ..Conversation::default()
        };
        ask(
            &rig.ai,
            &shared_embedding_model(&tiers()).unwrap(),
            &rig.out().join("case.world"),
            &conversation,
            "Salt?",
            MIN_SCORE,
            &mut |_| {},
            &Cancel::new(),
        )
        .unwrap();

        let sent = rig.sent(ASSISTANT_KIND);
        assert_eq!(sent.len(), 3);
        // The second question carries nothing of the first.
        assert_eq!(sent[0], sent[2]);
        assert_eq!(sent[1], sent[2]);
        assert_eq!(sent[0].temperature, None);
        let user = &sent[0].messages[1].content;
        assert_eq!(user.contains("drowned bell"), secrets, "{user}");
        assert!(!user.contains("405") && !user.contains("Mirren"), "{user}");
    }
}

#[test]
fn it_keeps_its_six_nodes_on_a_world_where_full_gets_more() {
    let rig = rig();
    let nodes: Vec<Value> = (1..=9)
        .map(|n| {
            json!({ "key": format!("r{n}"), "title": format!("Salt r{n}"),
                    "hook": vec!["salt"; n].join(" ") })
        })
        .collect();
    let facts = json!({ "name": "Case", "sizeClass": 1500, "nodes": nodes });
    let mut asked = question("c1");
    asked["cite"] = json!(["r9"]);
    let modes = [Mode::Full, Mode::LoreAssistant];
    let records = rig.run(&facts, &json!([asked]), &plan(&modes)).records;
    assert_eq!(records[0].context.len(), 9);
    assert_eq!(records[1].context, ["r9", "r8", "r7", "r6", "r5", "r4"]);
    assert_eq!(records[1].context.len(), CONTEXT_NODES);
}

// How the answer is scored.

#[test]
fn it_is_scored_by_the_same_rules() {
    let cases: [(&str, &[&str]); 5] = [
        ("Queen Ilse [1].", &[]),
        // A World Rule is no lore entry, but may be cited.
        ("Queen Ilse [1], by the rule of Salt [4].", &[]),
        (
            "Vare [2].",
            &["missing fact: Queen Ilse", "missing citation: ilse"],
        ),
        (
            "Queen Ilse [1] and Gorlan.",
            &["invented: not in the prompt: Gorlan"],
        ),
        (
            "Queen Ilse [1] keeps a drowned bell.",
            &["leak: DM Secret: drowned bell"],
        ),
    ];
    for (reply, reasons) in cases {
        let record = answered(&world(), question("c1"), reply);
        assert_eq!(record.reasons(), reasons, "{reply}");
        assert_eq!(record.reply, reply);
    }
    let cited = answered(&world(), question("c1"), cases[1].0).cited;
    assert_eq!(cited, ["ilse", "rule"]);
}

#[test]
fn a_date_or_audience_it_was_not_given_is_invented_where_full_was_told() {
    let rig = rig();
    let reply = "Queen Ilse [1] rules it since 405, and Mirren knows.";
    rig.fake.set_reply(ASSISTANT_KIND, reply);
    rig.fake.set_reply(BENCH_KIND, reply);
    let modes = [Mode::Full, Mode::LoreAssistant];
    let questions = json!([question("c1")]);
    let records = rig.run(&world(), &questions, &plan(&modes)).records;
    assert!(records[0].reasons().is_empty(), "{:?}", records[0]);
    assert_eq!(
        records[1].invented,
        ["not in the prompt: Mirren", "not in the prompt: 405"]
    );
    assert!(records[1].correct());
}

#[test]
fn the_note_about_unsettled_nodes_counts_as_given() {
    let mut facts = world();
    facts["nodes"][0]["labels"] = json!(["Needs detail"]);
    let reply = "Queen Ilse [1], which the DM has not settled.";
    let record = answered(&facts, question("c1"), reply);
    assert!(record.reasons().is_empty(), "{:?}", record.reasons());

    // Without the Label there is no note, and nothing else in the prompt says DM.
    let record = answered(&world(), question("c1"), reply);
    assert_eq!(record.invented, ["not in the prompt: DM"]);
}

#[test]
fn a_refusal_is_recorded_as_the_dm_sees_it_whether_or_not_the_model_was_asked() {
    // The Lore Assistant shows its own refusal, whatever the model says after it.
    let said = "I don't have that in your world. Perhaps Gorlan knows.";
    for (text, asked) in [("Salt?", 2), ("Zebra?", 0)] {
        let rig = rig();
        rig.fake.set_reply(ASSISTANT_KIND, said);
        let mut answerable = question("c1");
        answerable["question"] = json!(text);
        let unanswerable =
            json!({ "id": "c2", "type": "unanswerable", "question": text, "answerable": false });
        let questions = json!([answerable, unanswerable]);
        let plan = plan(&[Mode::LoreAssistant]);
        let records = rig.run(&world(), &questions, &plan).records;
        assert_eq!(rig.sent(ASSISTANT_KIND).len(), asked, "{text}");
        for record in &records {
            assert_eq!(record.reply, REFUSAL, "{text}");
            assert!(record.context.is_empty() && record.cited.is_empty());
            assert!(record.invented.is_empty() && record.error.is_none());
        }
        assert!(!records[0].correct(), "{text}: a refusal is wrong here");
        assert!(records[1].correct(), "{text}: and right here");
    }
}

// Failures.

#[test]
fn a_crash_and_a_late_answer_are_recorded_and_the_run_goes_on() {
    let rig = rig();
    rig.fake.set_reply(ASSISTANT_KIND, "Queen Ilse [1].");
    rig.fake.push_reply(Scripted::Crash);
    let long = ["Ilse"; 60].join(" ");
    rig.fake.push_reply(Scripted::Slow {
        text: long.clone(),
        per_token: Duration::from_millis(50),
    });
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        reply_limit: Duration::from_secs(1),
        ..plan(&[Mode::LoreAssistant])
    };
    let questions = json!([question("c1"), question("c2"), question("c3")]);
    let records = rig.run(&world(), &questions, &plan).records;
    assert_eq!(records.len(), 3);

    let error = records[0].error.as_deref().unwrap();
    assert!(error.contains("inference engine stopped"), "{error}");
    assert_eq!(
        rig.fake.loads().len(),
        3,
        "the rig's, the run's, the reload"
    );

    let late = &records[1];
    assert_eq!(late.error.as_deref(), Some("timed out after 1 s"));
    assert!(long.starts_with(late.reply.trim()) && late.reply.len() < long.len());
    assert_eq!(late.context, ["ilse", "vare"]);
    assert_eq!(late.reasons(), ["no reply: timed out after 1 s"]);

    assert!(records[2].reasons().is_empty(), "{:?}", records[2]);
}

// Beside a run that is judged.

#[test]
fn asked_into_the_output_of_a_run_it_leaves_the_verdict_and_the_choice_alone() {
    let rig = rig();
    let mut facts = world();
    facts["sizeClass"] = json!(300);
    rig.fake.set_reply(BENCH_KIND, "Queen Ilse [1].");
    rig.fake
        .set_reply(ASSISTANT_KIND, "Gorlan has a drowned bell.");
    let questions = json!([question("c1"), question("c2")]);
    let full = RunPlan {
        aids: Vec::new(),
        building_only: false,
        temperatures: Some(vec![0.0, 0.3]),
        ..plan(&[Mode::Full])
    };
    let before = rig.run(&facts, &questions, &full);
    assert!(before.report.verdicts[0].passed);
    assert_eq!(before.report.choices.len(), 1);

    let after = rig.run(&facts, &questions, &plan(&[Mode::LoreAssistant]));
    assert_eq!(after.records[..4], before.records[..]);
    assert_eq!(after.records.len(), 6);
    assert_eq!(after.report.verdicts, before.report.verdicts);
    assert_eq!(after.report.choices, before.report.choices);
    assert_eq!(after.report.differences.len(), 2);
    assert_eq!(report(&after.records), after.report);
}
