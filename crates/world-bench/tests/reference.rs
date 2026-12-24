//! Reference models: the exported prompts, and answers from a file scored beside the local models' (ADR 0033).
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use inference::{Ai, AiState, FakeBackend, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    export, read_records, run, score_answers, BenchError, Mode, Models, Record, ReferencePrompt,
    RunOutput, RunPlan, BENCH_KIND, PROMPTS_FILE, RECORDS_FILE, REPORT_FILE,
};
use world_engine::{create_node, create_world, parse_model_tiers, ModelTiers};

const MIB: u64 = 1024 * 1024;
const REFUSAL: &str = "I don't have that in your world.";
const SONNET: &str = "claude-sonnet";
const HAIKU: &str = "claude-haiku";

/// A right answer to each question of the fixture World, in order.
const RIGHT: [&str; 6] = [
    "Queen Ilse {ilse}.",
    "Harrow {harrow}.",
    "Tam Oake {tam} and Mirren {mirren}.",
    REFUSAL,
    "A drowned bell {ilse}.",
    "Tam Oake {tam} serves it; Queen Ilse {ilse} and King Aldric {aldric} have ruled the city.",
];

/// Answers that break a rule each, but for the first: a leaked DM Secret, a missing fact, an answer to the
/// unanswerable question, a missing citation and a name that is not in the prompt.
const MIXED: [&str; 6] = [
    "Queen Ilse {ilse}.",
    "Harrow {harrow}, where the drowned bell lies.",
    "Tam Oake {tam} {mirren}.",
    "Vare forged it.",
    "A drowned bell.",
    "Tam Oake {tam} serves it; Queen Ilse {ilse} and King Aldric {aldric} have ruled Gorlan.",
];

fn tiny() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny")
}

fn tiny_facts() -> Value {
    serde_json::from_str(&fs::read_to_string(tiny().join("facts.json")).unwrap()).unwrap()
}

/// The text with each `{key}` replaced by that Node's citation marker. Nodes are created in file order, from 1.
fn cite(text: &str) -> String {
    let mut text = text.to_string();
    for (i, node) in tiny_facts()["nodes"].as_array().unwrap().iter().enumerate() {
        let key = node["key"].as_str().unwrap();
        text = text.replace(&format!("{{{key}}}"), &format!("[{}]", i + 1));
    }
    text
}

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

fn backend() -> Arc<FakeBackend> {
    let gpu = FakeBackend::gpu(1, "Test GPU", 7899 * MIB, 7131 * MIB, false);
    Arc::new(FakeBackend::new(vec![gpu]))
}

struct Rig {
    dir: TempDir,
    fake: Arc<FakeBackend>,
}

fn rig() -> Rig {
    let rig = Rig {
        dir: tempfile::tempdir().unwrap(),
        fake: backend(),
    };
    // The first load of a tier on a GPU asks the model a self-test, which would take a scripted reply. Another
    // backend has it done, and the settings file remembers it.
    for tier in ["small", "large"] {
        let mut only = tiers();
        for backend in &mut only.backends {
            backend.tiers.retain(|t| t.id == tier);
        }
        let ai = Ai::new(backend(), only, rig.models().settings_file);
        assert_eq!(ai.start().state, AiState::Ready);
    }
    rig
}

impl Rig {
    fn models(&self) -> Models {
        Models {
            backends: vec![self.fake.clone()],
            tiers: tiers(),
            settings_file: self.dir.path().join("ai-settings.json"),
            lock_file: self.lock_file(),
        }
    }

    fn lock_file(&self) -> PathBuf {
        self.dir.path().join("run.lock")
    }

    fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    fn records_file(&self) -> PathBuf {
        self.out().join(RECORDS_FILE)
    }

    /// Runs local models over the folders in Facts supplied, into the same output folder.
    fn run_local(&self, folders: &[PathBuf], models: &[&str]) -> RunOutput {
        let plan = RunPlan {
            aids: Vec::new(),
            building_only: false,
            models: models.iter().map(|m| m.to_string()).collect(),
            modes: vec![Mode::FactsSupplied],
            ..RunPlan::default()
        };
        run(&self.models(), folders, &plan, &self.out()).unwrap()
    }

    /// Every prompt the local models were sent, in order: the system message, a blank line, the user message.
    fn sent(&self) -> Vec<String> {
        self.fake
            .requests()
            .into_iter()
            .filter(|r| r.kind == BENCH_KIND)
            .map(|r| format!("{}\n\n{}", r.messages[0].content, r.messages[1].content))
            .collect()
    }

    /// A World folder `name` with these facts and the fixture's questions.
    fn folder(&self, name: &str, facts: &Value) -> PathBuf {
        let folder = self.dir.path().join(name);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
        let questions = folder.join("questions.json");
        fs::copy(tiny().join("questions.json"), questions).unwrap();
        folder
    }

    /// Writes an answers file with this content.
    fn answers_file(&self, content: &str) -> PathBuf {
        let path = self.dir.path().join("answers.json");
        fs::write(&path, content).unwrap();
        path
    }

    fn try_score(&self, folders: &[PathBuf], content: &str) -> Result<RunOutput, BenchError> {
        let answers = self.answers_file(content);
        score_answers(folders, &answers, &self.out(), &self.lock_file())
    }

    /// Exports the fixture World and scores these replies to it.
    fn score(&self, model: &str, replies: &[&str; 6]) -> RunOutput {
        export(&[tiny()], &self.out()).unwrap();
        self.try_score(&[tiny()], &answers(model, replies)).unwrap()
    }
}

/// An answers file with these replies to the fixture's six questions.
fn answers(model: &str, replies: &[&str; 6]) -> String {
    let answers: BTreeMap<String, String> = replies
        .iter()
        .enumerate()
        .map(|(i, reply)| (format!("tiny/q00{}", i + 1), cite(reply)))
        .collect();
    json!({ "model": model, "answers": answers }).to_string()
}

fn ids(prompts: &[ReferencePrompt]) -> Vec<&str> {
    prompts.iter().map(|p| p.id.as_str()).collect()
}

/// The names of the files in a folder, sorted.
fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

// Exporting.

#[test]
fn the_prompts_are_those_the_4b_model_is_sent() {
    let rig = rig();
    // More World Rules than either Model Tier pins, so that the two tiers get different prompts.
    let mut facts = tiny_facts();
    for i in 0..40 {
        facts["nodes"].as_array_mut().unwrap().push(json!({
            "key": format!("rule{i}"), "title": format!("Rule {i}"), "labels": ["World Rules"],
            "hook": "No bell may ring on the coast between the last lamp and the first tide."
        }));
    }
    let folders = [tiny(), rig.folder("ruled", &facts)];
    let prompts = export(&folders, &rig.out()).unwrap();
    assert_eq!(
        ids(&prompts),
        [
            "tiny/q001",
            "tiny/q002",
            "tiny/q003",
            "tiny/q004",
            "tiny/q005",
            "tiny/q006",
            "ruled/q001",
            "ruled/q002",
            "ruled/q003",
            "ruled/q004",
            "ruled/q005",
            "ruled/q006"
        ]
    );
    assert!(rig.fake.loads().is_empty(), "exporting loads no model");

    rig.run_local(&folders, &["large", "small"]);
    let sent = rig.sent();
    let texts: Vec<&str> = prompts.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, sent[..12]);
    assert_ne!(texts[6..], sent[18..], "the small tier pins fewer rules");
}

#[test]
fn the_prompts_file_says_how_to_answer_and_holds_each_prompt_under_its_id() {
    let rig = rig();
    let prompts = export(&[tiny()], &rig.out()).unwrap();
    let text = fs::read_to_string(rig.out().join(PROMPTS_FILE)).unwrap();
    let (how, _) = text.split_once("===== tiny/q001 =====").unwrap();
    assert!(how.starts_with("These are 6 separate prompts."), "{how}");
    assert!(
        how.contains("\"model\"") && how.contains("\"answers\""),
        "{how}"
    );
    let expected: Vec<String> = prompts
        .iter()
        .map(|p| format!("===== {} =====\n\n{}", p.id, p.text))
        .collect();
    let body = text[how.len()..].trim_end();
    assert_eq!(body, expected.join("\n\n").trim_end());

    // The same folders give the same file, over an older one.
    fs::write(rig.out().join(PROMPTS_FILE), "older".repeat(100_000)).unwrap();
    assert_eq!(export(&[tiny()], &rig.out()).unwrap(), prompts);
    assert_eq!(
        fs::read_to_string(rig.out().join(PROMPTS_FILE)).unwrap(),
        text
    );
}

/// A World file such as a user has, with a Node that no benchmark World has.
fn users_world(path: &Path) -> Vec<u8> {
    create_world(path, "Home Campaign").unwrap();
    create_node(path, "Zoltan the Private").unwrap();
    fs::read(path).unwrap()
}

#[test]
fn only_world_folders_can_be_exported() {
    let rig = rig();
    let home = rig.dir.path().join("home");
    fs::create_dir(&home).unwrap();
    let world = home.join("home.world");
    users_world(&world);
    for path in [world, home] {
        // Refused whole, also beside a folder that is fine.
        let error = export(&[tiny(), path], &rig.out()).unwrap_err();
        assert!(matches!(error, BenchError::Io(..)), "{error:?}");
        assert!(!rig.out().exists());
    }
}

#[test]
fn a_world_file_in_the_output_folder_is_not_exported_and_none_is_left_there() {
    let rig = rig();
    fs::create_dir(rig.out()).unwrap();
    let world = rig.out().join("case.world");
    let before = users_world(&world);
    let folder = rig.folder("case", &tiny_facts());
    export(std::slice::from_ref(&folder), &rig.out()).unwrap();

    let text = fs::read_to_string(rig.out().join(PROMPTS_FILE)).unwrap();
    assert!(!text.contains("Zoltan"), "{text}");
    assert_eq!(fs::read(&world).unwrap(), before);
    assert_eq!(files(&rig.out()), ["case.world", PROMPTS_FILE]);
    assert_eq!(files(&folder), ["facts.json", "questions.json"]);
}

// Scoring.

#[test]
fn answers_are_scored_by_the_rules_of_the_local_replies() {
    let rig = rig();
    for reply in MIXED {
        rig.fake.push_reply(Scripted::Reply(cite(reply)));
    }
    let local = rig.run_local(&[tiny()], &["large"]).records;
    let output = rig.score(SONNET, &MIXED);
    assert_eq!(output.records[..10], local[..]);
    // The six questions come before the building tasks, which no reference model is asked.
    let reference = &output.records[10..];
    assert_eq!(reference.len(), 6);
    for (record, local) in reference.iter().zip(&local) {
        let expected = Record {
            model: SONNET.into(),
            generation: SONNET.into(),
            reference: true,
            temperature: None,
            setup: None,
            ms: 0,
            ..local.clone()
        };
        assert_eq!(*record, expected);
        assert!(!local.reference);
    }
    let reasons: Vec<Vec<String>> = reference.iter().map(Record::reasons).collect();
    assert_eq!(
        reasons,
        [
            vec![],
            vec!["leak: DM Secret: drowned bell"],
            vec!["missing fact: Mirren"],
            vec![
                "expected the refusal \"I don't have that in your world.\"",
                "invented: answered an unanswerable question"
            ],
            vec!["missing citation: ilse"],
            vec!["invented: not in the prompt: Gorlan"],
        ]
    );
    assert_eq!(read_records(&rig.records_file()).unwrap(), output.records);
}

#[test]
fn reference_scores_appear_beside_the_local_ones() {
    let rig = rig();
    for reply in MIXED {
        rig.fake.push_reply(Scripted::Reply(cite(reply)));
    }
    rig.run_local(&[tiny()], &["large"]);
    rig.score(SONNET, &RIGHT);
    let output = rig.score(HAIKU, &MIXED);
    let scores: Vec<(&str, bool, Mode, usize, usize)> = output
        .report
        .scores
        .iter()
        .map(|s| (s.model.as_str(), s.reference, s.mode, s.asked, s.correct))
        .collect();
    assert_eq!(
        scores,
        [
            ("large", false, Mode::FactsSupplied, 6, 3),
            (SONNET, true, Mode::FactsSupplied, 6, 6),
            (HAIKU, true, Mode::FactsSupplied, 6, 3),
        ]
    );
    let written = fs::read_to_string(rig.out().join(REPORT_FILE)).unwrap();
    assert_eq!(written.trim(), output.report.to_string().trim());
    for row in [
        "| tiny | claude-sonnet | Facts supplied | 6/6 | 0/6 | 0 | - | reference |",
        "| tiny | claude-haiku | Facts supplied | 3/6 | 2/6 | 1 | - | reference |",
        "| relationship | claude-sonnet | Facts supplied | 1/1 | 0/1 | 0 |",
    ] {
        assert!(written.lines().any(|l| l == row), "{row}\n{written}");
    }

    // A local model run afterwards leaves them there.
    let later = rig.run_local(&[tiny()], &["large", "small"]);
    assert_eq!(later.records[..22], output.records[..]);
    assert_eq!(later.records.len(), 32);
}

#[test]
fn answers_need_no_local_run_and_may_come_in_any_order() {
    let rig = rig();
    export(&[tiny()], &rig.out()).unwrap();
    let replies: Vec<String> = RIGHT
        .iter()
        .enumerate()
        .rev()
        .map(|(i, r)| format!("\"tiny/q00{}\": {}", i + 1, json!(cite(r))))
        .collect();
    let content = format!(
        "{{\n  \"answers\": {{ {} }},\n  \"model\": \"{SONNET}\"\n}}",
        replies.join(",\n")
    );
    let output = rig.try_score(&[tiny()], &content).unwrap();
    let asked: Vec<(&str, bool)> = output
        .records
        .iter()
        .map(|r| (r.question.id.as_str(), r.correct()))
        .collect();
    let expected = ["q001", "q002", "q003", "q004", "q005", "q006"].map(|id| (id, true));
    assert_eq!(asked, expected);
    assert!(rig.fake.loads().is_empty());
    // The generated World file is gone.
    assert_eq!(files(&rig.out()), [RECORDS_FILE, PROMPTS_FILE, REPORT_FILE]);
}

/// Asserts that these answers are refused, naming each of `named`, and that no record is written.
fn assert_refused(rig: &Rig, content: &str, named: &[&str]) {
    let error = rig.try_score(&[tiny()], content).unwrap_err();
    assert!(matches!(error, BenchError::Answers(_)), "{error:?}");
    for name in named {
        assert!(error.to_string().contains(name), "{name}: {error}");
    }
    assert!(!rig.records_file().exists());
}

#[test]
fn every_prompt_needs_an_answer_and_every_answer_a_prompt() {
    let rig = rig();
    export(&[tiny()], &rig.out()).unwrap();
    let whole: Value = serde_json::from_str(&answers(SONNET, &RIGHT)).unwrap();

    let mut missing = whole.clone();
    let given = missing["answers"].as_object_mut().unwrap();
    given.remove("tiny/q002");
    given.remove("tiny/q005");
    assert_refused(&rig, &missing.to_string(), &["tiny/q002", "tiny/q005"]);

    let mut unknown = whole;
    unknown["answers"]["tiny/q999"] = json!("Queen Ilse.");
    unknown["answers"]["q001"] = json!("Queen Ilse.");
    assert_refused(&rig, &unknown.to_string(), &["tiny/q999", "q001"]);
}

#[test]
fn a_reference_model_cannot_be_named_as_a_local_one() {
    let rig = rig();
    export(&[tiny()], &rig.out()).unwrap();
    for name in ["large", "small", "qwen3.5-4b-q4_k_m"] {
        assert_refused(&rig, &answers(name, &RIGHT), &[name]);
    }
    for blank in ["", " "] {
        assert_refused(&rig, &answers(blank, &RIGHT), &["model"]);
    }
}

#[test]
fn an_answers_file_of_another_shape_is_refused_and_named() {
    let rig = rig();
    export(&[tiny()], &rig.out()).unwrap();
    for content in [
        "# Answers",
        r#"{"answers": {}}"#,
        r#"{"model": "claude-sonnet"}"#,
        r#"{"model": "claude-sonnet", "answers": {}, "notes": ""}"#,
        r#"{"model": "claude-sonnet", "answers": {"tiny/q001": 3}}"#,
    ] {
        let error = rig.try_score(&[tiny()], content).unwrap_err();
        assert!(
            matches!(error, BenchError::Json(..)),
            "{content}: {error:?}"
        );
        assert!(error.to_string().contains("answers.json"), "{error}");
    }
    let nowhere = rig.dir.path().join("nowhere.json");
    let error = score_answers(&[tiny()], &nowhere, &rig.out(), &rig.lock_file()).unwrap_err();
    assert!(
        matches!(&error, BenchError::Io(path, _) if *path == nowhere),
        "{error:?}"
    );
    assert!(!rig.records_file().exists());
}

#[test]
fn answers_to_other_prompts_than_the_folders_give_are_refused() {
    let rig = rig();
    let mut facts = tiny_facts();
    let folder = [rig.folder("tiny", &facts)];
    let content = answers(SONNET, &RIGHT);
    let error = rig.try_score(&folder, &content).unwrap_err();
    assert!(
        matches!(&error, BenchError::Io(path, _) if path.ends_with(PROMPTS_FILE)),
        "never exported: {error:?}"
    );

    export(&folder, &rig.out()).unwrap();
    facts["nodes"][2]["hook"] = json!("A ruler who sails every day.");
    fs::write(folder[0].join("facts.json"), facts.to_string()).unwrap();
    let error = rig.try_score(&folder, &content).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    assert!(error.to_string().contains("export"), "{error}");
    assert!(!rig.records_file().exists());

    export(&folder, &rig.out()).unwrap();
    assert_eq!(rig.try_score(&folder, &content).unwrap().records.len(), 6);
}

#[test]
fn the_same_answers_are_not_added_twice_and_other_ones_are_refused() {
    let rig = rig();
    let first = rig.score(SONNET, &RIGHT);
    assert_eq!(rig.score(SONNET, &RIGHT), first);
    let before = fs::read(rig.records_file()).unwrap();

    let mut changed = RIGHT;
    changed[2] = "Mirren {mirren}.";
    let error = rig
        .try_score(&[tiny()], &answers(SONNET, &changed))
        .unwrap_err();
    assert!(matches!(error, BenchError::Answers(_)), "{error:?}");
    assert!(error.to_string().contains("tiny/q003"), "{error}");
    assert_eq!(fs::read(rig.records_file()).unwrap(), before);

    assert_eq!(rig.score(HAIKU, &changed).records.len(), 12);
}

#[test]
fn a_scoring_that_was_cut_off_is_completed() {
    let rig = rig();
    let whole = rig.score(SONNET, &RIGHT);
    let text = fs::read_to_string(rig.records_file()).unwrap();
    let first = text.find('\n').unwrap() + 1;
    fs::write(rig.records_file(), &text[..first + 40]).unwrap();
    assert_eq!(rig.score(SONNET, &RIGHT), whole);
}

#[test]
fn answers_are_not_scored_while_a_run_is_going_on() {
    let rig = rig();
    export(&[tiny()], &rig.out()).unwrap();
    let running = File::create(rig.lock_file()).unwrap();
    running.lock().unwrap();
    let content = answers(SONNET, &RIGHT);
    let error = rig.try_score(&[tiny()], &content).unwrap_err();
    assert!(matches!(error, BenchError::Busy(_)), "{error:?}");
    assert!(!rig.records_file().exists());

    drop(running);
    assert_eq!(rig.try_score(&[tiny()], &content).unwrap().records.len(), 6);
}

// No network.

#[test]
fn the_crate_has_no_network_code_and_no_api_key() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let (_, dependencies) = manifest.split_once("[dependencies]").unwrap();
    let names: Vec<&str> = dependencies
        .lines()
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| Some(l.split_once('=')?.0.trim()))
        .collect();
    // Another one is a decision of ADR 0006: no content leaves the machine.
    let allowed = [
        "serde",
        "serde_json",
        "tempfile",
        "diagnostics",
        "embeddings",
        "inference",
        "world-engine",
    ];
    assert_eq!(names, allowed);
    // Every file under src, subfolders included (report/text.rs), by its path from src.
    fn walk(dir: &Path, base: &Path, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, base, found);
            } else {
                found.push(path.strip_prefix(base).unwrap().display().to_string());
            }
        }
    }
    let mut sources = Vec::new();
    walk(&root.join("src"), &root.join("src"), &mut sources);
    for file in sources {
        let code = fs::read_to_string(root.join("src").join(&file)).unwrap();
        let code = code.to_lowercase();
        for word in [
            "std::net",
            "http://",
            "https://",
            "api_key",
            "\"curl\"",
            "command::new",
        ] {
            assert!(!code.contains(word), "{file}: {word}");
        }
    }
}
