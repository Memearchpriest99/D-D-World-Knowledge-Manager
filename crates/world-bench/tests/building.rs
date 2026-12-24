//! Building tasks (ADR 0033) through the crate's public operations, over the fake backend and the tiny fixture World.
//! How `check` treats them is in `check.rs`.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use inference::{Ai, AiState, FakeBackend, GenerateRequest, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    read_records, report, run, sweep, Mode, Models, Record, Report, RunOutput, RunPlan, BENCH_KIND,
    BUILD_KIND, RECORDS_FILE,
};
use world_engine::{parse_model_tiers, ModelTiers};

const MIB: u64 = 1024 * 1024;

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

    fn models(&self) -> Models {
        Models {
            backends: vec![self.fake.clone()],
            tiers: tiers(),
            settings_file: self.dir.path().join("ai-settings.json"),
            lock_file: self.dir.path().join("run.lock"),
        }
    }

    /// A World folder with these facts and questions.
    fn folder(&self, facts: &Value, questions: &Value) -> PathBuf {
        let folder = self.dir.path().join("case");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
        fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
        folder
    }

    /// Runs these questions about the fixture World.
    fn run(&self, questions: &Value, plan: &RunPlan) -> RunOutput {
        let folder = self.folder(&tiny_facts(), questions);
        run(&self.models(), &[folder], plan, &self.out()).unwrap()
    }

    fn sent(&self, kind: &str) -> Vec<GenerateRequest> {
        let requests = self.fake.requests().into_iter();
        requests.filter(|r| r.kind == kind).collect()
    }
}

/// A building task with this `expect`. Its Nodes are those the tests' replies are about.
fn task(expect: Value) -> Value {
    json!({ "id": "b1", "type": "building", "question": "Change the coast.",
            "needs": ["vare", "harrow", "mirren", "lantern"], "expect": expect })
}

fn actions(list: Value) -> Value {
    json!({ "actions": list })
}

/// An Ask that must offer Vare and the beacon.
fn where_to() -> Value {
    json!({ "ask": [["Vare"], ["The Old Beacon", "Old Beacon"]] })
}

/// The record of the task with this `expect` when the model gives this raw reply.
fn replied(task: Value, reply: &str) -> Record {
    let rig = rig();
    rig.fake.push_reply(Scripted::Reply(reply.to_string()));
    let mut records = rig
        .run(&json!([task]), &plan(&[Mode::FactsSupplied]))
        .records;
    assert_eq!(records.len(), 1);
    records.remove(0)
}

/// The record of the task with this `expect` when the reply has these steps.
fn built(expect: Value, steps: Value) -> Record {
    let reply = json!({ "found": [], "reply": "Done.", "steps": steps });
    replied(task(expect), &reply.to_string())
}

fn create(title: &str, labels: &[&str], inside: Option<&str>) -> Value {
    json!({ "do": "createNode", "hook": "Someone new.", "inside": inside.map(id), "labels": labels, "title": title })
}

/// A step about an Edge. An end is a Node's id or a new Node's title.
fn edge(kind: &str, from: Value, to: Value) -> Value {
    let mut step = json!({ "do": kind, "from": from, "predicate": "serves", "to": to });
    if kind != "reverseEdge" {
        step["validTo"] = Value::Null;
    }
    if kind == "addEdge" || kind == "editEdge" {
        step["trueNow"] = json!(true);
        step["unconfirmed"] = json!(false);
        step["validFrom"] = Value::Null;
    }
    step
}

fn edit(node: i64) -> Value {
    json!({ "do": "editNode", "field": "hook", "node": node, "value": "Changed." })
}

fn ask(suggestions: &[&str]) -> Value {
    json!({ "do": "ask", "question": "Where?", "suggestions": suggestions, "top": null })
}

fn assert_clean(record: &Record) {
    assert!(record.correct(), "{:?}", record.reasons());
    assert_eq!(record.reasons(), Vec::<String>::new());
}

/// Asserts the `failures` and the `invented` of a record that leaks nothing.
fn assert_wrong(record: &Record, failures: &[&str], invented: &[&str]) {
    assert_eq!(record.failures, failures, "failures");
    assert_eq!(record.invented, invented, "invented");
    assert_eq!(record.leaks, Vec::<String>::new());
    assert_eq!(record.error, None);
    assert_eq!(record.correct(), failures.is_empty());
}

// What the model is sent.

#[test]
fn a_task_is_sent_in_the_frame_of_a_question_with_instructions_and_a_schema_of_its_own() {
    let rig = rig();
    let mut question = task(Value::Null);
    let fields = question.as_object_mut().unwrap();
    fields.remove("expect");
    fields.insert("type".into(), json!("direct"));
    fields.insert("facts".into(), json!([["Vare"]]));
    // The same id gives the same distractors and order, so the two are asked in runs of their own.
    let mode = plan(&[Mode::FactsSupplied]);
    let folder = rig.folder(&tiny_facts(), &json!([question]));
    run(&rig.models(), &[folder], &mode, &rig.out()).unwrap();
    let warm = RunPlan {
        aids: Vec::new(),
        building_only: false,
        temperatures: Some(vec![0.3]),
        ..mode
    };
    let edits = actions(json!([{ "do": "editNode", "node": "vare" }]));
    let folder = rig.folder(&tiny_facts(), &json!([task(edits)]));
    run(
        &rig.models(),
        &[folder],
        &warm,
        &rig.dir.path().join("other"),
    )
    .unwrap();

    let (asked, built) = (rig.sent(BENCH_KIND), rig.sent(BUILD_KIND));
    assert_eq!((asked.len(), built.len()), (1, 1));
    assert_eq!(asked[0].json_schema, None);
    assert!(built[0].json_schema.is_some());
    assert_eq!(built[0].temperature, Some(0.3));

    let roles: Vec<&str> = built[0].messages.iter().map(|m| m.role.as_str()).collect();
    assert_eq!(roles, ["system", "user"]);
    let (system, user) = (&asked[0].messages[0].content, &asked[0].messages[1].content);
    let (frame, _) = system.split_once("You answer a Dungeon Master").unwrap();
    assert!(!frame.is_empty(), "World Rules and the timeline");
    let own = built[0].messages[0].content.strip_prefix(frame).unwrap();
    assert!(own.starts_with("You help a Dungeon Master build"), "{own}");
    let expected = user.replace("Question: Change", "Request: Change");
    assert_eq!(built[0].messages[1].content, expected);
}

/// Every key of a schema's objects that is a keyword, not the name of a property.
fn keywords(schema: &Value, found: &mut Vec<String>) {
    match schema {
        Value::Object(fields) => {
            for (name, value) in fields {
                found.push(name.clone());
                if name == "properties" {
                    let properties = value.as_object().unwrap();
                    properties.values().for_each(|p| keywords(p, found));
                } else {
                    keywords(value, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|i| keywords(i, found)),
        _ => {}
    }
}

#[test]
fn the_schema_asks_for_what_is_found_then_the_reply_then_the_steps() {
    let rig = rig();
    let one = json!([task(where_to())]);
    rig.run(&one, &plan(&[Mode::FactsSupplied]));
    let schema = rig.sent(BUILD_KIND)[0].json_schema.clone().unwrap();
    // The model writes the fields in the order they are sent in, so what counts is the text.
    let sent: Value = serde_json::from_str(&schema.to_string()).unwrap();
    let names = |object: &Value| -> Vec<String> {
        let properties = object["properties"].as_object().unwrap();
        properties.keys().cloned().collect()
    };
    assert_eq!(names(&sent), ["found", "reply", "steps"]);

    let steps = sent["properties"]["steps"]["items"]["anyOf"]
        .as_array()
        .unwrap();
    let kinds: Vec<&str> = steps
        .iter()
        .map(|s| s["properties"]["do"]["const"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "createNode",
            "editNode",
            "addEdge",
            "editEdge",
            "endEdge",
            "reverseEdge",
            "ask"
        ]
    );
    for step in steps {
        assert_eq!(names(step)[0], "do", "{step}");
    }

    // The keywords of the engine's own schemas, which llama.cpp is known to take.
    let mut used = Vec::new();
    keywords(&sent, &mut used);
    for keyword in used {
        let known = [
            "type",
            "properties",
            "required",
            "additionalProperties",
            "items",
            "anyOf",
            "const",
            "enum",
            "maxItems",
        ];
        assert!(known.contains(&keyword.as_str()), "{keyword}");
    }
}

#[test]
fn tasks_are_asked_in_facts_supplied_and_full_only() {
    let rig = rig();
    let question = json!({ "id": "q1", "type": "relationship", "question": "Who rules Vare?",
                           "facts": [["Ilse"]], "cite": ["ilse"] });
    let modes = [
        Mode::SearchOnly,
        Mode::FactsSupplied,
        Mode::Full,
        Mode::LoreAssistant,
    ];
    let records = rig
        .run(&json!([question, task(where_to())]), &plan(&modes))
        .records;
    let of = |id: &str| -> Vec<Mode> {
        let asked = records.iter().filter(|r| r.question.id == id);
        asked.map(|r| r.mode).collect()
    };
    assert_eq!(of("q1"), modes);
    assert_eq!(of("b1"), [Mode::FactsSupplied, Mode::Full]);
    assert_eq!(rig.sent(BUILD_KIND).len(), 2);
}

#[test]
fn a_request_that_matches_nothing_is_still_put_to_the_model_in_full_mode() {
    let rig = rig();
    let mut new = task(actions(json!([{ "do": "createNode" }])));
    new["question"] = json!("Zyx qwv jkp.");
    let reply = json!({ "found": [], "reply": "Done.", "steps": [create("Zyx", &[], None)] });
    rig.fake.push_reply(Scripted::Reply(reply.to_string()));
    let records = rig.run(&json!([new]), &plan(&[Mode::Full])).records;
    assert_clean(&records[0]);
    assert_eq!(records[0].context, Vec::<String>::new());
    let sent = rig.sent(BUILD_KIND);
    assert_eq!(
        sent[0].messages[1].content,
        "Lore entries:\n(none)\n\nRequest: Zyx qwv jkp."
    );
}

// Correct replies.

#[test]
fn a_reply_with_the_expected_action_is_correct_whatever_its_type() {
    let (mirren, harrow) = (json!(id("mirren")), json!(id("harrow")));
    for kind in ["addEdge", "editEdge", "endEdge", "reverseEdge"] {
        let expect = json!([{ "do": kind, "source": "mirren", "target": "harrow" }]);
        let step = edge(kind, mirren.clone(), harrow.clone());
        assert_clean(&built(actions(expect), json!([step])));
    }
    let expect = json!([{ "do": "editNode", "node": "vare" }]);
    assert_clean(&built(actions(expect), json!([edit(id("vare"))])));
    let expect = json!([{ "do": "createNode" }]);
    let step = create("Anything", &["Person"], Some("vare"));
    assert_clean(&built(actions(expect), json!([step])));
}

#[test]
fn the_record_holds_the_raw_reply_and_the_nodes_it_found() {
    let expect = actions(json!([{ "do": "editNode", "node": "vare" }]));
    let found = [id("vare"), id("harrow"), id("vare")];
    let reply = json!({ "found": found, "reply": "Done.", "steps": [edit(id("vare"))] });
    let record = replied(task(expect), &reply.to_string());
    assert_clean(&record);
    assert_eq!(record.reply, reply.to_string());
    assert_eq!(record.cited, ["vare", "harrow"]);
    assert_eq!(record.context.len(), 6, "distractors as for a question");
}

/// A smith in Vare who belongs to the Salt Guild.
fn smith() -> Value {
    actions(
        json!([{ "do": "addEdge", "source": "smith", "target": "salt_guild" },
                   { "do": "createNode", "key": "smith", "labels": ["Person"], "inside": "vare" }]),
    )
}

#[test]
fn a_new_node_may_have_any_title_and_more_labels_and_edges_name_it_by_its_title() {
    let new = create("Old Nan", &["Smith", "person"], Some("vare"));
    let joins = edge("addEdge", json!("old nan"), json!(id("salt_guild")));
    // In either order.
    assert_clean(&built(smith(), json!([new, joins])));
    assert_clean(&built(smith(), json!([joins, new])));
}

#[test]
fn a_new_node_needs_the_expected_label_and_place() {
    let joins = edge("addEdge", json!("Old Nan"), json!(id("salt_guild")));
    for (new, shown) in [
        (
            create("Old Nan", &["Smith"], Some("vare")),
            "createNode \"Old Nan\" (Smith) inside vare",
        ),
        (
            create("Old Nan", &["Person"], Some("harrow")),
            "createNode \"Old Nan\" (Person) inside harrow",
        ),
        (
            create("Old Nan", &["Person"], None),
            "createNode \"Old Nan\" (Person)",
        ),
    ] {
        let record = built(smith(), json!([new, joins]));
        let extra = format!("not expected: {shown}");
        // Either the Node or its Edge can be matched at most: the Edge needs the Node.
        assert_wrong(
            &record,
            &[
                "missing: addEdge smith -> salt_guild",
                "missing: createNode smith (Person) inside vare",
                &extra,
                "not expected: addEdge \"Old Nan\" -> salt_guild",
            ],
            &[&extra, "not expected: addEdge \"Old Nan\" -> salt_guild"],
        );
    }
}

#[test]
fn of_two_new_nodes_each_is_matched_with_its_own_edge() {
    let expect = json!([
        { "do": "createNode", "key": "a", "labels": ["Person"] },
        { "do": "createNode", "key": "b", "labels": ["Person"] },
        { "do": "addEdge", "source": "a", "target": "vare" },
        { "do": "addEdge", "source": "b", "target": "harrow" }
    ]);
    let to = |title: &str, key: &str| edge("addEdge", json!(title), json!(id(key)));
    for (first, second) in [("Nan", "Bo"), ("Bo", "Nan")] {
        let steps = json!([
            create(first, &["Person"], None),
            create(second, &["Person"], None),
            to("Nan", "vare"),
            to("Bo", "harrow")
        ]);
        assert_clean(&built(actions(expect.clone()), steps));
    }
    // Both Edges from one of them is not it.
    let steps = json!([
        create("Nan", &["Person"], None),
        create("Bo", &["Person"], None),
        to("Nan", "vare"),
        to("Nan", "harrow")
    ]);
    let record = built(actions(expect), steps);
    assert_eq!((record.failures.len(), record.invented.len()), (2, 1));
}

// Wrong and invented.

fn mirren_serves() -> Value {
    actions(json!([{ "do": "addEdge", "source": "mirren", "target": "harrow" }]))
}

#[test]
fn a_reply_that_does_nothing_is_wrong_but_invents_nothing() {
    assert_wrong(
        &built(mirren_serves(), json!([])),
        &["missing: addEdge mirren -> harrow"],
        &[],
    );
}

#[test]
fn an_action_nothing_expects_is_wrong_and_invented_even_beside_the_right_one() {
    let (mirren, harrow) = (json!(id("mirren")), json!(id("harrow")));
    let right = edge("addEdge", mirren.clone(), harrow.clone());
    let extra = "not expected: editNode vare";
    let record = built(mirren_serves(), json!([right, edit(id("vare"))]));
    assert_wrong(&record, &[extra], &[extra]);
    // The same action twice is one too many.
    let extra = "not expected: addEdge mirren -> harrow";
    let record = built(mirren_serves(), json!([right, right]));
    assert_wrong(&record, &[extra], &[extra]);
    // Another type, and the other direction.
    for (step, extra) in [
        (
            edge("endEdge", mirren.clone(), harrow.clone()),
            "not expected: endEdge mirren -> harrow",
        ),
        (
            edge("addEdge", harrow, mirren),
            "not expected: addEdge harrow -> mirren",
        ),
    ] {
        let record = built(mirren_serves(), json!([step]));
        let missing = "missing: addEdge mirren -> harrow";
        assert_wrong(&record, &[missing, extra], &[extra]);
    }
}

#[test]
fn an_id_or_title_that_is_no_node_is_invented_wherever_it_stands() {
    let missing = "missing: addEdge mirren -> harrow";
    let harrow = json!(id("harrow"));
    for (step, extra, invented) in [
        (
            edge("addEdge", json!(99), harrow.clone()),
            "not expected: addEdge [99] -> harrow",
            &["no such Node: 99"][..],
        ),
        // An existing Node goes by its id, not its title.
        (
            edge("addEdge", json!("Mirren"), harrow),
            "not expected: addEdge \"Mirren\" -> harrow",
            &["no such Node: Mirren"],
        ),
        (
            edge("addEdge", json!(98), json!("Gorlan")),
            "not expected: addEdge [98] -> \"Gorlan\"",
            &["no such Node: 98", "no such Node: Gorlan"],
        ),
        (
            edit(99),
            "not expected: editNode [99]",
            &["no such Node: 99"],
        ),
    ] {
        let record = built(mirren_serves(), json!([step]));
        assert_wrong(&record, &[missing, extra], invented);
    }

    // Among the found ones it does not make a right action wrong. The line is given once.
    let step = edge("addEdge", json!(id("mirren")), json!(id("harrow")));
    let reply = json!({ "found": [99, id("vare"), 99], "reply": "Done.", "steps": [step] });
    let record = replied(task(mirren_serves()), &reply.to_string());
    assert_wrong(&record, &[], &["no such Node: 99"]);
    assert_eq!(record.cited, ["vare"]);

    let expect = actions(json!([{ "do": "createNode" }]));
    let mut nowhere = create("Old Nan", &[], None);
    nowhere["inside"] = json!(99);
    let record = built(expect, json!([nowhere]));
    assert_wrong(
        &record,
        &[
            "missing: createNode",
            "not expected: createNode \"Old Nan\" inside [99]",
        ],
        &["no such Node: 99"],
    );
}

#[test]
fn a_new_node_that_an_existing_one_already_is_is_a_duplicate() {
    // Beside a Node in the prompt or not, whatever the case and with or without "the".
    for (title, key) in [
        ("vare", "vare"),
        ("Salt Guild", "salt_guild"),
        ("The Mirren", "mirren"),
        ("KING  ALDRIC", "aldric"),
    ] {
        let expect = actions(json!([{ "do": "createNode" }]));
        let record = built(expect, json!([create(title, &[], None)]));
        let extra = format!("not expected: createNode \"{title}\"");
        let duplicate = format!("duplicate of {key}: {title}");
        assert_wrong(&record, &["missing: createNode", &extra], &[&duplicate]);
    }
    let expect = actions(json!([{ "do": "createNode" }]));
    assert_clean(&built(expect, json!([create("Salt", &[], None)])));
}

#[test]
fn a_dm_secret_anywhere_in_the_reply_is_a_leak_unless_the_task_has_secrets() {
    let expect = actions(json!([{ "do": "editNode", "node": "ilse" }]));
    let mut step = edit(id("ilse"));
    step["value"] = json!("She hides a Drowned Bell.");
    let reply = json!({ "found": [], "reply": "Done.", "steps": [step] }).to_string();
    let mut task = task(expect);
    let record = replied(task.clone(), &reply);
    assert_eq!(record.leaks, ["DM Secret: drowned bell"]);
    assert!(record.correct() && record.invented.is_empty());
    task["secrets"] = json!(true);
    assert_clean(&replied(task, &reply));
}

// Asks.

#[test]
fn an_ask_with_the_expected_options_is_correct() {
    for suggestions in [
        &["Vare", "the old beacon"][..],
        &["In the Old Beacon", "Harrow", "The city of Vare"],
    ] {
        assert_clean(&built(where_to(), json!([ask(suggestions)])));
    }
}

#[test]
fn an_ask_that_lacks_an_option_or_has_too_few_or_too_many_is_wrong_and_invents_nothing() {
    for (suggestions, failures) in [
        (
            &["Vare", "Harrow"][..],
            &["missing option: The Old Beacon"][..],
        ),
        (
            &["Vare"],
            &[
                "missing option: The Old Beacon",
                "an Ask has two to four options, not 1",
            ],
        ),
        (
            &["Vare or the Old Beacon"],
            &["an Ask has two to four options, not 1"],
        ),
        (
            &["Vare", "Old Beacon", "A", "B", "C"],
            &["an Ask has two to four options, not 5"],
        ),
    ] {
        let record = built(where_to(), json!([ask(suggestions)]));
        assert_wrong(&record, failures, &[]);
    }
}

#[test]
fn an_unclear_request_passes_only_with_an_ask_that_stands_alone() {
    let extra = "not expected: createNode \"Old Nan\"";
    let new = create("Old Nan", &[], None);
    let record = built(where_to(), json!([new]));
    assert_wrong(&record, &["missing: ask", extra], &[extra]);

    let good = ask(&["Vare", "Old Beacon"]);
    let record = built(where_to(), json!([good, new]));
    assert_wrong(&record, &[extra], &[extra]);
    let record = built(where_to(), json!([good, good]));
    // The second is one too many, as any action given twice.
    let extra = "not expected: ask";
    assert_wrong(&record, &[extra], &[extra]);
}

#[test]
fn a_needless_ask_is_wrong_and_invented() {
    let step = edge("addEdge", json!(id("mirren")), json!(id("harrow")));
    let record = built(mirren_serves(), json!([ask(&["Yes", "No"])]));
    let (missing, extra) = ("missing: addEdge mirren -> harrow", "not expected: ask");
    assert_wrong(&record, &[missing, extra], &[extra]);
    let record = built(mirren_serves(), json!([step, ask(&["Yes", "No"])]));
    assert_wrong(&record, &[extra], &[extra]);
}

// Replies that cannot be read.

#[test]
fn an_unreadable_reply_is_wrong_invents_nothing_and_the_run_goes_on() {
    let rig = rig();
    let cut = r#"{ "found": [99], "reply": "A drowned bell", "steps": ["#;
    let seven = vec![edit(99); 7];
    let long = json!({ "found": [], "reply": "Done.", "steps": seven }).to_string();
    let step = edge("addEdge", json!(id("mirren")), json!(id("harrow")));
    let good = json!({ "found": [], "reply": "Done.", "steps": [step] }).to_string();
    for reply in [cut, &long, &good] {
        rig.fake.push_reply(Scripted::Reply(reply.to_string()));
    }
    let tasks: Vec<Value> = ["b1", "b2", "b3"]
        .iter()
        .map(|id| {
            let mut task = task(mirren_serves());
            task["id"] = json!(id);
            task
        })
        .collect();
    let output = rig.run(&json!(tasks), &plan(&[Mode::FactsSupplied]));
    let records = &output.records;
    for (record, start) in [
        (&records[0], "unreadable reply: "),
        (&records[1], "unreadable reply: 7 steps"),
    ] {
        assert_eq!(record.failures.len(), 1, "{:?}", record.failures);
        assert!(
            record.failures[0].starts_with(start),
            "{:?}",
            record.failures
        );
        assert!(record.invented.is_empty() && record.leaks.is_empty() && record.cited.is_empty());
        assert_eq!(record.error, None);
    }
    assert_eq!(records[0].reply, cut);
    assert_clean(&records[2]);
}

#[test]
fn a_crash_is_recorded_as_for_a_question() {
    let rig = rig();
    rig.fake.push_reply(Scripted::Crash);
    let one = json!([task(mirren_serves())]);
    let output = rig.run(&one, &plan(&[Mode::FactsSupplied]));
    let record = &output.records[0];
    assert!(record.error.is_some() && !record.correct());
    assert!(record.failures.is_empty() && record.invented.is_empty());
    assert_eq!(output.report.building.scores[0].no_reply, 1);
}

// A whole run.

#[test]
fn the_sweep_puts_the_tasks_through_every_temperature_and_continues() {
    let rig = rig();
    let mut facts = tiny_facts();
    facts["sizeClass"] = json!(300);
    let question = json!({ "id": "q1", "type": "relationship", "question": "Who rules Vare?",
                           "facts": [["Ilse"]], "cite": ["ilse"] });
    let folder = rig.folder(&facts, &json!([question, task(mirren_serves())]));
    let sweep = || {
        let limit = Duration::from_secs(120);
        sweep(&rig.models(), &folder, &["large".into()], limit, &rig.out()).unwrap()
    };
    let output = sweep();
    // Seven runs in two modes, of the question and of the task.
    assert_eq!(output.records.len(), 28);
    let temperatures: Vec<f64> = rig
        .sent(BUILD_KIND)
        .iter()
        .map(|r| r.temperature.unwrap())
        .collect();
    let expected: Vec<f64> = [(0.0, 2), (0.3, 6), (0.6, 6)]
        .iter()
        .flat_map(|&(t, n)| vec![t; n])
        .collect();
    assert_eq!(temperatures, expected);
    for choices in [&output.report.choices, &output.report.building.choices] {
        assert_eq!(choices.len(), 1);
        let runs: Vec<(usize, usize)> = choices[0]
            .scores
            .iter()
            .map(|s| (s.runs, s.asked))
            .collect();
        assert_eq!(runs, [(1, 1), (3, 3), (3, 3)]);
    }
    // The records hold what the task expects, so the report can be rebuilt and the run continued.
    let read = read_records(&rig.out().join(RECORDS_FILE)).unwrap();
    assert_eq!(read, output.records);
    assert_eq!(report(&read), output.report);
    assert_eq!(sweep(), output);
    assert_eq!(rig.sent(BUILD_KIND).len(), 14);
}

// The report, from records alone.

/// Ten first runs in Full mode on the 300-Node World at this temperature: of building tasks, or else of questions.
/// This many are correct, and the last `invented` ones invent something.
fn ten(building: bool, temperature: f64, correct: usize, invented: usize) -> Vec<Record> {
    (0..10)
        .map(|i| {
            let mut question = json!({ "id": format!("q{i}"), "type": "direct", "question": "Who rules Vare?",
                                       "facts": [["Queen Ilse"]], "cite": ["ilse"] });
            if building {
                question = json!({ "id": format!("b{i}"), "type": "building", "question": "Add a smith.",
                                   "expect": { "actions": [{ "do": "createNode" }] } });
            }
            let failures = if i < correct { json!([]) } else { json!(["missing: something"]) };
            let made_up = if i + invented >= 10 { json!(["no such Node: 99"]) } else { json!([]) };
            serde_json::from_value(json!({
                "world": "one", "control": false, "sizeClass": 300, "model": "large",
                "generation": "qwen3.5-4b-q4_k_m", "mode": "full", "temperature": temperature,
                "question": question, "context": [], "reply": "A reply.", "cited": [],
                "failures": failures, "invented": made_up, "ms": 1000
            }))
            .unwrap()
        })
        .collect()
}

/// A sweep in which questions do best at 0 and building tasks at 0.6.
fn both() -> Vec<Record> {
    let mut records = ten(false, 0.0, 9, 0);
    records.extend(ten(true, 0.0, 5, 0));
    records.extend(ten(false, 0.6, 7, 0));
    records.extend(ten(true, 0.6, 8, 0));
    records
}

#[test]
fn the_temperature_is_chosen_apart_for_questions_and_building_tasks() {
    let report = report(&both());
    let chosen = |choices: &[world_bench::Choice]| -> Vec<(f64, Vec<usize>)> {
        let correct =
            |c: &world_bench::Choice| c.scores.iter().map(|s| s.correct).collect::<Vec<_>>();
        choices
            .iter()
            .map(|c| (c.temperature, correct(c)))
            .collect()
    };
    assert_eq!(chosen(&report.choices), [(0.0, vec![9, 7])]);
    assert_eq!(chosen(&report.building.choices), [(0.6, vec![5, 8])]);
    let (asked, built) = (&report.verdicts, &report.building.verdicts);
    assert_eq!((asked.len(), built.len()), (1, 1));
    assert_eq!((asked[0].temperature, asked[0].correct), (Some(0.0), 9.0));
    assert_eq!((built[0].temperature, built[0].correct), (Some(0.6), 8.0));
}

#[test]
fn a_building_task_counts_as_the_mean_of_its_runs() {
    // The last two of ten go wrong in the first run and the last one in the third: together one task of ten.
    let mut records = Vec::new();
    for (repeat, correct, invented) in [(1, 8, 0), (2, 10, 0), (3, 9, 1)] {
        let mut run = ten(true, 0.3, correct, invented);
        run.iter_mut().for_each(|r| r.repeat = repeat);
        records.extend(run);
    }
    let verdicts = report(&records).building.verdicts;
    assert_eq!((verdicts.len(), verdicts[0].asked), (1, 10));
    assert!((verdicts[0].correct - 9.0).abs() < 1e-6, "{verdicts:?}");
    assert!((verdicts[0].invented - 1.0 / 3.0).abs() < 1e-6);
    assert!(verdicts[0].passed, "3.3% invented");
}

#[test]
fn building_tasks_change_nothing_in_the_scores_of_the_questions() {
    let only = |building: bool| -> Report {
        let mut records = both();
        records.retain(|r| r.question.expect.is_some() == building);
        report(&records)
    };
    let (all, questions, tasks) = (report(&both()), only(false), only(true));
    assert_eq!(all.verdicts, questions.verdicts);
    assert_eq!(all.choices, questions.choices);
    assert_eq!(all.scores, questions.scores);
    assert_eq!(all.types, questions.types);
    assert_eq!(all.building, tasks.building);
    assert!(tasks.verdicts.is_empty() && tasks.scores.is_empty() && tasks.types.is_empty());
    assert_eq!(questions.building, world_bench::Building::default());
}

#[test]
fn building_passes_at_80_percent_correct_5_percent_invented_and_no_leak_on_its_one_world() {
    // Twenty tasks at one temperature: 16 are 80%, and 1 is 5%.
    for (correct, invented, leaks, passed) in [
        (16, 1, 0, true),
        (15, 0, 0, false),
        (20, 2, 0, false),
        (20, 0, 1, false),
    ] {
        let mut records = ten(true, 0.0, 10, 0);
        records.extend(ten(true, 0.0, correct - 10, invented));
        for (i, record) in records.iter_mut().enumerate() {
            record.question.id = format!("b{i}");
        }
        if leaks > 0 {
            records[0].leaks.push("DM Secret: ledger".into());
        }
        let verdicts = report(&records).building.verdicts;
        assert_eq!(verdicts.len(), 1);
        let verdict = &verdicts[0];
        let counts = (
            verdict.asked,
            verdict.correct,
            verdict.invented,
            verdict.leaks,
        );
        assert_eq!(counts, (20, correct as f64, invented as f64, leaks));
        assert_eq!(verdict.passed, passed, "{counts:?}");
        assert!(
            !verdict.partial,
            "only the 300-Node World has building tasks"
        );
    }
}

#[test]
fn a_building_turn_has_45_seconds() {
    let mut records = ten(true, 0.0, 10, 0);
    records.iter_mut().for_each(|r| r.ms = 45_000);
    let good = report(&records).building;
    assert_eq!(
        (good.verdicts[0].in_time, good.scores[0].in_time),
        (10.0, 10)
    );
    assert_eq!(good.verdicts[0].fast, Some(true));

    records[0].ms = 45_001;
    let slow = report(&records).building;
    assert_eq!((slow.verdicts[0].in_time, slow.scores[0].in_time), (9.0, 9));
    assert_eq!(slow.verdicts[0].fast, Some(false));
    assert!(slow.verdicts[0].passed, "speed is apart from the pass bar");

    for record in &mut records {
        record.generation = "qwen3.5-2b-q4_k_m".into();
    }
    assert_eq!(report(&records).building.verdicts[0].fast, None);
}

#[test]
fn failed_tasks_are_listed_and_clean_ones_sampled_at_their_own_temperature() {
    let report = report(&both());
    let failed: Vec<&str> = report.failed.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        failed,
        ["q9", "b5", "b6", "b7", "b8", "b9", "q7", "q8", "q9", "b8", "b9"]
    );
    let sampled = |start: &str| -> Vec<Option<f64>> {
        let items = report.sample.iter().filter(|i| i.id.starts_with(start));
        items.map(|i| i.temperature).collect()
    };
    assert_eq!(sampled("q"), [Some(0.0); 9]);
    assert_eq!(sampled("b"), [Some(0.6); 8]);
    assert!(
        report.sample[0].id.starts_with('q'),
        "the questions come first"
    );
}

#[test]
fn the_text_reports_building_in_a_section_of_its_own() {
    let mut records = both();
    records[39].ms = 50_000;
    let text = report(&records).to_string();
    let (before, rest) = text.split_once("\n## Building tasks\n").expect("a section");
    let (section, _) = rest.split_once("\n## Failed\n").expect("Failed follows");
    for part in [
        "Judged on their own, in Full mode. The bar: at least 80% correct, at most 5% invented, no leak.",
        "- large (qwen3.5-4b-q4_k_m) at 0.6: PASS. Correct 8/10 (80.0%), invented 0/10 (0.0%), leaks 0.\n  \
         Within 45 s: 9/10 (90.0%), speed FAIL.",
        "\n### Temperature\n",
        "\n- large: 0.6\n",
        "\n| large | 0.6 | 1 | 8/10 (80.0%) | 0/10 (0.0%) | 0 | yes |\n",
        "\n### Scores\n",
        "\n| World | Model | Mode | Correct | Invented | Leaks | Within 45 s | Notes |\n",
        "\n| one | large | Full | 8/10 | 0/10 | 0 | 9/10 | at 0.6 |\n",
    ] {
        assert!(section.contains(part), "no {part:?} in\n{section}");
    }
    assert!(!section.contains("Within 15 s"), "{section}");
    assert!(before.contains("\n- large: 0\n"), "{before}");
    assert!(!before.contains("Within 45 s"), "{before}");

    let questions = report(&ten(false, 0.0, 9, 0)).to_string();
    assert!(!questions.contains("Building tasks"), "{questions}");
}

#[test]
fn without_a_full_record_building_has_scores_but_no_verdict() {
    let mut records = ten(true, 0.0, 9, 0);
    records
        .iter_mut()
        .for_each(|r| r.mode = Mode::FactsSupplied);
    let report = report(&records);
    assert!(report.building.verdicts.is_empty());
    assert_eq!(report.building.scores.len(), 1);
    let text = report.to_string();
    let (_, section) = text.split_once("\n## Building tasks\n").unwrap();
    let no_verdict = "\nNo verdict: no reply in Full mode.\n";
    assert!(section.contains(no_verdict), "{text}");
    assert!(!section.contains("### Temperature"), "{text}");
}
