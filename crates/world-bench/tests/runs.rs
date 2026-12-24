//! A whole run over several models, temperatures and repeats: what it loads, how it continues after an interruption,
//! and what it does when a model fails. Over the fake backend; no test here may start a real model.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use inference::{Ai, AiState, FakeBackend, FakeLoad, ModelFolder, Scripted, Unavailable};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    read_records, real_models, report, run, sweep, BenchError, Mode, Models, Record, RunOutput,
    RunPlan, BENCH_KIND, RECORDS_FILE, REPORT_FILE,
};
use world_engine::{list_nodes, parse_model_tiers, ModelTiers};

const MIB: u64 = 1024 * 1024;

fn tiny() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny")
}

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

/// A backend with a GPU that both Model Tiers fit.
fn backend() -> Arc<FakeBackend> {
    let gpu = FakeBackend::gpu(1, "Test GPU", 7899 * MIB, 7131 * MIB, false);
    Arc::new(FakeBackend::new(vec![gpu]))
}

struct Rig {
    dir: TempDir,
    fake: Arc<FakeBackend>,
    folder: PathBuf,
}

/// A rig with a World folder `case`: the fixture's facts and the questions `c1`, `c2` and `c3`.
fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("case");
    fs::create_dir(&folder).unwrap();
    fs::copy(tiny().join("facts.json"), folder.join("facts.json")).unwrap();
    let rig = Rig {
        dir,
        fake: backend(),
        folder,
    };
    rig.write_questions(&questions());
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

fn question(id: &str) -> Value {
    json!({ "id": id, "type": "relationship", "question": "Who rules Vare?",
            "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] })
}

fn questions() -> Value {
    json!([question("c1"), question("c2"), question("c3")])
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

    fn records_file(&self) -> PathBuf {
        self.out().join(RECORDS_FILE)
    }

    fn write_questions(&self, questions: &Value) {
        fs::write(self.folder.join("questions.json"), questions.to_string()).unwrap();
    }

    fn try_run(&self, plan: &RunPlan) -> Result<RunOutput, BenchError> {
        run(
            &self.models(),
            std::slice::from_ref(&self.folder),
            plan,
            &self.out(),
        )
    }

    fn run(&self, plan: &RunPlan) -> RunOutput {
        self.try_run(plan).unwrap()
    }

    /// The temperature and the whole prompt of every question the model was asked, in order.
    fn asked(&self) -> Vec<(Option<f64>, String)> {
        self.fake
            .requests()
            .into_iter()
            .filter(|r| r.kind == BENCH_KIND)
            .map(|r| {
                let text: Vec<String> = r.messages.into_iter().map(|m| m.content).collect();
                (r.temperature, text.join("\n"))
            })
            .collect()
    }

    /// The World files in the output folder, by name.
    fn world_files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.out())
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".world"))
            .collect();
        names.sort();
        names
    }
}

fn ids(records: &[Record]) -> Vec<&str> {
    records.iter().map(|r| r.question.id.as_str()).collect()
}

// Models, temperatures and repeats.

#[test]
fn each_model_is_loaded_in_turn_and_the_gpu_is_freed_at_the_end() {
    let rig = rig();
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into(), "small".into()],
        modes: vec![Mode::Full, Mode::FactsSupplied],
        ..plan()
    };
    let records = rig.run(&plan).records;
    assert_eq!(rig.fake.loads(), ["large", "small"]);
    assert_eq!(rig.fake.loaded(), None);
    let models: Vec<&str> = records.iter().map(|r| r.model.as_str()).collect();
    assert_eq!(models, [["large"; 6], ["small"; 6]].concat());
    assert_eq!(records[0].generation, "qwen3.5-4b-q4_k_m");
    assert_eq!(records[6].generation, "qwen3.5-2b-q4_k_m");
    // Both models are asked about the same World file.
    assert_eq!(rig.world_files(), ["case.world"]);
}

#[test]
fn every_question_is_asked_at_each_temperature_as_often_as_the_plan_says() {
    let rig = rig();
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        temperatures: Some(vec![0.0, 0.3]),
        repeats: 2,
        ..plan()
    };
    let records = rig.run(&plan).records;
    let got: Vec<(Option<f64>, u32, &str)> = records
        .iter()
        .map(|r| (r.temperature, r.repeat, r.question.id.as_str()))
        .collect();
    let mut expected = Vec::new();
    for temperature in [0.0, 0.3] {
        for repeat in [1, 2] {
            for id in ["c1", "c2", "c3"] {
                expected.push((Some(temperature), repeat, id));
            }
        }
    }
    assert_eq!(got, expected);

    let asked = rig.asked();
    let sent: Vec<Option<f64>> = asked.iter().map(|(t, _)| *t).collect();
    assert_eq!(sent, [[Some(0.0); 6], [Some(0.3); 6]].concat());
    // A repeat, and another temperature, sends the same prompt.
    for later in [3, 6, 9] {
        assert_eq!(asked[later].1, asked[0].1);
    }
}

#[test]
fn search_only_is_asked_once_and_has_no_temperature() {
    let rig = rig();
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        modes: vec![Mode::SearchOnly],
        temperatures: Some(vec![0.3, 0.6]),
        repeats: 3,
        ..plan()
    };
    let records = rig.run(&plan).records;
    assert_eq!(ids(&records), ["c1", "c2", "c3"]);
    for record in &records {
        assert_eq!((record.temperature, record.repeat), (None, 1));
    }
    assert!(rig.asked().is_empty());
}

// Continuing.

#[test]
fn an_interrupted_run_asks_only_what_has_no_record_yet() {
    let rig = rig();
    let whole = rig.run(&plan());
    let asked = rig.asked();
    // Killed while it wrote the second record.
    let text = fs::read_to_string(rig.records_file()).unwrap();
    let first = text.find('\n').unwrap() + 1;
    fs::write(rig.records_file(), &text[..first + 40]).unwrap();

    let continued = rig.run(&plan());
    assert_eq!(rig.asked()[3..], asked[1..]);
    assert_eq!(ids(&continued.records), ["c1", "c2", "c3"]);
    assert_eq!(continued.records[0], whole.records[0]);
    assert_eq!(continued.report.scores[0].asked, 3);
    assert_eq!(
        read_records(&rig.records_file()).unwrap(),
        continued.records
    );
}

#[test]
fn a_run_killed_inside_a_multi_byte_character_continues_from_the_last_whole_line() {
    let rig = rig();
    let whole = rig.run(&plan());
    let asked = rig.asked();
    let bytes = fs::read(rig.records_file()).unwrap();
    let first = bytes.iter().position(|&b| b == b'\n').unwrap() + 1;
    // Killed while it wrote the second record: the cut falls between the first two of the three bytes of a ’.
    let tail = "{\"reply\": \"it’s".as_bytes();
    let cut_at = tail.iter().position(|&b| b == 0xE2).unwrap() + 2;
    let mut killed = bytes[..first].to_vec();
    killed.extend_from_slice(&tail[..cut_at]);
    assert!(std::str::from_utf8(&killed).is_err());
    fs::write(rig.records_file(), &killed).unwrap();

    let continued = rig.run(&plan());
    assert_eq!(continued.records, whole.records);
    assert_eq!(rig.asked()[3..], asked[1..]);
    assert_eq!(read_records(&rig.records_file()).unwrap(), whole.records);
}

#[test]
fn a_model_with_nothing_left_to_ask_is_not_loaded() {
    let rig = rig();
    let first = rig.run(&plan());
    let written = fs::read_to_string(rig.out().join(REPORT_FILE)).unwrap();
    fs::remove_file(rig.out().join(REPORT_FILE)).unwrap();

    assert_eq!(rig.run(&plan()), first);
    assert_eq!(rig.fake.loads(), ["large"]);
    assert_eq!(
        fs::read_to_string(rig.out().join(REPORT_FILE)).unwrap(),
        written
    );

    let both = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into(), "small".into()],
        ..plan()
    };
    let records = rig.run(&both).records;
    assert_eq!(rig.fake.loads(), ["large", "small"]);
    assert_eq!(records[..3], first.records[..]);
    assert_eq!(ids(&records[3..]), ["c1", "c2", "c3"]);
}

#[test]
fn a_run_is_not_continued_over_a_world_that_changed() {
    type Change = fn(&Rig);
    let changes: [(&str, Change); 2] = [
        ("facts", |rig| {
            let path = rig.folder.join("facts.json");
            let text = fs::read_to_string(&path).unwrap();
            fs::write(&path, text.replace("black stilts", "white stilts")).unwrap();
        }),
        ("c2", |rig| {
            let mut changed = questions();
            changed[1]["question"] = json!("Who sits on the throne of Vare?");
            rig.write_questions(&changed);
        }),
    ];
    for (what, change) in changes {
        let rig = rig();
        rig.run(&plan());
        let before = fs::read(rig.records_file()).unwrap();
        change(&rig);
        // A second model is still to be asked, but not about another World.
        let both = RunPlan {
            aids: Vec::new(),
            building_only: false,
            models: vec!["large".into(), "small".into()],
            ..plan()
        };
        let error = rig.try_run(&both).unwrap_err();
        assert!(matches!(error, BenchError::World(_)), "{what}: {error:?}");
        assert!(error.to_string().contains("case"), "{what}: {error}");
        assert_eq!(error.to_string().contains("c2"), what == "c2", "{error}");
        assert_eq!(rig.fake.loads(), ["large"], "{what}");
        assert_eq!(fs::read(rig.records_file()).unwrap(), before, "{what}");
    }
}

#[test]
fn a_question_added_later_is_asked_on_its_own() {
    let rig = rig();
    rig.run(&plan());
    let mut more = questions();
    more.as_array_mut().unwrap().push(question("c4"));
    rig.write_questions(&more);
    assert_eq!(ids(&rig.run(&plan()).records), ["c1", "c2", "c3", "c4"]);
    assert_eq!(rig.asked().len(), 4);
}

#[test]
fn a_broken_line_inside_the_records_is_an_error_and_is_kept() {
    let rig = rig();
    rig.run(&plan());
    let text = fs::read_to_string(rig.records_file()).unwrap();
    let broken = text.replacen("{\"world\"", "{world", 1);
    assert_ne!(broken, text);
    fs::write(rig.records_file(), &broken).unwrap();
    let error = rig.try_run(&plan()).unwrap_err();
    assert!(matches!(error, BenchError::Json(..)), "{error:?}");
    assert_eq!(fs::read_to_string(rig.records_file()).unwrap(), broken);
}

// Failures.

#[test]
fn a_crash_is_recorded_and_the_run_goes_on_with_the_model_loaded_again() {
    let rig = rig();
    rig.fake.push_reply(Scripted::Crash);
    let output = rig.run(&plan());
    assert_eq!(ids(&output.records), ["c1", "c2", "c3"]);
    let crashed = &output.records[0];
    let error = crashed.error.as_deref().unwrap();
    assert!(error.contains("inference engine stopped"), "{error}");
    assert!(!crashed.correct());
    assert_eq!(crashed.reasons(), [format!("no reply: {error}")]);
    assert_eq!(crashed.reply, "");
    assert!(crashed.setup.is_some());
    assert!(output.records[1..].iter().all(|r| r.error.is_none()));
    assert_eq!(rig.asked().len(), 3, "the question is not asked twice");
    assert_eq!(rig.fake.loads(), ["large", "large"]);
    assert_eq!(output.report.scores[0].no_reply, 1);

    // Continued, the failure stands.
    assert_eq!(rig.run(&plan()).records, output.records);
    assert_eq!(rig.asked().len(), 3);
}

#[test]
fn a_reply_over_the_time_limit_is_cut_off_and_recorded_and_the_run_goes_on() {
    let rig = rig();
    let long = ["Ilse"; 40].join(" ");
    rig.fake.push_reply(Scripted::Slow {
        text: long.clone(),
        per_token: Duration::from_millis(50),
    });
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        reply_limit: Duration::from_millis(300),
        ..plan()
    };
    let output = rig.run(&plan);
    assert_eq!(ids(&output.records), ["c1", "c2", "c3"]);
    let late = &output.records[0];
    assert_eq!(late.error.as_deref(), Some("timed out after 0.3 s"));
    assert!(!late.correct());
    assert_eq!(late.reasons(), ["no reply: timed out after 0.3 s"]);
    assert!(long.starts_with(late.reply.trim()) && late.reply.len() < long.len());
    assert!(late.cited.is_empty() && late.failures.is_empty() && late.invented.is_empty());
    assert!(output.records[1..].iter().all(|r| r.error.is_none()));
    // The model is still there, so it is not loaded again.
    assert_eq!(rig.fake.loads(), ["large"]);
    assert_eq!(output.report.scores[0].no_reply, 1);
}

#[test]
fn a_model_that_does_not_come_back_stops_the_run_which_can_be_continued() {
    let rig = rig();
    rig.fake.push_reply(Scripted::Reply("Ilse.".into()));
    rig.fake.push_reply(Scripted::Crash);
    rig.fake.push_load(FakeLoad::Ok);
    rig.fake.push_load(FakeLoad::Crash);
    let error = rig.try_run(&plan()).unwrap_err();
    assert!(
        matches!(&error, BenchError::NotLoaded { model, reason: Some(Unavailable::LoadCrashed { .. }) } if model == "large"),
        "{error:?}"
    );
    // The reply that crashed is recorded too.
    let saved = read_records(&rig.records_file()).unwrap();
    assert_eq!(ids(&saved), ["c1", "c2"]);
    assert!(saved[1].error.is_some());
    assert_eq!(rig.fake.loaded(), None);

    // The lock is free again, too.
    let records = rig.run(&plan()).records;
    assert_eq!(ids(&records), ["c1", "c2", "c3"]);
    assert_eq!(records[..2], saved[..]);
    assert_eq!(rig.asked().len(), 3);
}

#[test]
fn a_model_that_does_not_load_stops_the_run_and_no_other_answers_in_its_place() {
    let missing = rig();
    missing.fake.push_load(FakeLoad::Missing("Big.gguf".into()));
    let full = rig();
    // Enough for the small tier only.
    full.fake.set_free("fake:Test GPU", 5000 * MIB);
    for (rig, loads) in [(&missing, vec!["large"]), (&full, vec![])] {
        let error = rig.try_run(&plan()).unwrap_err();
        assert!(
            matches!(&error, BenchError::NotLoaded { model, reason: Some(_) } if model == "large"),
            "{error:?}"
        );
        assert!(error.to_string().contains("large"), "{error}");
        assert_eq!(rig.fake.loads(), loads);
        assert!(rig.asked().is_empty());
    }
}

#[test]
fn a_run_that_fails_with_a_model_loaded_leaves_no_model_loaded() {
    let rig = rig();
    // The model answers the first question, then the engine dies; it does not start again.
    rig.fake.push_reply(Scripted::Reply("Ilse.".into()));
    rig.fake.push_reply(Scripted::Crash);
    rig.fake.push_load(FakeLoad::Ok);
    rig.fake
        .push_load(FakeLoad::Fail("the engine does not start again".into()));
    let error = rig.try_run(&plan()).unwrap_err();
    assert!(
        matches!(&error, BenchError::NotLoaded { model, .. } if model == "large"),
        "{error:?}"
    );
    assert_eq!(rig.fake.loaded(), None);
    assert_eq!(rig.fake.loads(), ["large", "large"]);
}

// One run at a time.

#[test]
fn a_second_run_is_refused_while_one_is_running() {
    let first = rig();
    let second = rig();
    let shared = Models {
        lock_file: first.models().lock_file,
        ..second.models()
    };
    let start_second = || {
        run(
            &shared,
            std::slice::from_ref(&second.folder),
            &plan(),
            &second.out(),
        )
    };
    first.fake.push_reply(Scripted::Slow {
        text: ["Ilse"; 60].join(" "),
        per_token: Duration::from_millis(50),
    });
    std::thread::scope(|scope| {
        let running = scope.spawn(|| first.run(&plan()));
        while first.asked().is_empty() {
            assert!(!running.is_finished(), "the first run ended early");
            std::thread::sleep(Duration::from_millis(5));
        }
        let error = start_second().unwrap_err();
        assert!(matches!(error, BenchError::Busy(_)), "{error:?}");
        assert!(second.fake.loads().is_empty());
        assert!(!second.out().exists());
        assert_eq!(running.join().unwrap().records.len(), 3);
    });
    assert_eq!(start_second().unwrap().records.len(), 3);
}

// Only its own World files.

#[test]
fn a_world_file_that_is_already_there_is_neither_opened_nor_replaced() {
    let rig = rig();
    fs::create_dir(rig.out()).unwrap();
    for name in ["case.world", "case-2.world"] {
        fs::write(rig.out().join(name), "a user's World").unwrap();
    }
    assert_eq!(rig.run(&plan()).records.len(), 3);
    for name in ["case.world", "case-2.world"] {
        let text = fs::read_to_string(rig.out().join(name)).unwrap();
        assert_eq!(text, "a user's World", "{name}");
    }
    let nodes = list_nodes(&rig.out().join("case-3.world")).unwrap();
    assert_eq!(nodes.len(), 14);
}

#[test]
fn a_continued_run_generates_its_world_again() {
    // The file of the interrupted run may be half-made.
    let rig = rig();
    rig.run(&plan());
    let first = fs::read(rig.out().join("case.world")).unwrap();
    let small = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["small".into()],
        ..plan()
    };
    rig.run(&small);
    assert_eq!(rig.world_files(), ["case-2.world", "case.world"]);
    assert_eq!(fs::read(rig.out().join("case.world")).unwrap(), first);
    let asked = rig.asked();
    // Its Nodes have the same ids, so the prompts are the same.
    assert_eq!(asked[3..], asked[..3]);
}

#[test]
fn a_folder_given_through_its_parent_names_its_world_file_by_the_folder() {
    let rig = rig();
    // `case/x/..` is `case`, but its final part is `..`, which has no name of its own.
    let via = rig.folder.join("x");
    fs::create_dir(&via).unwrap();
    let output = run(
        &rig.models(),
        std::slice::from_ref(&via.join("..")),
        &plan(),
        &rig.out(),
    )
    .unwrap();
    assert_eq!(output.records.len(), 3);
    assert_eq!(rig.world_files(), ["case.world"]);
    let beside_facts: Vec<String> = fs::read_dir(&rig.folder)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".world"))
        .collect();
    assert!(beside_facts.is_empty(), "{beside_facts:?}");
}

// Mistakes that stop a run before a model is loaded.

#[test]
fn a_plan_that_makes_no_sense_is_refused() {
    let models = |ids: &[&str]| RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: ids.iter().map(|id| id.to_string()).collect(),
        ..plan()
    };
    let modes = |modes: &[Mode]| RunPlan {
        aids: Vec::new(),
        building_only: false,
        modes: modes.to_vec(),
        ..plan()
    };
    let temperatures = |values: &[f64]| RunPlan {
        aids: Vec::new(),
        building_only: false,
        temperatures: Some(values.to_vec()),
        ..plan()
    };
    let none = |repeats, reply_limit| RunPlan {
        aids: Vec::new(),
        building_only: false,
        repeats,
        reply_limit,
        ..plan()
    };
    let cases = [
        models(&[]),
        models(&["large", "huge"]),
        models(&["large", "large"]),
        modes(&[]),
        modes(&[Mode::Full, Mode::Full]),
        temperatures(&[]),
        temperatures(&[0.3, 0.3]),
        temperatures(&[-0.1]),
        temperatures(&[2.1]),
        temperatures(&[f64::NAN]),
        none(0, Duration::from_secs(1)),
        none(1, Duration::ZERO),
    ];
    let rig = rig();
    for plan in &cases {
        let error = rig.try_run(plan).unwrap_err();
        assert!(matches!(error, BenchError::Plan(_)), "{plan:?}: {error:?}");
    }
    let unknown = rig.try_run(&cases[1]).unwrap_err().to_string();
    assert!(unknown.contains("huge"), "{unknown}");
    assert!(rig.fake.loads().is_empty());
    assert!(!rig.out().exists());
}

#[test]
fn two_questions_with_one_id_and_two_worlds_with_one_name_are_refused() {
    let rig = rig();
    rig.write_questions(&json!([question("c1"), question("c2"), question("c1")]));
    let error = rig.try_run(&plan()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    assert!(error.to_string().contains("c1"), "{error}");

    rig.write_questions(&questions());
    let twin = rig.dir.path().join("other").join("case");
    fs::create_dir_all(&twin).unwrap();
    for file in ["facts.json", "questions.json"] {
        fs::copy(rig.folder.join(file), twin.join(file)).unwrap();
    }
    let folders = [rig.folder.clone(), twin];
    let error = run(&rig.models(), &folders, &plan(), &rig.out()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    assert!(error.to_string().contains("case"), "{error}");
    assert!(rig.fake.loads().is_empty());
}

// The setup.

#[test]
fn the_report_states_the_gpu_backend_model_files_and_context_length() {
    let rig = rig();
    let both = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into(), "small".into()],
        ..plan()
    };
    let output = rig.run(&both);
    let written = fs::read_to_string(rig.out().join(REPORT_FILE)).unwrap();
    assert!(
        written.contains(
            "- large: Test GPU, backend vulkan, context 4096 tokens\n  \
             Qwen_Qwen3.5-4B-Q4_K_M.gguf, Qwen3-Embedding-0.6B-Q5_K_M.gguf\n\
             - small: Test GPU, backend vulkan, context 4096 tokens\n  \
             Qwen_Qwen3.5-2B-Q4_K_M.gguf, Qwen3-Embedding-0.6B-Q5_K_M.gguf\n"
        ),
        "{written}"
    );
    // Still from the records alone.
    let rebuilt = report(&read_records(&rig.records_file()).unwrap());
    assert_eq!(rebuilt, output.report);
}

// The opt-in.

#[test]
fn the_real_models_are_refused_without_the_opt_in() {
    let dir = tempfile::tempdir().unwrap();
    // Empty, so that even a wrong gate could load nothing.
    let folder = ModelFolder::new(dir.path().join("ai"));
    for opt_in in [None, Some(""), Some("0"), Some("true")] {
        let refused = real_models(opt_in.map(Into::into), &folder, &dir.path().join("out"));
        assert!(
            matches!(refused, Err(BenchError::NotOptedIn)),
            "{opt_in:?} was accepted"
        );
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

// The temperature sweep.

/// Gives the World of the rig this size class.
fn set_size(rig: &Rig, size: u32, control: bool) {
    let path = rig.folder.join("facts.json");
    let mut facts: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    facts["sizeClass"] = json!(size);
    facts["control"] = json!(control);
    fs::write(&path, facts.to_string()).unwrap();
}

fn try_sweep(rig: &Rig, tiers: &[&str]) -> Result<RunOutput, BenchError> {
    let tiers: Vec<String> = tiers.iter().map(|t| t.to_string()).collect();
    let limit = Duration::from_secs(120);
    sweep(&rig.models(), &rig.folder, &tiers, limit, &rig.out())
}

/// What tells a record from the others of its model.
type Asked = (Mode, Option<f64>, u32, String);

/// What the sweep asks one model, in order.
fn swept() -> Vec<Asked> {
    let mut expected = Vec::new();
    for (temperature, repeats) in [(0.0, 1), (0.3, 3), (0.6, 3)] {
        for mode in [Mode::FactsSupplied, Mode::Full] {
            for repeat in 1..=repeats {
                for id in ["c1", "c2", "c3"] {
                    expected.push((mode, Some(temperature), repeat, id.to_string()));
                }
            }
        }
    }
    expected
}

fn asked_of(records: &[Record], model: &str) -> Vec<Asked> {
    records
        .iter()
        .filter(|r| r.model == model)
        .map(|r| (r.mode, r.temperature, r.repeat, r.question.id.clone()))
        .collect()
}

#[test]
fn the_sweep_asks_each_model_once_at_0_and_three_times_at_0_3_and_0_6_in_both_model_modes() {
    let rig = rig();
    set_size(&rig, 300, false);
    let output = try_sweep(&rig, &["small", "large"]).unwrap();
    assert_eq!(output.records.len(), 84);
    assert_eq!(asked_of(&output.records, "small"), swept());
    assert_eq!(asked_of(&output.records, "large"), swept());
    assert!(output.records.iter().all(|r| r.size_class == Some(300)));
    // Once per model, not once per temperature.
    assert_eq!(rig.fake.loads(), ["small", "large"]);
    assert_eq!(rig.world_files(), ["case.world"]);
}

#[test]
fn the_sweep_reports_the_chosen_temperature_per_model() {
    let rig = rig();
    set_size(&rig, 300, false);
    let output = try_sweep(&rig, &["small", "large"]).unwrap();
    // The fake backend gives every question the same reply, so all temperatures tie.
    let chosen: Vec<(&str, f64)> = output
        .report
        .choices
        .iter()
        .map(|c| (c.model.as_str(), c.temperature))
        .collect();
    assert_eq!(chosen, [("small", 0.0), ("large", 0.0)]);
    let runs: Vec<(usize, usize)> = output.report.choices[0]
        .scores
        .iter()
        .map(|s| (s.runs, s.asked))
        .collect();
    assert_eq!(runs, [(1, 3), (3, 9), (3, 9)]);
    let written = fs::read_to_string(rig.out().join(REPORT_FILE)).unwrap();
    assert!(written.contains("## Temperature"), "{written}");
    let rebuilt = report(&read_records(&rig.records_file()).unwrap());
    assert_eq!(rebuilt, output.report);
}

#[test]
fn a_sweep_continues_what_is_in_the_output_folder() {
    let rig = rig();
    set_size(&rig, 300, false);
    // Facts supplied at 0, which is a part of the sweep.
    let first = rig.run(&plan()).records;
    let records = try_sweep(&rig, &["large"]).unwrap().records;
    assert_eq!(records[..3], first[..]);
    assert_eq!(asked_of(&records, "large"), swept());

    let asked = rig.asked().len();
    assert_eq!(try_sweep(&rig, &["large"]).unwrap().records, records);
    assert_eq!(rig.asked().len(), asked);
    assert_eq!(rig.fake.loads(), ["large", "large"]);
}

#[test]
fn a_sweep_is_refused_on_any_world_but_the_300_node_one() {
    let unsized_world = rig();
    let larger = rig();
    set_size(&larger, 700, false);
    let control = rig();
    set_size(&control, 300, true);
    for rig in [&unsized_world, &larger, &control] {
        let error = try_sweep(rig, &["large"]).unwrap_err();
        assert!(matches!(error, BenchError::World(_)), "{error:?}");
        let text = error.to_string();
        assert!(text.contains("case") && text.contains("300"), "{text}");
        assert!(rig.fake.loads().is_empty());
        assert!(!rig.out().exists());
    }
}

#[test]
fn a_sweep_of_models_that_make_no_sense_is_refused() {
    let rig = rig();
    set_size(&rig, 300, false);
    for tiers in [&[][..], &["huge"], &["large", "large"]] {
        let error = try_sweep(&rig, tiers).unwrap_err();
        assert!(matches!(error, BenchError::Plan(_)), "{tiers:?}: {error:?}");
    }
    assert!(rig.fake.loads().is_empty());
    assert!(!rig.out().exists());
}

// A run after the sweep.

/// Writes a sweep of another World to the records of the rig: two questions in Full mode at 0 and at 0.3 by `large`,
/// best at 0.3, and at 0.6 alone by `small`. With `leaks`, no temperature qualifies.
fn write_sweep(rig: &Rig, leaks: bool) {
    let mut lines = String::new();
    for (model, temperature, correct) in [("large", 0.0, 1), ("large", 0.3, 2), ("small", 0.6, 2)] {
        for i in 0..2 {
            let failures = if i < correct {
                json!([])
            } else {
                json!(["missing fact: Queen Ilse"])
            };
            let leaked = if leaks {
                json!(["DM Secret: ledger"])
            } else {
                json!([])
            };
            let record = json!({
                "world": "sweep", "control": false, "sizeClass": 300, "question": question(&format!("s{i}")),
                "model": model, "generation": model, "mode": "full", "temperature": temperature, "context": [],
                "reply": "A reply.", "cited": [], "failures": failures, "leaks": leaked, "ms": 1000
            });
            lines.push_str(&format!("{record}\n"));
        }
    }
    fs::create_dir_all(rig.out()).unwrap();
    fs::write(rig.records_file(), lines).unwrap();
}

/// The temperatures `model` was asked at about the World of the rig, in Facts supplied and Full.
fn temperatures_of(records: &[Record], model: &str) -> Vec<Option<f64>> {
    records
        .iter()
        .filter(|r| r.world == "case" && r.model == model && r.mode != Mode::SearchOnly)
        .map(|r| r.temperature)
        .collect()
}

#[test]
fn without_temperatures_a_run_uses_the_one_chosen_for_each_model() {
    // Also when none qualifies: the most correct is still named, and the verdict is at it.
    for leaks in [false, true] {
        let rig = rig();
        write_sweep(&rig, leaks);
        let plan = RunPlan {
            aids: Vec::new(),
            building_only: false,
            models: vec!["small".into(), "large".into()],
            modes: vec![Mode::SearchOnly, Mode::FactsSupplied, Mode::Full],
            ..plan()
        };
        let output = rig.run(&plan);
        assert_eq!(temperatures_of(&output.records, "large"), [Some(0.3); 6]);
        // One temperature is no choice.
        assert_eq!(temperatures_of(&output.records, "small"), [Some(0.0); 6]);
        let sent: Vec<Option<f64>> = rig.asked().into_iter().map(|(t, _)| t).collect();
        assert!(
            sent.contains(&Some(0.3)) && !sent.contains(&Some(0.6)),
            "{sent:?}"
        );

        let large: Vec<_> = output
            .report
            .verdicts
            .iter()
            .filter(|v| v.model == "large")
            .collect();
        assert_eq!(large.len(), 1);
        assert_eq!(large[0].temperature, Some(0.3));
        assert_eq!(large[0].worlds, ["sweep", "case"]);

        // Continued, nothing is left.
        assert_eq!(rig.run(&plan).records, output.records);
    }
}

#[test]
fn given_temperatures_win_over_the_chosen_one() {
    let rig = rig();
    write_sweep(&rig, false);
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        temperatures: Some(vec![0.0]),
        ..plan()
    };
    let records = rig.run(&plan).records;
    assert_eq!(temperatures_of(&records, "large"), [Some(0.0); 3]);
}

#[test]
fn without_temperatures_and_without_a_choice_a_run_is_at_0() {
    let rig = rig();
    let records = rig.run(&plan()).records;
    assert_eq!(temperatures_of(&records, "large"), [Some(0.0); 3]);
}
