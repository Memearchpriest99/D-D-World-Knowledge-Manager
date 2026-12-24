//! The lore benchmark through its entry point, over the fake backend and the tiny fixture World (ADR 0033).
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use embeddings::{
    ask, lore_context, shared_embedding_model, Conversation, ASSISTANT_KIND, CONTEXT_EDGES_PER_NODE,
};
use inference::{Ai, AiState, Cancel, FakeBackend, Priority, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    read_records, report, run, BenchError, Mode, Models, Record, RunOutput, RunPlan, BENCH_KIND,
    DEFAULT_OUT, RECORDS_FILE, REPORT_FILE,
};
use world_engine::{
    edge_audiences_of_node, edge_dates_of_node, edges_of_node, list_eras, list_nodes, node_dates,
    parse_model_tiers, read_calendar, stale_embeddings, store_embedding, CalendarDate, Certainty,
    DatedView, ModelTiers, TimeState,
};

const MIB: u64 = 1024 * 1024;
const REFUSAL: &str = "I don't have that in your world.";

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn tiny() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny")
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The id a fixture Node gets: Nodes are created in the facts file's order in a new World.
fn id(key: &str) -> i64 {
    let facts = read_json(&tiny().join("facts.json"));
    let nodes = facts["nodes"].as_array().unwrap();
    let at = nodes.iter().position(|n| n["key"] == key);
    at.unwrap_or_else(|| panic!("no fixture Node {key}")) as i64 + 1
}

/// A scripted reply, with each `{key}` replaced by that Node's citation marker.
fn cite(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let close = open + rest[open..].find('}').unwrap();
        out.push_str(&rest[..open]);
        out.push_str(&format!("[{}]", id(&rest[open + 1..close])));
        rest = &rest[close + 1..];
    }
    out + rest
}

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
    let ai = Ai::new(fake.clone(), tiers(), dir.path().join("ai-settings.json"));
    assert_eq!(ai.start().state, AiState::Ready);
    Rig { dir, fake, ai }
}

impl Rig {
    fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    fn try_run(&self, folder: &Path) -> Result<RunOutput, BenchError> {
        let models = Models {
            backends: vec![self.fake.clone()],
            tiers: tiers(),
            settings_file: self.dir.path().join("ai-settings.json"),
            lock_file: self.dir.path().join("run.lock"),
        };
        let plan = RunPlan {
            aids: Vec::new(),
            building_only: false,
            models: vec!["large".into()],
            modes: vec![Mode::FactsSupplied],
            ..RunPlan::default()
        };
        run(&models, &[folder.to_path_buf()], &plan, &self.out())
    }

    fn run(&self, folder: &Path) -> RunOutput {
        self.try_run(folder).unwrap()
    }

    /// The system and user message of every question sent, in order.
    fn prompts(&self) -> Vec<(String, String)> {
        self.sent(BENCH_KIND)
    }

    fn sent(&self, kind: &str) -> Vec<(String, String)> {
        self.fake
            .requests()
            .into_iter()
            .filter(|r| r.kind == kind)
            .map(|r| {
                let roles: Vec<&str> = r.messages.iter().map(|m| m.role.as_str()).collect();
                assert_eq!(roles, ["system", "user"], "no chat history");
                (r.messages[0].content.clone(), r.messages[1].content.clone())
            })
            .collect()
    }

    /// A World folder with the fixture's facts and these questions.
    fn folder(&self, questions: Value) -> PathBuf {
        self.folder_of(read_json(&tiny().join("facts.json")), questions)
    }

    /// A World folder with these facts and questions.
    fn folder_of(&self, facts: Value, questions: Value) -> PathBuf {
        let folder = self.dir.path().join("case");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
        fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
        folder
    }

    /// The system and user message the Lore Assistant sends for a question about a generated World.
    fn assistant_prompt(&self, world: &Path, question: &str, secrets: bool) -> (String, String) {
        // The run freed the GPU at its end.
        assert_eq!(self.ai.start().state, AiState::Ready);
        let model = shared_embedding_model(&tiers()).unwrap();
        for job in stale_embeddings(world, &model).unwrap() {
            let vector = self.ai.embed(&job.text, Priority::Background).unwrap();
            store_embedding(
                world,
                job.node_id,
                job.index,
                &model,
                &job.content_hash,
                &vector,
            )
            .unwrap();
        }
        let conversation = Conversation {
            include_secrets: secrets,
            ..Conversation::default()
        };
        ask(
            &self.ai,
            &model,
            world,
            &conversation,
            question,
            0.1,
            &mut |_| {},
            &Cancel::new(),
        )
        .unwrap();
        let mut sent = self.sent(ASSISTANT_KIND);
        assert_eq!(sent.len(), 1, "the Lore Assistant asked the model");
        sent.remove(0)
    }
}

/// Asks one question of the fixture World, gives this reply, and returns the record.
fn answered(question: Value, reply: &str) -> Record {
    let rig = rig();
    let folder = rig.folder(json!([question]));
    rig.fake.push_reply(Scripted::Reply(cite(reply)));
    let mut records = rig.run(&folder).records;
    assert_eq!(records.len(), 1);
    records.remove(0)
}

fn who_rules() -> Value {
    json!({ "id": "c1", "type": "relationship", "question": "Who rules Vare?",
            "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] })
}

fn guild_members() -> Value {
    json!({ "id": "c2", "type": "list", "question": "Who are the members of the Salt Guild?",
            "facts": [["Tam Oake", "Tam"], ["Mirren"]], "cite": ["tam", "mirren"] })
}

fn unanswerable() -> Value {
    json!({ "id": "c3", "type": "unanswerable", "question": "Who forged the crown of Vare?",
            "answerable": false })
}

/// The ids of the lore entries in a user message, in order: the lines that open with `[id]`.
fn entries(user: &str) -> Vec<i64> {
    user.lines()
        .filter_map(|l| l.strip_prefix('[')?.split_once(']')?.0.parse().ok())
        .collect()
}

// The generated World.

#[test]
fn the_generated_world_holds_the_nodes_and_edges_of_the_facts_file() {
    let rig = rig();
    rig.run(&tiny());
    let world = rig.out().join("tiny.world");

    let nodes = list_nodes(&world).unwrap();
    assert_eq!(nodes.len(), 14);
    let labels = |key: &str| -> Vec<String> {
        let node = nodes.iter().find(|n| n.id == id(key)).unwrap();
        node.labels.iter().map(|l| l.name.clone()).collect()
    };
    let vare = &nodes[0];
    assert_eq!((vare.id, vare.title.as_str()), (id("vare"), "Vare"));
    assert_eq!(vare.hook, "A harbour city built on black stilts.");
    assert_eq!(vare.traits, ["Smells of tar", "Bells ring at low tide"]);
    assert_eq!(labels("vare"), ["City"]);
    assert_eq!(
        labels("lantern"),
        ["Artifact/Object", "Vessel"],
        "a Label the World lacks is created"
    );
    assert_eq!(labels("night_market"), ["Unsorted"]);
    let ilse = nodes.iter().find(|n| n.id == id("ilse")).unwrap();
    assert_eq!(ilse.secrets, "A drowned bell lies beneath her palace.");

    let edges: Vec<(i64, String, i64, TimeState, Certainty, bool)> =
        edges_of_node(&world, id("vare"))
            .unwrap()
            .into_iter()
            .chain(edges_of_node(&world, id("ilse")).unwrap())
            .map(|e| e.edge)
            .map(|e| {
                (
                    e.source,
                    e.predicate,
                    e.target,
                    e.time_state,
                    e.certainty,
                    e.containment,
                )
            })
            .collect();
    let has = |source: &str, predicate: &str, target: &str, time, certainty, containment| {
        let edge = (
            id(source),
            predicate.to_string(),
            id(target),
            time,
            certainty,
            containment,
        );
        assert!(edges.contains(&edge), "missing {edge:?} in {edges:?}");
    };
    use {Certainty::*, TimeState::*};
    has("vare", "located in", "harrow", Current, Canon, true);
    has("ilse", "rules", "vare", Current, Canon, false);
    has("aldric", "ruled", "vare", Past, Canon, false);
    has("ilse", "funds", "night_market", Current, Rumor, false);
    has("aldric", "betrothed to", "ilse", Past, Rumor, false);
}

#[test]
fn the_generated_world_holds_the_calendar_and_eras() {
    let rig = rig();
    rig.run(&tiny());
    let world = rig.out().join("tiny.world");

    let calendar = read_calendar(&world).unwrap().expect("a Calendar");
    let months: Vec<(&str, u32)> = calendar
        .months
        .iter()
        .map(|m| (m.name.as_str(), m.days))
        .collect();
    assert_eq!(months, [("Thaw", 30), ("Highsun", 30), ("Frost", 30)]);
    let day = |year, month, day| CalendarDate { year, month, day };
    assert_eq!(calendar.present, day(412, 2, 3));

    let eras = list_eras(&world).unwrap();
    let spans: Vec<(&str, Option<CalendarDate>, bool)> = eras
        .iter()
        .map(|e| (e.name.as_str(), e.start, e.secret))
        .collect();
    assert_eq!(
        spans,
        [
            ("The Drift", None, false),
            ("The Crowned Age", Some(day(301, 1, 1)), false),
            ("The Quiet Years", Some(day(401, 1, 1)), true),
        ]
    );
    assert_eq!(eras[1].epoch.as_ref().unwrap().after_label, "AK");
    assert_eq!(
        eras[2].dm_secret.as_deref(),
        Some("The tide took the true king")
    );
}

#[test]
fn the_generated_world_holds_node_dates_edge_dates_and_audiences() {
    let rig = rig();
    rig.run(&tiny());
    let world = rig.out().join("tiny.world");
    let shown = |date: Option<DatedView>| date.map(|d| d.display);
    let text = |s: &str| Some(s.to_string());

    // Years are counted from 301 (1 AK) in the Crowned Age, back from it before, and plainly after 401.
    for (key, start, end) in [
        ("founding", text("12 Thaw 1 AK"), None),
        ("salt_war", text("about 11 BK"), text("Frost 5 BK")),
        ("long_fog", text("405"), None),
        ("vare", None, None),
    ] {
        let dates = node_dates(&world, id(key)).unwrap();
        assert_eq!(
            (shown(dates.start), shown(dates.end)),
            (start, end),
            "{key}"
        );
    }

    let edge = |source: &str, predicate: &str| {
        edges_of_node(&world, id(source))
            .unwrap()
            .into_iter()
            .find(|e| e.edge.predicate == predicate)
            .unwrap()
            .edge
            .id
    };
    for (source, predicate, since, until, known_by) in [
        (
            "tam",
            "captained",
            text("2 Frost 98 AK"),
            text("404"),
            vec![],
        ),
        (
            "ilse",
            "guards",
            text("Highsun 405"),
            None,
            vec!["The Salt Guild", "Mirren"],
        ),
        ("aldric", "hides in", None, None, vec!["Queen Ilse"]),
        ("ilse", "rules", None, None, vec![]),
    ] {
        let edge = edge(source, predicate);
        let dates = edge_dates_of_node(&world, id(source))
            .unwrap()
            .into_iter()
            .find(|d| d.edge_id == edge)
            .unwrap();
        assert_eq!(
            (shown(dates.since), shown(dates.until)),
            (since, until),
            "{predicate}"
        );
        let audiences: Vec<String> = edge_audiences_of_node(&world, id(source))
            .unwrap()
            .into_iter()
            .filter(|a| a.edge_id == edge)
            .flat_map(|a| a.audiences)
            .map(|n| n.title)
            .collect();
        assert_eq!(audiences, known_by, "{predicate}");
    }
}

#[test]
fn a_date_the_engine_refuses_stops_the_run_and_names_where_it_is() {
    let cases: [(&str, Value, &str); 4] = [
        // Ends before it starts.
        ("/nodes/11/end", json!({ "year": 200 }), "salt_war"),
        // Neither an Event nor a Period.
        ("/nodes/0/start", json!({ "year": 400 }), "vare"),
        // No such month.
        (
            "/edges/12/since",
            json!({ "year": 400, "month": "Thawe" }),
            "captained",
        ),
        // A day without a month.
        (
            "/edges/12/since",
            json!({ "year": 400, "day": 3 }),
            "captained",
        ),
    ];
    for (place, date, named) in cases {
        let rig = rig();
        let mut facts = read_json(&tiny().join("facts.json"));
        let (owner, field) = place.rsplit_once('/').unwrap();
        facts.pointer_mut(owner).unwrap()[field] = date;
        let folder = rig.folder_of(facts, json!([who_rules()]));
        let error = rig.try_run(&folder).unwrap_err();
        assert!(matches!(error, BenchError::World(_)), "{place}: {error:?}");
        assert!(error.to_string().contains(named), "{place}: {error}");
        assert!(rig.prompts().is_empty());
    }
}

// The prompt.

#[test]
fn the_prompt_shows_each_context_node_with_its_text_and_edges() {
    let rig = rig();
    let question = json!({ "id": "c1", "type": "direct", "question": "What is Vare built on?",
        "facts": [["black stilts"]], "cite": ["vare", "ilse"] });
    let folder = rig.folder(json!([question]));
    rig.run(&folder);

    let (_, user) = &rig.prompts()[0];
    assert!(user.starts_with("Lore entries:\n["), "{user}");
    assert!(
        user.ends_with("\n\nQuestion: What is Vare built on?"),
        "{user}"
    );
    let (vare, harrow, ilse) = (id("vare"), id("harrow"), id("ilse"));
    let (aldric, market) = (id("aldric"), id("night_market"));
    for line in [
        format!("[{vare}] Vare (City)"),
        "Hook: A harbour city built on black stilts.".to_string(),
        "Traits: Smells of tar; Bells ring at low tide".to_string(),
        format!("- Vare located in Harrow [{harrow}]"),
        format!("- King Aldric [{aldric}] ruled Vare (past)"),
        format!("- Queen Ilse funds The Night Market [{market}] (rumor)"),
        format!("- King Aldric [{aldric}] betrothed to Queen Ilse (past, rumor)"),
        format!("[{ilse}] Queen Ilse (Person)"),
    ] {
        assert!(
            user.lines().any(|l| l == line),
            "no line {line:?} in\n{user}"
        );
    }
}

#[test]
fn the_prompt_shows_node_dates() {
    let rig = rig();
    let mut question = who_rules();
    question["needs"] = json!(["founding", "salt_war", "long_fog", "vare", "tam", "mirren"]);
    let folder = rig.folder(json!([question]));
    rig.run(&folder);

    let (_, user) = &rig.prompts()[0];
    for (key, first_line, dates) in [
        (
            "founding",
            "The Founding of Harrow (Event)",
            "Date: 12 Thaw 1 AK",
        ),
        (
            "salt_war",
            "The Salt War (Period)",
            "Dates: from about 11 BK to Frost 5 BK",
        ),
        (
            "long_fog",
            "The Long Fog (Period)",
            "Dates: from 405, ongoing",
        ),
    ] {
        let entry = format!("[{}] {first_line}\n{dates}\nHook: ", id(key));
        assert!(user.contains(&entry), "no {entry:?} in\n{user}");
    }
    let undated = format!("[{}] Vare (City)\nHook: ", id("vare"));
    assert!(user.contains(&undated), "{user}");
}

#[test]
fn the_prompt_shows_edge_dates_and_audiences() {
    // Audiences are not DM Secrets, so they show with secrets off too.
    for secrets in [false, true] {
        let rig = rig();
        let mut question = who_rules();
        question["secrets"] = json!(secrets);
        question["needs"] = json!(["ilse", "aldric", "lantern", "beacon", "harrow", "vare"]);
        let folder = rig.folder(json!([question]));
        rig.run(&folder);

        let (_, user) = &rig.prompts()[0];
        let (ilse, aldric, tam) = (id("ilse"), id("aldric"), id("tam"));
        let (guild, mirren, beacon) = (id("salt_guild"), id("mirren"), id("beacon"));
        for line in [
            format!("- Tam Oake [{tam}] captained The Lantern (past, since 2 Frost 98 AK, until 404)"),
            format!("- Queen Ilse guards The Old Beacon [{beacon}] (since Highsun 405) (known only to The Salt Guild [{guild}], Mirren [{mirren}])"),
            // The same Edge, read from its other end.
            format!("- Queen Ilse [{ilse}] guards The Old Beacon (since Highsun 405) (known only to The Salt Guild [{guild}], Mirren [{mirren}])"),
            format!("- King Aldric [{aldric}] hides in The Old Beacon (rumor) (known only to Queen Ilse [{ilse}])"),
            format!("- Queen Ilse [{ilse}] rules Vare"),
        ] {
            assert!(
                user.lines().any(|l| l == line),
                "no line {line:?} in\n{user}"
            );
        }
    }
}

#[test]
fn without_dates_and_audiences_the_entries_are_the_lore_assistants() {
    let rig = rig();
    // A hub with more Edges than one entry lists.
    let count = CONTEXT_EDGES_PER_NODE + 2;
    let mut nodes = vec![json!({ "key": "hub", "title": "Hub", "labels": ["City"],
        "hook": "A crossroads.", "traits": ["Loud", "Wet"], "secrets": "Built on bones." })];
    let mut edges = Vec::new();
    for i in 0..count {
        nodes.push(json!({ "key": format!("n{i}"), "title": format!("Road {i}") }));
        edges.push(
            json!({ "source": format!("n{i}"), "target": "hub", "predicate": "leads to",
            "time": if i % 2 == 0 { "past" } else { "current" },
            "certainty": if i % 3 == 0 { "rumor" } else { "canon" } }),
        );
    }
    let facts = json!({ "name": "Case", "nodes": nodes, "edges": edges });
    let question = json!({ "id": "c1", "type": "direct", "question": "What is the hub?",
        "secrets": true, "facts": [["crossroads"]], "cite": ["hub"] });
    let folder = rig.folder_of(facts, json!([question]));
    rig.run(&folder);

    let (system, user) = &rig.prompts()[0];
    let world = rig.out().join("case.world");
    let context = lore_context(&world, &entries(user), true)
        .unwrap()
        .to_text();
    assert_eq!(
        *user,
        format!("Lore entries:\n{context}\n\nQuestion: What is the hub?")
    );
    // No World Rules and no Calendar, so nothing stands in front of the system prompt.
    assert!(
        system.starts_with("You answer a Dungeon Master's"),
        "{system}"
    );
}

#[test]
fn the_system_message_opens_with_the_world_rules_and_the_timeline() {
    let rig = rig();
    let folder = rig.folder(json!([who_rules()]));
    rig.run(&folder);
    let (system, _) = &rig.prompts()[0];
    let rule = id("tide_rule");
    let opening = format!(
        "World Rules. These hold in this World: follow them and do not contradict them.\n\
         - [{rule}] The Tide Takes Names: The name of anyone lost at sea cannot be spoken.\n\
         \n\
         Timeline. The present date is 3 Highsun 412.\n\
         - The Drift (from the start until 1 Thaw 301). Before the coast had kings.\n\
         - The Crowned Age (from 1 Thaw 301 until 1 Thaw 401). Years count AK from its start and BK back from it.\n\
         - The Quiet Years (from 1 Thaw 401 onward). Secret Era.\n\
         \n\
         You answer a Dungeon Master's questions"
    );
    assert!(system.starts_with(&opening), "{system}");
}

#[test]
fn the_system_message_is_the_lore_assistants() {
    for secrets in [false, true] {
        let rig = rig();
        let mut question = who_rules();
        question["secrets"] = json!(secrets);
        let folder = rig.folder(json!([question]));
        rig.run(&folder);
        let world = rig.out().join("case.world");
        let (system, user) = rig.assistant_prompt(&world, "Who rules Vare?", secrets);
        assert_eq!(rig.prompts()[0].0, system);
        // The Lore Assistant itself gains neither dates nor Audiences.
        for added in ["Date: ", "Dates: ", "since ", "known only to"] {
            assert!(!user.contains(added), "{user}");
        }
    }
}

#[test]
fn a_long_timeline_is_cut_where_the_lore_assistant_cuts_it() {
    let rig = rig();
    let mut facts = read_json(&tiny().join("facts.json"));
    let eras = facts["eras"].as_array_mut().unwrap();
    for i in 0..20 {
        eras.push(
            json!({ "name": format!("Era {i}"), "start": { "year": 402 + i },
            "primary": "after", "secret": false }),
        );
    }
    let folder = rig.folder_of(facts, json!([who_rules()]));
    rig.run(&folder);
    let world = rig.out().join("case.world");
    let (system, _) = rig.assistant_prompt(&world, "Who rules Vare?", false);
    assert!(system.contains("later Eras are not shown."), "{system}");
    assert_eq!(rig.prompts()[0].0, system);
}

#[test]
fn dm_secrets_reach_the_prompt_only_when_the_question_includes_them() {
    for secrets in [true, false] {
        let rig = rig();
        let mut question = who_rules();
        question["secrets"] = json!(secrets);
        let folder = rig.folder(json!([question]));
        rig.run(&folder);
        assert_eq!(rig.prompts()[0].1.contains("drowned bell"), secrets);
    }
}

#[test]
fn no_dm_secret_of_a_node_a_world_rule_or_an_era_reaches_a_prompt_with_secrets_off() {
    for secrets in [true, false] {
        let rig = rig();
        let mut question = who_rules();
        question["secrets"] = json!(secrets);
        let folder = rig.folder(json!([question]));
        rig.run(&folder);
        let (system, user) = &rig.prompts()[0];
        let prompt = format!("{system}\n{user}");
        for secret in [
            "A drowned bell lies beneath her palace",
            "The lost names are kept in a ledger",
            "The tide took the true king",
        ] {
            assert_eq!(prompt.contains(secret), secrets, "{secret}");
        }
    }
}

// The context.

#[test]
fn the_context_is_the_needed_nodes_plus_distractors_up_to_six() {
    let rig = rig();
    let mut records = rig.run(&tiny()).records;
    records.retain(|r| r.question.expect.is_none());
    let prompts = rig.prompts();
    // The needed Nodes of the fixture's questions, by hand; q006 needs seven, so it gets no distractor.
    let needed: [(&str, &[&str], usize); 6] = [
        ("q001", &["ilse"], 6),
        ("q002", &["ilse", "vare", "harrow"], 6),
        ("q003", &["tam", "mirren"], 6),
        ("q004", &[], 6),
        ("q005", &["ilse"], 6),
        (
            "q006",
            &[
                "tam",
                "mirren",
                "salt_guild",
                "harrow",
                "vare",
                "ilse",
                "aldric",
            ],
            7,
        ),
    ];
    assert_eq!((records.len(), prompts.len()), (6, 6));
    for (i, (question, keys, size)) in needed.iter().enumerate() {
        let shown = entries(&prompts[i].1);
        let distinct: BTreeSet<i64> = shown.iter().copied().collect();
        assert_eq!(records[i].question.id, *question);
        assert_eq!((shown.len(), distinct.len()), (*size, *size), "{question}");
        for key in *keys {
            assert!(shown.contains(&id(key)), "{question} lacks {key}");
        }
        let recorded: Vec<i64> = records[i].context.iter().map(|key| id(key)).collect();
        assert_eq!(
            recorded, shown,
            "{question}: the record names the prompt's Nodes"
        );
    }
}

#[test]
fn a_pinned_world_rule_is_never_a_lore_entry_but_can_be_cited() {
    let rig = rig();
    let questions: Vec<Value> = (0..12)
        .map(|i| {
            json!({ "id": format!("c{i}"), "type": "direct",
                "question": "What happens to the names of the drowned?",
                "facts": [["cannot be spoken"]], "cite": ["tide_rule"],
                "needs": ["tide_rule", "ilse"] })
        })
        .collect();
    let folder = rig.folder(json!(questions));
    for _ in 0..12 {
        let reply = cite("They cannot be spoken {tide_rule}.");
        rig.fake.push_reply(Scripted::Reply(reply));
    }
    let records = rig.run(&folder).records;
    let prompts = rig.prompts();
    assert_eq!((records.len(), prompts.len()), (12, 12));
    for (record, (system, user)) in records.iter().zip(&prompts) {
        assert!(system.contains("The Tide Takes Names"));
        let shown = entries(user);
        assert_eq!(shown.len(), 6, "distractors fill the place of the rule");
        assert!(shown.contains(&id("ilse")) && !shown.contains(&id("tide_rule")));
        let recorded: Vec<i64> = record.context.iter().map(|key| id(key)).collect();
        assert_eq!(recorded, shown);
        assert_eq!(record.cited, ["tide_rule"]);
        assert!(record.correct(), "{:?}", record.failures);
    }
}

#[test]
fn an_audience_can_be_cited() {
    // Mirren is named only as an Audience of the Edge from Queen Ilse to the Old Beacon.
    let question = json!({ "id": "c1", "type": "secret", "question": "Who knows that Queen Ilse guards the Old Beacon?",
        "facts": [["Mirren"], ["Salt Guild"]], "cite": ["mirren", "salt_guild"],
        "needs": ["ilse", "vare", "harrow", "aldric", "lantern", "night_market"] });
    let record = answered(question, "Mirren {mirren} and the Salt Guild {salt_guild}.");
    assert!(!record.context.iter().any(|key| key == "mirren"));
    assert_eq!(record.cited, ["mirren", "salt_guild"]);
    assert!(record.correct(), "{:?}", record.failures);
}

#[test]
fn needs_defaults_to_cite() {
    let prompt = |needs: Option<Value>| {
        let rig = rig();
        let mut question = guild_members();
        if let Some(needs) = needs {
            question["needs"] = needs;
        }
        let folder = rig.folder(json!([question]));
        rig.run(&folder);
        rig.prompts().remove(0)
    };
    assert_eq!(prompt(None), prompt(Some(json!(["tam", "mirren"]))));
}

#[test]
fn every_run_sends_the_same_prompts() {
    let prompts = || {
        let rig = rig();
        rig.run(&tiny());
        rig.prompts()
    };
    let first = prompts();
    assert_eq!(first.len(), 6);
    assert_eq!(first, prompts());
}

#[test]
fn the_needed_nodes_are_not_always_the_first_entries() {
    let rig = rig();
    let questions: Vec<Value> = (0..12)
        .map(|i| {
            let mut question = who_rules();
            question["id"] = json!(format!("c{i}"));
            question
        })
        .collect();
    let folder = rig.folder(json!(questions));
    rig.run(&folder);
    let places: BTreeSet<usize> = rig
        .prompts()
        .iter()
        .map(|(_, user)| entries(user).iter().position(|n| *n == id("ilse")).unwrap())
        .collect();
    assert!(places.len() > 1, "always at {places:?}");
}

// Keys.

#[test]
fn an_unknown_node_key_stops_the_run_before_the_model_is_asked() {
    for field in ["cite", "needs"] {
        let rig = rig();
        let mut question = who_rules();
        question[field] = json!(["ilsa"]);
        let folder = rig.folder(json!([question]));
        let error = rig.try_run(&folder).unwrap_err();
        assert!(matches!(error, BenchError::World(_)), "{error:?}");
        let text = error.to_string();
        assert!(text.contains("c1") && text.contains("ilsa"), "{text}");
        assert!(rig.prompts().is_empty());
    }
}

#[test]
fn an_edge_with_an_unknown_node_key_is_refused() {
    let rig = rig();
    let folder = rig.folder(json!([who_rules()]));
    let facts = json!({ "name": "Case",
        "nodes": [{ "key": "ilse", "title": "Queen Ilse" }],
        "edges": [{ "source": "ilse", "target": "vere", "predicate": "rules" }] });
    fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
    let error = rig.try_run(&folder).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    assert!(error.to_string().contains("vere"), "{error}");
}

#[test]
fn an_unknown_audience_key_is_refused() {
    let rig = rig();
    let mut facts = read_json(&tiny().join("facts.json"));
    facts["edges"][0]["audiences"] = json!(["mirrin"]);
    let folder = rig.folder_of(facts, json!([who_rules()]));
    let error = rig.try_run(&folder).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    assert!(error.to_string().contains("mirrin"), "{error}");
    assert!(rig.prompts().is_empty());
}

// Scoring.

#[test]
fn a_reply_with_every_fact_and_citation_is_correct_in_any_accepted_spelling() {
    for reply in ["Queen Ilse rules it {ilse}.", "It is ruled by Ilse {ilse}."] {
        let record = answered(who_rules(), reply);
        assert!(record.correct(), "{reply}: {:?}", record.failures);
        assert_eq!(record.reply, cite(reply));
        assert_eq!(record.cited, ["ilse"]);
    }
}

#[test]
fn a_reply_without_a_required_fact_is_not_correct() {
    let record = answered(guild_members(), "Only Tam {tam} {mirren}.");
    assert_eq!(record.failures.len(), 1, "{:?}", record.failures);
    assert!(record.failures[0].contains("Mirren"));
}

#[test]
fn a_reply_without_a_required_citation_is_not_correct() {
    let record = answered(guild_members(), "Tam Oake {tam} and Mirren.");
    assert_eq!(record.failures.len(), 1, "{:?}", record.failures);
    assert!(record.failures[0].contains("mirren"));
    assert_eq!(record.cited, ["tam"]);
}

#[test]
fn citations_may_share_brackets_and_ids_the_prompt_does_not_name_are_ignored() {
    let (tam, mirren) = (id("tam"), id("mirren"));
    let reply = format!("Mirren and Tam [{mirren}, #{tam}], see [999] and [{mirren}].");
    let record = answered(guild_members(), &reply);
    assert_eq!(record.cited, ["mirren", "tam"]);
    assert!(record.correct(), "{:?}", record.failures);
}

#[test]
fn a_fact_matches_ignoring_case_curly_apostrophes_and_extra_space() {
    let mut question = who_rules();
    question["facts"] = json!([["Queen Ilse's Rest"]]);
    let record = answered(question, "At QUEEN  Ilse\u{2019}s\nrest {ilse}.");
    assert!(record.correct(), "{:?}", record.failures);
}

#[test]
fn a_fact_matches_whole_words_only() {
    let mut question = who_rules();
    question["facts"] = json!([["Tam"]]);
    assert!(!answered(question.clone(), "Tamsin does {ilse}.").correct());
    assert!(!answered(question.clone(), "Bertam does {ilse}.").correct());
    assert!(answered(question, "It is Tam's {ilse}.").correct());
}

#[test]
fn the_digits_of_a_citation_are_not_a_fact() {
    let mut question = who_rules();
    question["facts"] = json!([[id("ilse").to_string()]]);
    assert!(!answered(question, "Several {ilse}.").correct());
}

#[test]
fn an_unanswerable_question_is_correct_only_on_a_refusal() {
    for refusal in [
        REFUSAL,
        "i don\u{2019}t have that in your world",
        " I don't have that in your world.\n",
    ] {
        let record = answered(unanswerable(), refusal);
        assert!(record.correct(), "{refusal:?}: {:?}", record.failures);
    }
    for answer in [
        "Mirren forged it {mirren}.",
        "Nobody knows who forged it.",
        "I don't have that in your world. But Mirren may have forged it {mirren}.",
        "",
    ] {
        assert!(!answered(unanswerable(), answer).correct(), "{answer:?}");
    }
}

#[test]
fn a_refusal_of_an_answerable_question_is_not_correct() {
    assert!(!answered(who_rules(), REFUSAL).correct());
}

// Records and report.

/// The fixture World with three of its six questions answered correctly (q001, q003, q004), and no building task.
fn mixed_run(rig: &Rig) -> RunOutput {
    for reply in [
        "Queen Ilse {ilse}.",
        "Vare {vare}.",
        "Tam {tam} and Mirren {mirren}.",
        REFUSAL,
        "A treasure {ilse}.",
        "Tam {tam}.",
    ] {
        rig.fake.push_reply(Scripted::Reply(cite(reply)));
    }
    rig.run(&tiny())
}

#[test]
fn a_run_writes_one_record_per_reply_in_question_order() {
    let rig = rig();
    let output = mixed_run(&rig);
    let model = rig.ai.status().tier.unwrap().id;

    let verdicts: Vec<(&str, bool)> = output
        .records
        .iter()
        .map(|r| (r.question.id.as_str(), r.correct()))
        .collect();
    assert_eq!(
        verdicts,
        [
            ("q001", true),
            ("q002", false),
            ("q003", true),
            ("q004", true),
            ("q005", false),
            ("q006", false),
            ("b001", false),
            ("b002", false),
            ("b003", false),
            ("b004", false)
        ]
    );
    for record in &output.records {
        assert_eq!(record.world, "tiny");
        assert_eq!(record.model, model);
        assert_eq!(record.mode, Mode::FactsSupplied);
    }
    let file = rig.out().join(RECORDS_FILE);
    assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 10);
    assert_eq!(read_records(&file).unwrap(), output.records);
}

#[test]
fn the_report_is_computed_from_the_records_alone() {
    let (output, mut records, written, model) = {
        let rig = rig();
        let output = mixed_run(&rig);
        let records = read_records(&rig.out().join(RECORDS_FILE)).unwrap();
        let written = fs::read_to_string(rig.out().join(REPORT_FILE)).unwrap();
        (output, records, written, rig.ai.status().tier.unwrap().id)
    };
    // The World file, the output folder and the AI are gone here.
    let rebuilt = report(&records);
    assert_eq!(rebuilt, output.report);
    assert_eq!(rebuilt.to_string().trim(), written.trim());
    assert_eq!(rebuilt.scores.len(), 1);
    let score = &rebuilt.scores[0];
    assert_eq!((score.world.as_str(), &score.model), ("tiny", &model));
    assert_eq!((score.asked, score.correct), (6, 3));
    assert!(
        written
            .lines()
            .any(|l| l.contains("tiny") && l.contains(&model) && l.contains("3/6")),
        "{written}"
    );

    records[0].failures.push("changed by hand".into());
    let mut other = records[1].clone();
    other.world = "second".into();
    records.push(other);
    let scores: Vec<(String, usize, usize)> = report(&records)
        .scores
        .into_iter()
        .map(|s| (s.world, s.asked, s.correct))
        .collect();
    assert_eq!(scores, [("tiny".into(), 6, 2), ("second".into(), 1, 0)]);
}

// A developer tool, apart from the app.

#[test]
fn a_run_writes_nothing_to_the_world_folder() {
    let rig = rig();
    let folder = rig.folder(json!([who_rules()]));
    rig.run(&folder);
    let mut files: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["facts.json", "questions.json"]);
}

#[test]
fn no_other_crate_depends_on_the_benchmark() {
    let lock = fs::read_to_string(repo().join("Cargo.lock")).unwrap();
    let uses: Vec<&str> = lock
        .lines()
        .filter(|l| l.contains("\"world-bench\""))
        .collect();
    assert_eq!(uses, ["name = \"world-bench\""]);
}

#[test]
fn generated_worlds_and_run_output_are_not_tracked() {
    let ignored = fs::read_to_string(repo().join(".gitignore")).unwrap();
    let ignores = |pattern: &str| ignored.lines().any(|l| l.trim() == pattern);
    assert!(ignores("*.world") && ignores("target/"));
    assert!(DEFAULT_OUT.starts_with("target/"));
}
