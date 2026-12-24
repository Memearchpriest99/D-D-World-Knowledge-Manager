//! `--wording`: the same questions asked with another prompt wording, over the fake backend.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use inference::{Ai, AiState, FakeBackend, GenerateRequest, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    parse_args, read_records, run, BenchError, Command, Mode, Models, RunOutput, RunPlan, Wording,
    BENCH_KIND, BUILD_KIND, RECORDS_FILE, REPORT_FILE,
};
use world_engine::{estimate_tokens, parse_model_tiers, ModelTiers};

const MIB: u64 = 1024 * 1024;
/// The most tokens of a reply to a question, which a prompt leaves room for.
const REPLY_TOKENS: usize = 512;

const RULES_QUESTION: &str = "Cite the number of every entry your answer rests on, including the own entry of each person, place or thing you name, not only an entry that mentions it. Name only what the question asks for; do not mention others, even to exclude them.";
const RULES_BUILDING: &str = "Refer to an existing entry by its number, never by its name. Never create an entry that already exists. Make only the changes the request states.";
const EXAMPLE_QUESTION: &str = "Example, from another world. Entries: [3] Mira (Person), Edges: Mira lives in Oakford. [4] Oakford (Village). Question: Where does Mira live? Answer: Mira lives in Oakford [3][4].";
const EXAMPLE_BUILDING: &str = r#"Example, from another world. Entries: [3] Mira (Person). [4] Oakford (Village). Request: Mira now lives in Oakford. Reply: {"found": [3, 4], "reply": "Mira now lives in Oakford.", "steps": [{"do": "addEdge", "from": 3, "predicate": "lives in", "to": 4, "trueNow": true, "unconfirmed": false, "validFrom": null, "validTo": null}]}"#;

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

fn tiny_facts() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny/facts.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn who_rules() -> Value {
    json!({ "id": "c1", "type": "relationship", "question": "Who rules Vare?",
            "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] })
}

fn task() -> Value {
    json!({ "id": "b1", "type": "building", "question": "Change the coast.", "needs": ["vare"],
            "expect": { "actions": [{ "do": "editNode", "node": "vare" }] } })
}

/// A World that "Salt?" finds nine Nodes of, `r9` best.
fn salt_world() -> Value {
    let nodes: Vec<Value> = (1..=9)
        .map(|n| {
            json!({ "key": format!("r{n}"), "title": format!("Salt r{n}"),
                    "hook": vec!["salt"; n].join(" ") })
        })
        .collect();
    json!({ "name": "Case", "nodes": nodes })
}

fn salt_question() -> Value {
    json!({ "id": "c1", "type": "direct", "question": "Salt?", "facts": [["salt"]], "cite": ["r9"] })
}

struct Rig {
    dir: TempDir,
    tiers: ModelTiers,
    fake: Arc<FakeBackend>,
}

fn rig_with(tiers: ModelTiers) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let gpu = FakeBackend::gpu(1, "Test GPU", 7899 * MIB, 7131 * MIB, false);
    let fake = Arc::new(FakeBackend::new(vec![gpu]));
    let ai = Ai::new(
        fake.clone(),
        tiers.clone(),
        dir.path().join("ai-settings.json"),
    );
    assert_eq!(ai.start().state, AiState::Ready);
    Rig { dir, tiers, fake }
}

fn rig() -> Rig {
    rig_with(tiers())
}

/// A rig whose Model Tiers all have this context length.
fn rig_of_context(context_length: usize) -> Rig {
    let mut tiers = tiers();
    for tier in tiers.backends.iter_mut().flat_map(|b| &mut b.tiers) {
        tier.context_length = u32::try_from(context_length).unwrap();
    }
    rig_with(tiers)
}

impl Rig {
    fn out(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn try_run(
        &self,
        facts: &Value,
        questions: Value,
        modes: &[Mode],
        wording: Wording,
        out: &str,
    ) -> Result<RunOutput, BenchError> {
        let folder = self.dir.path().join("case");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
        fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
        let models = Models {
            backends: vec![self.fake.clone()],
            tiers: self.tiers.clone(),
            settings_file: self.dir.path().join("ai-settings.json"),
            lock_file: self.dir.path().join("run.lock"),
        };
        let plan = RunPlan {
            models: vec!["large".into()],
            modes: modes.to_vec(),
            wording,
            ..RunPlan::default()
        };
        run(&models, &[folder], &plan, &self.out(out))
    }

    fn run(
        &self,
        facts: &Value,
        questions: Value,
        modes: &[Mode],
        wording: Wording,
        out: &str,
    ) -> RunOutput {
        self.try_run(facts, questions, modes, wording, out).unwrap()
    }

    fn sent(&self, kind: &str) -> Vec<GenerateRequest> {
        let requests = self.fake.requests().into_iter();
        requests.filter(|r| r.kind == kind).collect()
    }
}

/// The system and user message of the one question and the one building task, asked with `wording`.
fn messages_of(wording: Wording) -> [(String, String); 2] {
    let rig = rig();
    rig.run(
        &tiny_facts(),
        json!([who_rules(), task()]),
        &[Mode::FactsSupplied],
        wording,
        "out",
    );
    [BENCH_KIND, BUILD_KIND].map(|kind| {
        let sent = rig.sent(kind);
        assert_eq!(sent.len(), 1, "{kind}");
        let messages = &sent[0].messages;
        (messages[0].content.clone(), messages[1].content.clone())
    })
}

#[test]
fn a_wording_only_appends_its_paragraph_to_the_instructions() {
    assert_eq!(RunPlan::default().wording, Wording::Current);
    let current = messages_of(Wording::Current);
    let cases = [
        (Wording::Rules, [RULES_QUESTION, RULES_BUILDING]),
        (Wording::Example, [EXAMPLE_QUESTION, EXAMPLE_BUILDING]),
    ];
    for (wording, paragraphs) in cases {
        let worded = messages_of(wording);
        for ((system, user), ((plain, plain_user), paragraph)) in
            worded.iter().zip(current.iter().zip(paragraphs))
        {
            assert_eq!(*system, format!("{plain}\n\n{paragraph}"));
            assert_eq!(user, plain_user);
        }
    }
}

/// The building example is a reply the schema allows: its step has exactly the fields the schema asks of it.
#[test]
fn the_building_example_has_the_shape_of_the_schema() {
    let rig = rig();
    rig.run(
        &tiny_facts(),
        json!([task()]),
        &[Mode::FactsSupplied],
        Wording::Example,
        "out",
    );
    let request = rig.sent(BUILD_KIND).remove(0);
    let (_, reply) = request.messages[0].content.split_once("Reply: ").unwrap();
    let reply: Value = serde_json::from_str(reply).unwrap();
    let schema = request.json_schema.unwrap();
    let keys =
        |value: &Value| -> Vec<String> { value.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(keys(&reply), keys(&schema["properties"]));
    let kinds = schema["properties"]["steps"]["items"]["anyOf"]
        .as_array()
        .unwrap();
    let add = kinds
        .iter()
        .find(|k| k["properties"]["do"]["const"] == "addEdge")
        .unwrap();
    assert_eq!(keys(&reply["steps"][0]), keys(&add["properties"]));
}

#[test]
fn the_lore_assistant_is_asked_the_same_whatever_the_wording() {
    let sent = [Wording::Current, Wording::Rules].map(|wording| {
        let rig = rig();
        rig.run(
            &salt_world(),
            json!([salt_question()]),
            &[Mode::LoreAssistant],
            wording,
            "out",
        );
        let messages = rig.sent(embeddings::ASSISTANT_KIND).remove(0).messages;
        messages.into_iter().map(|m| m.content).collect::<Vec<_>>()
    });
    assert_eq!(sent[0], sent[1]);
}

#[test]
fn records_and_the_report_state_a_wording_that_is_not_current() {
    let rig = rig();
    for (wording, out) in [(Wording::Current, "plain"), (Wording::Rules, "rules")] {
        let output = rig.run(
            &tiny_facts(),
            json!([who_rules()]),
            &[Mode::SearchOnly, Mode::FactsSupplied],
            wording,
            out,
        );
        assert!(output.records.iter().all(|r| r.wording == wording));
        let records = fs::read_to_string(rig.out(out).join(RECORDS_FILE)).unwrap();
        let report = fs::read_to_string(rig.out(out).join(REPORT_FILE)).unwrap();
        if wording == Wording::Current {
            assert!(!records.contains("\"wording\""), "{records}");
            assert!(!report.contains("wording"), "{report}");
        } else {
            assert!(records.lines().all(|l| l.contains("\"wording\":\"rules\"")));
            assert!(report.contains("Prompt wording: rules."), "{report}");
        }
        assert_eq!(
            read_records(&rig.out(out).join(RECORDS_FILE)).unwrap(),
            output.records
        );
    }
}

#[test]
fn an_output_folder_holds_one_wording() {
    let cases = [
        // A record without a wording, as every earlier one, means current.
        (Wording::Current, Wording::Rules),
        (Wording::Rules, Wording::Current),
        (Wording::Rules, Wording::Example),
    ];
    for (first, second) in cases {
        let rig = rig();
        let facts = tiny_facts();
        let asked = |wording| {
            rig.try_run(
                &facts,
                json!([who_rules()]),
                &[Mode::FactsSupplied],
                wording,
                "out",
            )
        };
        asked(first).unwrap();
        let path = rig.out("out").join(RECORDS_FILE);
        let before = fs::read_to_string(&path).unwrap();
        let loads = rig.fake.loads().len();

        let error = asked(second).unwrap_err().to_string();
        assert!(
            error.contains(&format!("wording {}", first.name())),
            "{error}"
        );
        assert!(error.contains("another output folder"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert_eq!(rig.fake.loads().len(), loads, "no model was loaded");
        // The same wording continues it.
        asked(first).unwrap();
    }
}

#[test]
fn a_word_of_the_appended_paragraph_is_still_invented() {
    let rig = rig();
    rig.fake
        .push_reply(Scripted::Reply("Mira of Oakford rules Vare.".into()));
    let output = rig.run(
        &tiny_facts(),
        json!([who_rules()]),
        &[Mode::FactsSupplied],
        Wording::Example,
        "out",
    );
    assert_eq!(
        output.records[0].invented,
        ["not in the prompt: Mira", "not in the prompt: Oakford"]
    );
}

#[test]
fn full_counts_the_appended_paragraph_when_it_fits_the_entries() {
    let facts = salt_world();
    let tokens =
        |system: &str, user: &str| estimate_tokens(system) + estimate_tokens(user) + REPLY_TOKENS;
    // With the real context length nothing is cut for space.
    let roomy = rig();
    roomy.run(
        &facts,
        json!([salt_question()]),
        &[Mode::Full],
        Wording::Rules,
        "out",
    );
    let messages = roomy.sent(BENCH_KIND).remove(0).messages;
    let (system, user) = (&messages[0].content, &messages[1].content);
    // The same prompt with its first four entries only: the fifth is `r5`, the Node of id 5.
    let fifth = user.find("\n\n[5]").unwrap();
    let four = format!("{}\n\nQuestion: Salt?", &user[..fifth]);
    let exact = tokens(system, &four);

    for (context_length, fit) in [(exact, 4), (exact - 1, 3)] {
        let rig = rig_of_context(context_length);
        let output = rig.run(
            &facts,
            json!([salt_question()]),
            &[Mode::Full],
            Wording::Rules,
            "out",
        );
        assert_eq!(output.records[0].context.len(), fit);
    }
}

#[test]
fn run_takes_a_wording_by_name() {
    let parse = |line: &str| {
        let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        parse_args(&args)
    };
    let cases = [
        ("", Wording::Current),
        ("--wording current", Wording::Current),
        ("--wording rules", Wording::Rules),
        ("--wording example", Wording::Example),
    ];
    for (option, wording) in cases {
        let Ok(Command::Run { plan, .. }) = parse(&format!("run a --models large {option}")) else {
            panic!("not a run: {option}");
        };
        assert_eq!(plan.wording, wording);
    }
    let mistake = parse("run a --models large --wording loud").unwrap_err();
    assert!(
        mistake.contains("loud") && mistake.contains("example"),
        "{mistake}"
    );
    assert!(parse("sweep a --models large --wording rules").is_err());
}
