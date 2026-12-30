//! Who knows each Node, secret and Edge of a benchmark World, and whether they are hiding it (ADR 0034, known-by ticket
//! 11), through the crate's public operations and over the fake backend.
//!
//! In `facts.json` a Node, an entry of `secretList` and an Edge may have `knownBy`:
//! `{ "scope": "some", "beingHidden": true, "knowers": ["silas"] }`. The scope is `everyone`, `some` or `nobody`, and the
//! other two fields may be left out. Whatever has no `knownBy` in this form is read by the rules of the upgrade to
//! schema 19.
use crate::common::{backend, tiers};
use std::fs;
use std::path::{Path, PathBuf};

use inference::{Ai, AiState, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{check, export, run, BenchError, Mode, Models, Record, RunPlan};
use world_engine::{edge_known_by_of_node, edges_of_node, list_labels, list_nodes, KnownBy, Node};

/// Writes a World folder `case` in `dir`.
fn write_case(dir: &TempDir, facts: &Value, questions: &Value) -> PathBuf {
    let folder = dir.path().join("case");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
    fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
    folder
}

/// Runs the World in Facts supplied over the fake backend. Each of `replies` answers one question. Gives the generated
/// World file and the records.
fn run_in(dir: &TempDir, folder: &Path, replies: &[&str]) -> (PathBuf, Vec<Record>) {
    let fake = backend();
    let settings_file = dir.path().join("ai-settings.json");
    // The first load asks the model a self-test, which would take a scripted reply.
    let ai = Ai::new(fake.clone(), tiers(), settings_file.clone());
    assert_eq!(ai.start().state, AiState::Ready);
    for reply in replies {
        fake.push_reply(Scripted::Reply(reply.to_string()));
    }
    let models = Models {
        backends: vec![fake],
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
    (out.join("case.world"), records)
}

/// The World file generated from these facts.
fn built(dir: &TempDir, facts: &Value) -> PathBuf {
    // A World file is only generated for a question to ask.
    let questions = json!([{ "id": "c1", "type": "unanswerable", "question": "Who forged the crown?",
                             "answerable": false }]);
    let folder = write_case(dir, facts, &questions);
    run_in(dir, &folder, &[]).0
}

/// A Known by in short: its level and its knowers' titles, as `Secret: Silas, Lady Ysra`.
fn short(known_by: &KnownBy) -> String {
    let titles: Vec<&str> = known_by.knowers.iter().map(|k| k.title.as_str()).collect();
    if titles.is_empty() {
        format!("{:?}", known_by.level)
    } else {
        format!("{:?}: {}", known_by.level, titles.join(", "))
    }
}

/// The Node of a World file with this title.
fn node_of(world: &Path, title: &str) -> Node {
    let nodes = list_nodes(world).unwrap();
    nodes.into_iter().find(|n| n.title == title).unwrap()
}

/// Who knows the Node with this title.
fn node_level(world: &Path, title: &str) -> String {
    short(&node_of(world, title).known_by.unwrap())
}

/// Each secret of a Node, with who knows it.
fn secret_levels(world: &Path, title: &str) -> Vec<(String, String)> {
    let secrets = node_of(world, title).secrets.into_iter();
    secrets
        .map(|s| (s.text, short(&s.known_by.unwrap())))
        .collect()
}

/// Who knows the Edge with this Predicate that touches the Node.
fn edge_level(world: &Path, title: &str, predicate: &str) -> String {
    let node = node_of(world, title).id;
    let edges = edges_of_node(world, node).unwrap();
    let edge = edges
        .iter()
        .find(|e| e.edge.predicate == predicate)
        .unwrap()
        .edge
        .id;
    let known = edge_known_by_of_node(world, node).unwrap();
    short(&known.iter().find(|k| k.edge_id == edge).unwrap().known_by)
}

fn labels_of(world: &Path, title: &str) -> Vec<String> {
    let labels = node_of(world, title).labels.into_iter();
    labels.map(|l| l.name).collect()
}

/// `(text, level)` pairs in the shape of `secret_levels`.
fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    let pairs = expected.iter();
    pairs.map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn some(being_hidden: bool, knowers: &[&str]) -> Value {
    json!({ "scope": "some", "beingHidden": being_hidden, "knowers": knowers })
}

/// A World with every level on a Node, a secret and an Edge. Knowers may come later in the file than what they know.
fn leveled() -> Value {
    json!({ "name": "Case", "nodes": [
        { "key": "cult", "title": "The Cult", "labels": ["Faction"], "hook": "It meets at low tide.",
          "knownBy": some(true, &["ysra", "silas"]) },
        { "key": "corvin", "title": "Duke Corvin", "labels": ["Person"], "secretList": [
            { "text": "He is a changeling.", "knownBy": some(true, &["silas", "corvin"]) },
            { "text": "He fears bells.", "knownBy": some(false, &["ysra"]) },
            { "text": "He snores.", "knownBy": { "scope": "everyone" } },
            { "text": "He is the last of his line.", "knownBy": { "scope": "nobody" } }
        ] },
        { "key": "silas", "title": "Silas", "knownBy": { "scope": "everyone" } },
        { "key": "ysra", "title": "Lady Ysra" },
        // The being-hidden switch is off unless it is given.
        { "key": "inn", "title": "The Grey Inn", "knownBy": { "scope": "some", "knowers": ["silas"] } },
        { "key": "vault", "title": "The Vault", "knownBy": { "scope": "nobody" } }
    ], "edges": [
        { "source": "corvin", "target": "cult", "predicate": "funds", "knownBy": some(true, &["silas"]) },
        { "source": "corvin", "target": "inn", "predicate": "owns", "knownBy": some(false, &["ysra", "silas"]) },
        { "source": "corvin", "target": "vault", "predicate": "is heir to", "knownBy": { "scope": "nobody" } },
        { "source": "corvin", "target": "ysra", "predicate": "married to", "knownBy": { "scope": "everyone" } },
        { "source": "corvin", "target": "silas", "predicate": "employs" }
    ] })
}

// Building the World.

#[test]
fn each_node_secret_and_edge_has_the_level_its_file_gives() {
    let dir = tempfile::tempdir().unwrap();
    let world = built(&dir, &leveled());

    // The engine names the knowers by id, which follows the file, and not in the order they are listed.
    for (title, level) in [
        ("The Cult", "Secret: Silas, Lady Ysra"),
        ("Duke Corvin", "Public"),
        ("Silas", "Public"),
        ("The Grey Inn", "LittleKnown: Silas"),
        ("The Vault", "Unknown"),
    ] {
        assert_eq!(node_level(&world, title), level, "{title}");
    }
    assert_eq!(
        secret_levels(&world, "Duke Corvin"),
        pairs(&[
            ("He is a changeling.", "Secret: Duke Corvin, Silas"),
            ("He fears bells.", "LittleKnown: Lady Ysra"),
            ("He snores.", "Public"),
            ("He is the last of his line.", "Unknown"),
        ])
    );
    for (predicate, level) in [
        ("funds", "Secret: Silas"),
        ("owns", "LittleKnown: Silas, Lady Ysra"),
        ("is heir to", "Unknown"),
        ("married to", "Public"),
        ("employs", "Public"),
    ] {
        assert_eq!(
            edge_level(&world, "Duke Corvin", predicate),
            level,
            "{predicate}"
        );
    }
}

/// A World in the format from before `knownBy` had a scope, with every case the upgrade to schema 19 has a rule for.
/// The held-out Worlds are such files, and no test may read them.
fn old_format() -> Value {
    json!({ "name": "Case", "sizeClass": 700, "control": false, "nodes": [
        { "key": "corvin", "title": "Duke Corvin", "labels": ["Person"], "secretList": [
            { "text": "He is a changeling.", "knownBy": ["silas", "corvin"] },
            { "text": "He owes the tide a debt." },
            { "text": "He never sleeps.", "knownBy": [] }
        ], "telltales": ["changeling"] },
        { "key": "silas", "title": "Silas", "labels": ["Person"], "secrets": "He forged his own pardon." },
        { "key": "cult", "title": "The Cult", "labels": ["Faction", "Secret"] },
        { "key": "vault", "title": "The Vault", "labels": ["Secret"] },
        // The upgrade takes the Label in any case.
        { "key": "inn", "title": "The Grey Inn", "labels": ["secret", "Dungeon/POI"] },
        { "key": "road", "title": "The Salt Road" }
    ], "edges": [
        // A key listed twice was always allowed on an Edge.
        { "source": "corvin", "target": "cult", "predicate": "funds", "audiences": ["silas", "corvin", "silas"] },
        { "source": "corvin", "target": "inn", "predicate": "owns", "audiences": [] },
        { "source": "corvin", "target": "road", "predicate": "guards" }
    ] })
}

#[test]
fn a_file_from_before_the_field_is_read_by_the_rules_of_the_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let world = built(&dir, &old_format());

    // A secret with knowers is hidden by them, and one without is known to nobody.
    assert_eq!(
        secret_levels(&world, "Duke Corvin"),
        pairs(&[
            ("He is a changeling.", "Secret: Duke Corvin, Silas"),
            ("He owes the tide a debt.", "Unknown"),
            ("He never sleeps.", "Unknown"),
        ])
    );
    assert_eq!(
        secret_levels(&world, "Silas"),
        pairs(&[("He forged his own pardon.", "Unknown")])
    );
    // An Edge with knowers is Little known: the file does not say whether they hide it.
    for (predicate, level) in [
        ("funds", "LittleKnown: Duke Corvin, Silas"),
        ("owns", "Public"),
        ("guards", "Public"),
    ] {
        assert_eq!(
            edge_level(&world, "Duke Corvin", predicate),
            level,
            "{predicate}"
        );
    }
    // The Label is taken off and gives the Node its level. The old format cannot name a Node's knowers, so nobody knows.
    for (title, level, labels) in [
        ("The Cult", "Unknown", &["Faction"][..]),
        ("The Vault", "Unknown", &["Unsorted"]),
        ("The Grey Inn", "Unknown", &["Dungeon/POI"]),
        ("The Salt Road", "Public", &["Unsorted"]),
        ("Duke Corvin", "Public", &["Person"]),
    ] {
        assert_eq!(node_level(&world, title), level, "{title}");
        assert_eq!(labels_of(&world, title), labels, "{title}");
    }
    let labels = list_labels(&world).unwrap();
    assert!(!labels.iter().any(|l| l.name.eq_ignore_ascii_case("secret")));
}

#[test]
fn a_file_from_before_the_field_has_no_known_by_problem() {
    let dir = tempfile::tempdir().unwrap();
    let mut facts = old_format();
    // Without a size class the mix of question types is not checked, and nothing else is left to report.
    facts.as_object_mut().unwrap().remove("sizeClass");
    let folder = write_case(&dir, &facts, &json!([]));
    assert_eq!(check(&folder, &tiers()).unwrap().problems, []);
}

#[test]
fn the_two_forms_mix_in_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let world = built(
        &dir,
        &json!({ "name": "Case", "nodes": [
            { "key": "corvin", "title": "Duke Corvin", "secretList": [
                { "text": "He is a changeling.", "knownBy": ["silas"] },
                { "text": "He fears bells.", "knownBy": some(false, &["silas"]) }
            ] },
            { "key": "silas", "title": "Silas" },
            // With a Known by of its own, a Node keeps a Label of this name, which is an ordinary one.
            { "key": "cult", "title": "The Cult", "labels": ["Faction", "Secret"], "knownBy": some(false, &["silas"]) }
        ] }),
    );
    assert_eq!(
        secret_levels(&world, "Duke Corvin"),
        pairs(&[
            ("He is a changeling.", "Secret: Silas"),
            ("He fears bells.", "LittleKnown: Silas"),
        ])
    );
    assert_eq!(node_level(&world, "The Cult"), "LittleKnown: Silas");
    let mut labels = labels_of(&world, "The Cult");
    labels.sort();
    assert_eq!(labels, ["Faction", "Secret"]);
}

// What `check` reports, and `run` and `export` refuse.

/// A World of Corvin, Silas and an Edge from one to the other, with one `knownBy` on the Node `corvin`, on his second
/// secret or on the Edge.
fn with_known_by(place: &str, known_by: &Value) -> Value {
    let mut facts = json!({ "name": "Case", "nodes": [
        { "key": "corvin", "title": "Duke Corvin", "secretList": [
            { "text": "He is a changeling.", "knownBy": some(true, &["silas"]) },
            { "text": "He fears bells." }
        ] },
        { "key": "silas", "title": "Silas" }
    ], "edges": [{ "source": "corvin", "target": "silas", "predicate": "employs" }] });
    let at = match place {
        "node" => "/nodes/0",
        "secret" => "/nodes/0/secretList/1",
        "edge" => "/edges/0",
        other => panic!("{other}"),
    };
    facts.pointer_mut(at).unwrap()["knownBy"] = known_by.clone();
    facts
}

#[test]
fn the_check_reports_a_known_by_that_contradicts_itself() {
    let places = [
        ("node", "the Node corvin"),
        ("secret", "the Node corvin's secret 2"),
        ("edge", "the Edge employs from corvin to silas"),
    ];
    let cases = [
        (some(false, &[]), "has the scope some and no knowers"),
        // One mistake, one problem.
        (some(true, &[]), "has the scope some and no knowers"),
        (
            json!({ "scope": "nobody", "beingHidden": true }),
            "is being hidden, and its scope is not some",
        ),
        (
            json!({ "scope": "everyone", "beingHidden": true }),
            "is being hidden, and its scope is not some",
        ),
        // The engine would drop these knowers without a word.
        (
            json!({ "scope": "nobody", "knowers": ["silas"] }),
            "names knowers, and its scope is not some",
        ),
        (
            some(true, &["silas", "ysra"]),
            "names ysra, and no Node has that key",
        ),
    ];
    for (place, named) in places {
        for (known_by, wrong) in &cases {
            let dir = tempfile::tempdir().unwrap();
            let folder = write_case(&dir, &with_known_by(place, known_by), &json!([]));
            let reason = format!("{named} {wrong}");

            let problems = check(&folder, &tiers()).unwrap().problems;
            let found: Vec<(Option<String>, String)> = problems
                .into_iter()
                .map(|p| (p.question, p.reason))
                .collect();
            assert_eq!(found, [(None, reason.clone())], "{known_by}");

            // A check that went through does not let the World be used.
            let error = export(&[folder], &dir.path().join("out")).unwrap_err();
            assert!(matches!(error, BenchError::World(_)), "{error:?}");
            assert!(error.to_string().contains(&reason), "{error}");
        }
    }
}

#[test]
fn the_check_names_every_unknown_knower_and_audience() {
    let dir = tempfile::tempdir().unwrap();
    let mut facts = with_known_by("node", &some(false, &["ysra", "silas", "odo"]));
    // The older list on an Edge is reported in the same way, and does not stop the check.
    facts["edges"][0]["audiences"] = json!(["bram"]);
    let folder = write_case(&dir, &facts, &json!([]));

    let problems = check(&folder, &tiers()).unwrap().problems;

    let reasons: Vec<&str> = problems.iter().map(|p| p.reason.as_str()).collect();
    assert_eq!(
        reasons,
        [
            "the Node corvin names ysra, and no Node has that key",
            "the Node corvin names odo, and no Node has that key",
            "the Edge employs from corvin to silas names bram, and no Node has that key",
        ]
    );
}

#[test]
fn a_known_by_that_cannot_be_read_is_an_error() {
    for place in ["node", "secret", "edge"] {
        for (known_by, named) in [
            // Read as left out, a misspelled field would change who knows the fact.
            (json!({ "scope": "some", "knownBy": ["silas"] }), "knownBy"),
            (json!({ "scope": "some", "hidden": true }), "hidden"),
            (json!({ "scope": "few" }), "few"),
            (json!({ "beingHidden": true }), "scope"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let folder = write_case(&dir, &with_known_by(place, &known_by), &json!([]));
            let error = check(&folder, &tiers()).unwrap_err();
            assert!(matches!(error, BenchError::Json(..)), "{error:?}");
            assert!(error.to_string().contains(named), "{place}: {error}");
        }
    }
}

#[test]
fn an_edge_with_both_forms_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut facts = with_known_by("edge", &json!({ "scope": "nobody" }));
    facts["edges"][0]["audiences"] = json!(["silas"]);
    let folder = write_case(&dir, &facts, &json!([]));
    let error = check(&folder, &tiers()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    for part in ["employs", "corvin", "silas", "audiences", "knownBy"] {
        assert!(error.to_string().contains(part), "no {part:?} in {error}");
    }
}

#[test]
fn a_knower_named_twice_on_a_secret_is_refused_in_this_form_too() {
    let dir = tempfile::tempdir().unwrap();
    let facts = with_known_by("secret", &some(true, &["silas", "silas"]));
    let folder = write_case(&dir, &facts, &json!([]));
    let error = check(&folder, &tiers()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    for part in ["corvin", "secret 2", "silas", "twice"] {
        assert!(error.to_string().contains(part), "no {part:?} in {error}");
    }
}

// What the prompts say.

#[test]
fn the_lore_says_who_knows_each_node_secret_and_edge() {
    let dir = tempfile::tempdir().unwrap();
    let question = json!({ "id": "c1", "type": "secret", "question": "What is the Duke hiding?",
        "facts": [["changeling"]], "cite": ["corvin"], "needs": ["cult", "corvin", "inn", "vault"] });
    let folder = write_case(&dir, &leveled(), &json!([question]));

    let found = check(&folder, &tiers()).unwrap();

    assert_eq!(found.problems, []);
    let entry = |place: usize| -> Vec<&str> {
        let entry = &found.questions[0].needed[place].entry;
        entry.lines().collect()
    };
    assert_eq!(
        entry(0)[..2],
        [
            "[1] The Cult (Faction) (secret, hidden by Silas [3], Lady Ysra [4])",
            "Hook: It meets at low tide."
        ]
    );
    let corvin = entry(1);
    assert_eq!(corvin[0], "[2] Duke Corvin (Person)");
    for line in [
        "DM Secrets (secret, hidden by Duke Corvin [2], Silas [3]): He is a changeling.",
        "DM Secrets (known only to Lady Ysra [4]): He fears bells.",
        "DM Secrets: He snores.",
        "DM Secrets (known to nobody in the World): He is the last of his line.",
        "- Duke Corvin funds The Cult [1] (secret, hidden by Silas [3])",
        "- Duke Corvin owns The Grey Inn [5] (known only to Silas [3], Lady Ysra [4])",
        // Read as an empty list, this Edge would have no note, and so be known to everyone.
        "- Duke Corvin is heir to The Vault [6] (known to nobody in the World)",
        "- Duke Corvin married to Lady Ysra [4]",
        "- Duke Corvin employs Silas [3]",
    ] {
        assert!(corvin.contains(&line), "no {line:?} in {corvin:#?}");
    }
    assert_eq!(
        entry(2)[0],
        "[5] The Grey Inn (Unsorted) (known only to Silas [3])"
    );
    assert_eq!(
        entry(3)[0],
        "[6] The Vault (Unsorted) (known to nobody in the World)"
    );
}

#[test]
fn who_knows_a_node_can_be_cited() {
    // The question needs as many Nodes as a prompt holds, so Silas is named only as the one who knows the inn.
    let filler = ["gate", "well", "ford", "mill", "watch"];
    let mut nodes =
        vec![json!({ "key": "inn", "title": "The Grey Inn", "knownBy": some(false, &["silas"]) })];
    for key in filler {
        nodes.push(json!({ "key": key, "title": format!("The {key}") }));
    }
    nodes.push(json!({ "key": "silas", "title": "Silas" }));
    let question = json!({ "id": "c1", "type": "secret", "question": "Who knows of the Grey Inn?",
        "facts": [["Silas"]], "cite": ["silas"], "needs": ["inn", "gate", "well", "ford", "mill", "watch"] });
    let dir = tempfile::tempdir().unwrap();
    let folder = write_case(
        &dir,
        &json!({ "name": "Case", "nodes": nodes }),
        &json!([question]),
    );

    let record = run_in(&dir, &folder, &["Only Silas [7] does."]).1.remove(0);

    assert!(!record.context.contains(&"silas".to_string()));
    assert_eq!(record.cited, ["silas"]);
    assert!(record.correct(), "{:?}", record.failures);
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
fn the_control_begins_with_the_facts_of_verrin_reach() {
    let small = world_file("verrin-reach", "facts.json");
    let padded = world_file("verrin-reach-control", "facts.json");
    for field in ["calendar", "eras"] {
        assert_eq!(small[field], padded[field], "{field}");
    }
    for field in ["nodes", "edges"] {
        let (ours, theirs) = (small[field].as_array(), padded[field].as_array());
        let (ours, theirs) = (ours.unwrap(), theirs.unwrap());
        assert!(theirs.len() > ours.len(), "{field}");
        for (place, fact) in ours.iter().enumerate() {
            assert_eq!(*fact, theirs[place], "{field} {place}");
        }
    }
}
