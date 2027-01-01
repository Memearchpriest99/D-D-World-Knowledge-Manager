//! Who knows each DM Secret of a benchmark World (ADR 0034, secrets-and-knowers ticket 09), through the crate's public
//! operations and over the fake backend.
//!
//! A Node in `facts.json` has either `secrets` (one text, known by nobody) or `secretList`: entries of a `text` and an
//! optional `knownBy`. Here `knownBy` is the older list of keys, whose Nodes are hiding the secret; `levels.rs` has the
//! form with a scope. An error counts the entries from 1: `secret 2`.
use crate::common::{backend, tiers, tiny, tiny_facts};
use std::fs;
use std::path::{Path, PathBuf};

use inference::{Ai, AiState, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{check, export, run, BenchError, Mode, Models, Record, RunPlan};
use world_engine::list_nodes;

/// The small fixture World whose secrets have knowers.
fn knowers() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/knowers")
}

/// Writes a World folder `case` in `dir`.
fn write_case(dir: &TempDir, facts: &Value, questions: &str) -> PathBuf {
    let folder = dir.path().join("case");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
    fs::write(folder.join("questions.json"), questions).unwrap();
    folder
}

fn questions_of(folder: &Path) -> String {
    fs::read_to_string(folder.join("questions.json")).unwrap()
}

/// What a run over the fake backend left behind.
struct Ran {
    /// The generated World file.
    world: PathBuf,
    records: Vec<Record>,
}

/// Runs the World in Facts supplied, into `dir`. Each of `replies` answers one question or building task.
fn run_in(dir: &TempDir, folder: &Path, replies: &[&str]) -> Ran {
    let fake = backend();
    let settings_file = dir.path().join("ai-settings.json");
    // The first load asks the model a self-test, which would take a scripted reply.
    let ai = Ai::new(fake.clone(), tiers(), settings_file.clone());
    assert_eq!(ai.start().state, AiState::Ready);
    for reply in replies {
        fake.push_reply(Scripted::Reply(reply.to_string()));
    }
    let models = Models {
        backends: vec![fake.clone()],
        tiers: tiers(),
        settings_file,
        lock_file: dir.path().join("run.lock"),
    };
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into()],
        modes: vec![Mode::FactsSupplied],
        ..RunPlan::default()
    };
    let out = dir.path().join("out");
    let records = run(&models, &[folder.to_path_buf()], &plan, &out)
        .unwrap()
        .records;
    let name = folder.file_name().unwrap().to_str().unwrap();
    Ran {
        world: out.join(format!("{name}.world")),
        records,
    }
}

/// A Node's title, and each of its secrets with the titles of its knowers.
type NodeSecrets = (String, Vec<(String, Vec<String>)>);

/// The Nodes of a World file that have secrets, read back through the engine.
fn secrets_in(world: &Path) -> Vec<NodeSecrets> {
    let mut nodes = list_nodes(world).unwrap();
    nodes.sort_by_key(|n| n.id);
    nodes
        .into_iter()
        .filter(|n| !n.secrets.is_empty())
        .map(|n| {
            let secrets = n.secrets.into_iter().map(|s| {
                let known_by = s.known_by.expect("the DM reads who knows a secret");
                let knowers = known_by.knowers.into_iter().map(|k| k.title).collect();
                (s.text, knowers)
            });
            (n.title, secrets.collect())
        })
        .collect()
}

/// One Node's expected secrets, in the shape of `secrets_in`.
fn node(title: &str, secrets: &[(&str, &[&str])]) -> NodeSecrets {
    let secrets = secrets.iter().map(|(text, knowers)| {
        let knowers = knowers.iter().map(|k| k.to_string()).collect();
        (text.to_string(), knowers)
    });
    (title.to_string(), secrets.collect())
}

/// A World of Corvin, with these fields added, and Silas.
fn corvin_with(fields: Value) -> Value {
    let mut corvin = json!({ "key": "corvin", "title": "Duke Corvin", "hook": "A ruler." });
    for (field, value) in fields.as_object().unwrap() {
        corvin[field.as_str()] = value.clone();
    }
    json!({ "name": "Case", "nodes": [corvin, { "key": "silas", "title": "Silas" }] })
}

/// The secrets of the World generated from these facts.
fn built(facts: &Value) -> Vec<NodeSecrets> {
    let dir = tempfile::tempdir().unwrap();
    // A World file is only generated for a question to ask.
    let questions = json!([{ "id": "c1", "type": "unanswerable", "question": "Who forged the crown?",
                             "answerable": false }]);
    let folder = write_case(&dir, facts, &questions.to_string());
    secrets_in(&run_in(&dir, &folder, &[]).world)
}

/// Asserts that both `export` (which reads a folder as `run` does) and `check` refuse these facts, naming `parts`.
fn assert_refused(facts: &Value, parts: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let folder = write_case(&dir, facts, "[]");
    let out = dir.path().join("out");
    for error in [
        export(std::slice::from_ref(&folder), &out).unwrap_err(),
        check(&folder, &tiers()).unwrap_err(),
    ] {
        assert!(matches!(error, BenchError::World(_)), "{error:?}");
        let text = error.to_string();
        for part in parts {
            assert!(text.contains(part), "no {part:?} in {text}");
        }
    }
    assert!(!out.exists(), "a refused World leaves nothing behind");
}

/// The tiny fixture's facts with each `secrets` text moved to a `secretList` of one entry with knowers.
fn tiny_with_knowers() -> Value {
    let mut facts = tiny_facts();
    let mut moved = 0;
    for node in facts["nodes"].as_array_mut().unwrap() {
        let fields = node.as_object_mut().unwrap();
        if let Some(text) = fields.remove("secrets") {
            let list = json!([{ "text": text, "knownBy": ["night_market", "aldric"] }]);
            fields.insert("secretList".into(), list);
            moved += 1;
        }
    }
    assert_eq!(moved, 2, "Queen Ilse and the World Rule");
    facts
}

// Building the World.

#[test]
fn the_fixture_world_has_each_secret_with_its_knowers() {
    let dir = tempfile::tempdir().unwrap();
    let ran = run_in(&dir, &knowers(), &[]);
    assert_eq!(
        secrets_in(&ran.world),
        [
            node(
                "Duke Corvin",
                &[
                    // Silas comes after the Duke in the file, and the Duke knows his own secret.
                    ("He is a changeling.", &["Duke Corvin", "Silas"]),
                    ("He owes the tide a debt.", &[]),
                    ("He never sleeps.", &[]),
                ]
            ),
            node("Silas", &[("He forged his own pardon.", &[])]),
        ]
    );
}

#[test]
fn the_fixture_world_passes_the_check() {
    let found = check(&knowers(), &tiers()).unwrap();
    assert_eq!(found.problems, []);
}

#[test]
fn a_single_secrets_text_is_one_secret_that_nobody_knows() {
    let dir = tempfile::tempdir().unwrap();
    let ran = run_in(&dir, &tiny(), &[]);
    assert_eq!(
        secrets_in(&ran.world),
        [
            node(
                "Queen Ilse",
                &[("A drowned bell lies beneath her palace.", &[])]
            ),
            node(
                "The Tide Takes Names",
                &[("The lost names are kept in a ledger.", &[])]
            ),
        ]
    );
    // It is not split at its lines, and a blank one is still no secret.
    assert_eq!(
        built(&corvin_with(json!({ "secrets": "One.\nTwo." }))),
        [node("Duke Corvin", &[("One.\nTwo.", &[])])]
    );
    assert_eq!(built(&corvin_with(json!({ "secrets": "  " }))), []);
}

// Refusals.

#[test]
fn the_check_names_every_unknown_knower_along_with_the_other_problems() {
    let facts = corvin_with(json!({ "secretList": [
        { "text": "He is a changeling.", "knownBy": ["silas", "ysra"] },
        { "text": "He owes the tide a debt.", "knownBy": ["odo"] }
    ] }));
    let questions = json!([{ "id": "c1", "type": "secret", "secrets": true,
        "question": "What is Duke Corvin hiding?", "facts": [["werewolf"]], "cite": ["corvin"] }]);
    let dir = tempfile::tempdir().unwrap();
    let folder = write_case(&dir, &facts, &questions.to_string());

    let problems = check(&folder, &tiers()).unwrap().problems;

    // The World's problems come first. The third is the question's: no Node states its fact.
    assert_eq!(problems.len(), 3, "{problems:?}");
    for (problem, parts) in problems.iter().zip([
        ["corvin", "secret 1", "ysra", "no Node has that key"],
        ["corvin", "secret 2", "odo", "no Node has that key"],
    ]) {
        assert_eq!(problem.question, None, "{problem:?}");
        for part in parts {
            assert!(
                problem.reason.contains(part),
                "no {part:?} in {}",
                problem.reason
            );
        }
        assert!(!problem.reason.contains("silas"), "{}", problem.reason);
    }
    assert_eq!(problems[2].question.as_deref(), Some("c1"));
    assert!(problems[2].reason.contains("werewolf"), "{problems:?}");

    // A check that went through does not let the World be used.
    let error = export(&[folder], &dir.path().join("out")).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    let text = error.to_string();
    for part in ["corvin", "secret 1", "ysra", "no Node has that key"] {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
}

#[test]
fn a_knower_named_twice_on_one_secret_is_refused() {
    let twice = json!({ "secretList": [
        { "text": "He is a changeling.", "knownBy": ["silas"] },
        { "text": "He owes the tide a debt.", "knownBy": ["silas", "corvin", "silas"] }
    ] });
    assert_refused(&corvin_with(twice), &["corvin", "secret 2", "silas"]);

    // On two secrets it is no repeat.
    let once_each = json!({ "secretList": [
        { "text": "He is a changeling.", "knownBy": ["silas"] },
        { "text": "He owes the tide a debt.", "knownBy": ["silas"] }
    ] });
    assert_eq!(
        built(&corvin_with(once_each)),
        [node(
            "Duke Corvin",
            &[
                ("He is a changeling.", &["Silas"]),
                ("He owes the tide a debt.", &["Silas"]),
            ]
        )]
    );
}

#[test]
fn a_blank_secret_in_the_list_is_refused() {
    for blank in ["", " \n\t"] {
        let list = json!({ "secretList": [
            { "text": "He is a changeling." },
            { "text": blank, "knownBy": ["silas"] }
        ] });
        assert_refused(&corvin_with(list), &["corvin", "secret 2", "blank"]);
    }
}

#[test]
fn a_node_with_both_forms_is_refused() {
    let both = json!({ "secrets": "He is a changeling.",
                       "secretList": [{ "text": "He owes the tide a debt." }] });
    // The entry at fault is the single text, so the message names the two fields.
    assert_refused(&corvin_with(both), &["corvin", "secrets", "secretList"]);
}

#[test]
fn a_misspelled_or_missing_field_of_a_secret_is_refused() {
    // Taken for a missing list, a misspelled `knownBy` would mean that nobody knows.
    for (secret, field) in [
        (
            json!({ "text": "He never sleeps.", "knowers": ["silas"] }),
            "knowers",
        ),
        (json!({ "knownBy": ["silas"] }), "text"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let facts = corvin_with(json!({ "secretList": [secret] }));
        let folder = write_case(&dir, &facts, "[]");
        let error = export(&[folder], &dir.path().join("out")).unwrap_err();
        assert!(matches!(error, BenchError::Json(..)), "{error:?}");
        assert!(error.to_string().contains(field), "{error}");
    }
}

// What the prompts say about who knows a secret.

#[test]
fn the_lore_of_a_node_lists_each_secret_with_who_knows_it() {
    let found = check(&knowers(), &tiers()).unwrap();
    assert_eq!(
        found.questions[0].needed[0].entry,
        "[1] Duke Corvin (Person)\nHook: A soft-spoken ruler.\n\
         DM Secrets (secret, hidden by Duke Corvin [1], Silas [2]): He is a changeling.\n\
         DM Secrets (known to nobody in the World): He owes the tide a debt.\n\
         DM Secrets (known to nobody in the World): He never sleeps."
    );
}

#[test]
fn the_prompts_and_lore_of_the_tiny_world_hold_its_secrets() {
    let entry = "[3] Queen Ilse (Person)\nHook: A patient ruler who never sails.\n\
         DM Secrets (known to nobody in the World): A drowned bell lies beneath her palace.\nEdges:\n\
         - Queen Ilse rules Vare [1]\n\
         - Queen Ilse funds The Night Market [9] (rumor)\n\
         - King Aldric [4] betrothed to Queen Ilse (past, rumor)\n\
         - Queen Ilse guards The Old Beacon [10] (since Highsun 405) \
         (known only to The Salt Guild [5], Mirren [7])";

    let found = check(&tiny(), &tiers()).unwrap();
    // Both need Queen Ilse alone. Only q005 is marked as asked with secrets on, which changes nothing.
    assert_eq!(found.questions[0].needed[0].entry, entry);
    assert_eq!(found.questions[4].needed[0].entry, entry);

    let dir = tempfile::tempdir().unwrap();
    let prompts = export(&[tiny()], &dir.path().join("out")).unwrap();
    for (place, id) in [(0, "tiny/q001"), (4, "tiny/q005")] {
        let prompt = &prompts[place];
        assert_eq!(prompt.id, id);
        assert!(prompt.text.contains(entry), "{}", prompt.text);
        // The World Rule in the system message.
        let rule =
            "DM Secrets (known to nobody in the World): The lost names are kept in a ledger.";
        assert!(prompt.text.contains(rule), "{}", prompt.text);
    }
}

#[test]
fn who_knows_a_secret_is_told_in_the_prompt_and_can_be_cited() {
    let dir = tempfile::tempdir().unwrap();
    let folder = write_case(&dir, &tiny_with_knowers(), &questions_of(&tiny()));
    let known = "DM Secrets (secret, hidden by King Aldric [4], The Night Market [9])";

    let prompts = export(std::slice::from_ref(&folder), &dir.path().join("exported")).unwrap();
    for text in [
        // Queen Ilse's own, and the World Rule's in the system message.
        "A drowned bell lies beneath her palace.",
        "The lost names are kept in a ledger.",
    ] {
        let told = format!("{known}: {text}");
        assert!(prompts[0].text.contains(&told), "{}", prompts[0].text);
    }

    let reply =
        "Queen Ilse [3] keeps a drowned bell, as King Aldric [4] and the Night Market [9] know.";
    let record = run_in(&dir, &folder, &[reply]).records.remove(0);
    let mut cited = record.cited;
    cited.sort();
    assert_eq!(cited, ["aldric", "ilse", "night_market"]);
}

#[test]
fn who_knows_a_world_rules_secret_can_be_cited() {
    // No lore entry names Silas: the question needs as many Nodes as a prompt holds.
    let filler = ["gate", "well", "ford", "inn", "mill", "watch"];
    let mut nodes: Vec<Value> = filler
        .iter()
        .map(|key| json!({ "key": key, "title": format!("The {key}") }))
        .collect();
    nodes.push(json!({ "key": "silas", "title": "Silas" }));
    nodes.push(
        json!({ "key": "rule", "title": "No spellcasting", "labels": ["World Rules"],
        "secretList": [{ "text": "Relics are bones.", "knownBy": ["silas"] }] }),
    );
    let facts = json!({ "name": "Case", "nodes": nodes });
    let question = json!({ "id": "q001", "type": "direct", "question": "Who knows what relics are?",
        "facts": [["Silas"]], "cite": ["silas"], "needs": filler });
    let dir = tempfile::tempdir().unwrap();
    let folder = write_case(&dir, &facts, &json!([question]).to_string());

    let record = run_in(&dir, &folder, &["Silas [7] does."])
        .records
        .remove(0);

    assert!(!record.context.contains(&"silas".to_string()));
    assert_eq!(record.cited, ["silas"]);
}

/// A World whose Duke has two secret links, to the Night Watch (Silas knows) and to the Old Mill (nobody knows), and an
/// Edge to the Grey Inn that only Lady Ysra knows. The Duke is last in the file: a mention links only to a Node that is
/// there when it is written, and the ids follow the file.
fn linked() -> Value {
    json!({ "name": "Case", "nodes": [
        { "key": "watch", "title": "The Night Watch" },
        { "key": "silas", "title": "Silas" },
        { "key": "ysra", "title": "Lady Ysra" },
        { "key": "mill", "title": "The Old Mill" },
        { "key": "inn", "title": "The Grey Inn" },
        { "key": "ford", "title": "The Ford" },
        { "key": "gate", "title": "The Gate" },
        { "key": "well", "title": "The Well" },
        { "key": "corvin", "title": "Duke Corvin", "secretList": [
            { "text": "He pays @[The Night Watch](node:1).", "knownBy": ["silas"] },
            { "text": "He burned @[The Old Mill](node:4)." }
        ] }
    ], "edges": [
        { "source": "corvin", "target": "inn", "predicate": "owns", "audiences": ["ysra"] }
    ] })
}

/// A question about the Duke. It needs as many Nodes as a prompt holds, so no other Node is in the lore.
fn about_corvin() -> Value {
    json!({ "id": "q001", "type": "direct", "question": "What does Duke Corvin own?",
            "facts": [["Grey Inn"]], "cite": ["corvin"],
            "needs": ["corvin", "watch", "inn", "ford", "gate", "well"] })
}

#[test]
fn a_secret_link_says_who_knows_it_as_its_secret_does() {
    let dir = tempfile::tempdir().unwrap();
    let questions = json!([about_corvin()]);
    let folder = write_case(&dir, &linked(), &questions.to_string());

    let found = check(&folder, &tiers()).unwrap();

    let edges = |node: usize| -> Vec<&str> {
        let entry = &found.questions[0].needed[node].entry;
        entry.lines().filter(|l| l.starts_with("- ")).collect()
    };
    let owns = "- Duke Corvin owns The Grey Inn [5] (known only to Lady Ysra [3])";
    let mut listed = edges(0);
    listed.sort();
    assert_eq!(
        listed,
        [
            "- Duke Corvin is mentioned The Night Watch [1] (secret, hidden by Silas [2])",
            "- Duke Corvin is mentioned The Old Mill [4] (known to nobody in the World)",
            owns,
        ]
    );
    // The other end lists it the same way.
    assert_eq!(
        edges(1),
        ["- Duke Corvin [9] is mentioned The Night Watch (secret, hidden by Silas [2])"]
    );
}

#[test]
fn a_reply_can_cite_who_knows_a_secret_link() {
    let dir = tempfile::tempdir().unwrap();
    let questions = json!([about_corvin()]);
    let folder = write_case(&dir, &linked(), &questions.to_string());

    let reply = "Duke Corvin [9] owns the Grey Inn, as Lady Ysra [3] and Silas [2] know.";
    let record = run_in(&dir, &folder, &[reply]).records.remove(0);

    assert!(!record.context.contains(&"silas".to_string()));
    assert_eq!(record.reply, reply);
    let mut cited = record.cited;
    cited.sort();
    // Silas knows a secret link and Lady Ysra an ordinary Edge. The lore names both.
    assert_eq!(cited, ["corvin", "silas", "ysra"]);
}
