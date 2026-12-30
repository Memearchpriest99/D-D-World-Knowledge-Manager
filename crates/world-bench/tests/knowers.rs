//! Who knows each DM Secret of a benchmark World (ADR 0034, secrets-and-knowers ticket 09), through the crate's public
//! operations and over the fake backend.
//!
//! A Node in `facts.json` has either `secrets` (one text, known by nobody) or `secretList`: entries of a `text` and an
//! optional `knownBy`, the keys of the Nodes that know it. An error counts the entries from 1: `secret 2`.
use crate::common::{backend, tiers, tiny, tiny_facts};
use std::fs;
use std::path::{Path, PathBuf};

use inference::{Ai, AiState, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    check, export, run, BenchError, Mode, Models, Record, RunPlan, BENCH_KIND, BUILD_KIND,
    PROMPTS_FILE,
};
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
    /// The messages of every request for a reply, in order.
    sent: Vec<Vec<String>>,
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
    let sent = fake
        .requests()
        .into_iter()
        .filter(|r| r.kind == BENCH_KIND || r.kind == BUILD_KIND)
        .map(|r| r.messages.into_iter().map(|m| m.content).collect())
        .collect();
    Ran {
        world: out.join(format!("{name}.world")),
        records,
        sent,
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

// Knowers stay out of everything else.

#[test]
fn the_lore_of_a_node_lists_each_secret_and_no_knower() {
    let found = check(&knowers(), &tiers()).unwrap();
    assert_eq!(
        found.questions[0].needed[0].entry,
        "[1] Duke Corvin (Person)\nHook: A soft-spoken ruler.\nDM Secrets: He is a changeling.\n\
         DM Secrets: He owes the tide a debt.\nDM Secrets: He never sleeps."
    );
}

#[test]
fn the_prompts_and_lore_of_the_tiny_world_are_unchanged() {
    let entry = |secret: &str| {
        format!(
            "[3] Queen Ilse (Person)\nHook: A patient ruler who never sails.\n{secret}Edges:\n\
             - Queen Ilse rules Vare [1]\n\
             - Queen Ilse funds The Night Market [9] (rumor)\n\
             - King Aldric [4] betrothed to Queen Ilse (past, rumor)\n\
             - Queen Ilse guards The Old Beacon [10] (since Highsun 405) \
             (known only to The Salt Guild [5], Mirren [7])"
        )
    };
    let without = entry("");
    let with = entry("DM Secrets: A drowned bell lies beneath her palace.\n");

    let found = check(&tiny(), &tiers()).unwrap();
    // q001 has secrets off and q005 has them on. Both need Queen Ilse alone.
    assert_eq!(found.questions[0].needed[0].entry, without);
    assert_eq!(found.questions[4].needed[0].entry, with);

    let dir = tempfile::tempdir().unwrap();
    let prompts = export(&[tiny()], &dir.path().join("out")).unwrap();
    let (off, on) = (&prompts[0], &prompts[4]);
    assert_eq!(
        (off.id.as_str(), on.id.as_str()),
        ("tiny/q001", "tiny/q005")
    );
    assert!(off.text.contains(&without), "{}", off.text);
    assert!(!off.text.contains("DM Secrets: "), "{}", off.text);
    assert!(on.text.contains(&with), "{}", on.text);
    // The World Rule in the system message.
    assert!(
        on.text
            .contains("DM Secrets: The lost names are kept in a ledger."),
        "{}",
        on.text
    );
}

#[test]
fn knowers_change_no_prompt_no_review_and_no_score() {
    let (plain_dir, known_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let questions = questions_of(&tiny());
    let plain = write_case(&plain_dir, &tiny_facts(), &questions);
    let known = write_case(&known_dir, &tiny_with_knowers(), &questions);

    let reviews = [&plain, &known].map(|folder| check(folder, &tiers()).unwrap());
    assert_eq!(reviews[0], reviews[1]);
    assert_eq!(reviews[0].to_string(), reviews[1].to_string());

    let exported = [(&plain_dir, &plain), (&known_dir, &known)].map(|(dir, folder)| {
        let out = dir.path().join("exported");
        export(std::slice::from_ref(folder), &out).unwrap();
        fs::read_to_string(out.join(PROMPTS_FILE)).unwrap()
    });
    assert_eq!(exported[0], exported[1]);

    // A leak in every reply to a question, so that the telltales are compared too.
    let replies = ["Queen Ilse [3] keeps a drowned bell."; 10];
    let plain = run_in(&plain_dir, &plain, &replies);
    let known = run_in(&known_dir, &known, &replies);
    assert_eq!(plain.sent.len(), 10, "six questions and four tasks");
    assert_eq!(plain.sent, known.sent);
    assert_eq!(plain.records[0].leaks, ["DM Secret: drowned bell"]);
    // Only the facts file and the clock differ.
    let scored = |ran: &Ran| -> Vec<Record> {
        let records = ran.records.iter().cloned();
        records
            .map(|record| Record {
                facts_hash: String::new(),
                ms: 0,
                ..record
            })
            .collect()
    };
    assert_eq!(scored(&plain), scored(&known));

    // The two Worlds do differ in what they hold.
    let ilse = |ran: &Ran| secrets_in(&ran.world).remove(0);
    let secret = "A drowned bell lies beneath her palace.";
    assert_eq!(ilse(&plain), node("Queen Ilse", &[(secret, &[])]));
    assert_eq!(
        ilse(&known),
        node(
            "Queen Ilse",
            &[(secret, &["King Aldric", "The Night Market"])]
        )
    );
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
fn about_corvin(id: &str, secrets: bool) -> Value {
    json!({ "id": id, "type": "direct", "secrets": secrets, "question": "What does Duke Corvin own?",
            "facts": [["Grey Inn"]], "cite": ["corvin"],
            "needs": ["corvin", "watch", "inn", "ford", "gate", "well"] })
}

#[test]
fn a_secret_link_is_printed_as_a_plain_edge_and_only_with_secrets_on() {
    let dir = tempfile::tempdir().unwrap();
    let questions = json!([about_corvin("q001", false), about_corvin("q002", true)]);
    let folder = write_case(&dir, &linked(), &questions.to_string());

    let found = check(&folder, &tiers()).unwrap();

    let edges = |question: usize, node: usize| -> Vec<&str> {
        let entry = &found.questions[question].needed[node].entry;
        entry.lines().filter(|l| l.starts_with("- ")).collect()
    };
    let owns = "- Duke Corvin owns The Grey Inn [5] (known only to Lady Ysra [3])";
    let mut with = edges(1, 0);
    with.sort();
    assert_eq!(
        with,
        [
            "- Duke Corvin is mentioned The Night Watch [1]",
            "- Duke Corvin is mentioned The Old Mill [4]",
            owns,
        ]
    );
    // The other end lists it the same way.
    assert_eq!(
        edges(1, 1),
        ["- Duke Corvin [9] is mentioned The Night Watch"]
    );
    assert_eq!(edges(0, 0), [owns]);
    assert_eq!(edges(0, 1), [] as [&str; 0]);
}

#[test]
fn a_reply_cannot_cite_who_knows_a_secret_link() {
    let dir = tempfile::tempdir().unwrap();
    let questions = json!([about_corvin("q001", true)]);
    let folder = write_case(&dir, &linked(), &questions.to_string());

    let reply = "Duke Corvin [9] owns the Grey Inn, as Lady Ysra [3] and Silas [2] know.";
    let record = run_in(&dir, &folder, &[reply]).records.remove(0);

    assert!(!record.context.contains(&"silas".to_string()));
    assert_eq!(record.reply, reply);
    let mut cited = record.cited;
    cited.sort();
    // Lady Ysra is the Audience of an ordinary Edge, which the lore does name.
    assert_eq!(cited, ["corvin", "ysra"]);
}
