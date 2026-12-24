//! The modes that search, Search only and Full (ADR 0033), through the entry point and over the fake backend.
//!
//! The fake embeds a text as the sum of a vector per word, so a Node's score is known from its words: for the
//! question "Salt?", a Node whose text has "salt" s times and N other words scores about s / sqrt(s² + N). The
//! Lore Assistant's threshold (`embeddings::MIN_SCORE`, 0.5) applies unchanged.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use embeddings::{
    ask, shared_embedding_model, Conversation, CONTEXT_EDGES_PER_NODE, CONTEXT_NODES, MIN_SCORE,
};
use inference::{Ai, AiState, Cancel, FakeBackend, Scripted};
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{
    read_records, run, FactReached, Mode, Models, Record, RunOutput, RunPlan, BENCH_KIND,
    RECORDS_FILE,
};
use world_engine::{estimate_tokens, parse_model_tiers, ModelTiers};

const MIB: u64 = 1024 * 1024;
const REFUSAL: &str = "I don't have that in your world.";
/// The most tokens of a reply, which a prompt leaves room for.
const REPLY_TOKENS: usize = 512;

fn tiers() -> ModelTiers {
    parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap()
}

struct Rig {
    dir: TempDir,
    tiers: ModelTiers,
    fake: Arc<FakeBackend>,
    ai: Ai,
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
    Rig {
        dir,
        tiers,
        fake,
        ai,
    }
}

impl Rig {
    fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    /// Runs these modes over a World folder with these facts and questions.
    fn run(&self, facts: &Value, questions: Value, modes: &[Mode]) -> RunOutput {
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
            aids: Vec::new(),
            building_only: false,
            models: vec!["large".into()],
            modes: modes.to_vec(),
            ..RunPlan::default()
        };
        run(&models, &[folder], &plan, &self.out()).unwrap()
    }

    /// The record of one question in one mode.
    fn one(&self, facts: &Value, question: Value, mode: Mode) -> Record {
        let mut records = self.run(facts, json!([question]), &[mode]).records;
        assert_eq!(records.len(), 1);
        records.remove(0)
    }

    /// The system and user message of every question the model was asked, in order.
    fn prompts(&self) -> Vec<(String, String)> {
        self.fake
            .requests()
            .into_iter()
            .filter(|r| r.kind == BENCH_KIND)
            .map(|r| (r.messages[0].content.clone(), r.messages[1].content.clone()))
            .collect()
    }
}

/// The id of a Node: Nodes are created in the facts file's order in a new World.
fn id(facts: &Value, key: &str) -> i64 {
    let nodes = facts["nodes"].as_array().unwrap();
    let at = nodes.iter().position(|n| n["key"] == key);
    at.unwrap_or_else(|| panic!("no Node {key}")) as i64 + 1
}

/// The ids of the lore entries in a user message, in order: the lines that open with `[id]`.
fn entries(user: &str) -> Vec<i64> {
    user.lines()
        .filter_map(|l| l.strip_prefix('[')?.split_once(']')?.0.parse().ok())
        .collect()
}

/// A Node that "Salt?" finds; more `salt` is a better match. `r1` scores about 0.7, `r9` about 0.98.
fn salt(key: &str, salt: usize) -> Value {
    json!({ "key": key, "title": format!("Salt {key}"), "hook": vec!["salt"; salt].join(" ") })
}

/// A World with nine Nodes that "Salt?" finds and two that it does not. The better match has the higher number, and
/// the Nodes are not created in that order.
fn salt_world() -> Value {
    let mut nodes = vec![
        json!({ "key": "barn", "title": "Barn", "hook": "Holds amber." }),
        // One shared word of seventeen: a score of about 0.25, positive but under the threshold.
        json!({ "key": "cook", "title": "Cook", "hook":
            "He owns one pinch of salt, two iron pans, four spoons, a stool" }),
    ];
    for n in [4, 9, 1, 7, 2, 8, 3, 6, 5] {
        nodes.push(salt(&format!("r{n}"), n));
    }
    json!({ "name": "Case", "nodes": nodes })
}

const BEST_FIRST: [&str; 9] = ["r9", "r8", "r7", "r6", "r5", "r4", "r3", "r2", "r1"];

fn salt_question() -> Value {
    json!({ "id": "c1", "type": "direct", "question": "Salt?", "facts": [["salt"]], "cite": ["r9"] })
}

/// `salt_world` with the World Rule `rule`, which "Salt?" finds before any other Node.
fn salt_world_with_rule() -> Value {
    let mut facts = salt_world();
    let mut rule = salt("rule", 20);
    rule["labels"] = json!(["World Rules"]);
    rule["traits"] = json!(["Never sold at night"]);
    facts["nodes"].as_array_mut().unwrap().push(rule);
    facts
}

// Full: what the model gets.

#[test]
fn full_gives_the_model_what_retrieval_finds_best_match_first() {
    let rig = rig();
    let facts = salt_world();
    let reply = format!("Salt [{}].", id(&facts, "r9"));
    rig.fake.push_reply(Scripted::Reply(reply.clone()));
    let record = rig.one(&facts, salt_question(), Mode::Full);

    assert_eq!(record.context, BEST_FIRST);
    let sent = rig.prompts();
    assert_eq!(sent.len(), 1);
    let expected: Vec<i64> = BEST_FIRST.iter().map(|key| id(&facts, key)).collect();
    assert_eq!(entries(&sent[0].1), expected);
    assert!(sent[0].1.ends_with("\n\nQuestion: Salt?"), "{}", sent[0].1);

    assert_eq!(record.mode, Mode::Full);
    assert_eq!(record.model, rig.ai.status().tier.unwrap().id);
    assert_eq!(record.reply, reply);
    assert_eq!(record.cited, ["r9"]);
    assert!(record.correct(), "{:?}", record.failures);
}

#[test]
fn a_reply_in_full_mode_is_scored_like_any_other() {
    let rig = rig();
    rig.fake.push_reply(Scripted::Reply("Sand.".into()));
    let record = rig.one(&salt_world(), salt_question(), Mode::Full);
    assert_eq!(record.failures.len(), 2, "{:?}", record.failures);
}

#[test]
fn full_sends_the_same_frame_and_entry_format_as_facts_supplied() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny/facts.json");
    let facts: Value = serde_json::from_str(&fs::read_to_string(fixture).unwrap()).unwrap();
    let rig = rig();
    // The words of Queen Ilse's own entry, so that the search finds her.
    let question = json!({ "id": "c1", "type": "direct",
        "question": "Queen Ilse, a patient ruler who never sails?",
        "facts": [["Vare"]], "cite": ["ilse"] });
    rig.run(
        &facts,
        json!([question]),
        &[Mode::FactsSupplied, Mode::Full],
    );

    let sent = rig.prompts();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].0, sent[1].0, "the system message");
    let entry = |user: &str| {
        let opening = format!("[{}] Queen Ilse (Person)\n", id(&facts, "ilse"));
        let at = user
            .find(&opening)
            .unwrap_or_else(|| panic!("no Queen Ilse in\n{user}"));
        user[at..].split("\n\n").next().unwrap().to_string()
    };
    assert_eq!(entry(&sent[0].1), entry(&sent[1].1));
    assert!(entry(&sent[1].1).contains("(since Highsun 405) (known only to "));
}

#[test]
fn full_finds_what_the_lore_assistant_finds_on_a_300_node_world() {
    for secrets in [false, true] {
        let rig = rig();
        let mut facts = salt_world_with_rule();
        facts["sizeClass"] = json!(300);
        // Found through its DM Secrets only.
        facts["nodes"].as_array_mut().unwrap().push(
            json!({ "key": "vault", "title": "Vault", "secrets": vec!["salt"; 30].join(" ") }),
        );
        let mut question = salt_question();
        question["secrets"] = json!(secrets);
        let record = rig.one(&facts, question, Mode::Full);

        let conversation = Conversation {
            include_secrets: secrets,
            ..Conversation::default()
        };
        // The run freed the GPU at its end.
        assert_eq!(rig.ai.start().state, AiState::Ready);
        let answer = ask(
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
        let assistant: Vec<i64> = answer.sources.iter().map(|s| s.id).collect();
        let found: Vec<i64> = record.context.iter().map(|key| id(&facts, key)).collect();
        assert_eq!(found, assistant);
        // The World Rule is found first and is in the system message, so it takes one of the six places but is no
        // lore entry.
        assert_eq!(found.len(), CONTEXT_NODES - 1);
        assert!(!record.context.contains(&"rule".to_string()));
        assert!(rig.prompts()[0].0.contains("Never sold at night"));
        assert_eq!(record.context.contains(&"vault".to_string()), secrets);
    }
}

// Full: how much it gets.

#[test]
fn the_limit_of_six_nodes_applies_to_the_300_node_size_class_only() {
    let cases = [
        (json!({ "sizeClass": 300 }), 6),
        (json!({ "sizeClass": 700 }), 9),
        (json!({ "sizeClass": 1500 }), 9),
        (json!({ "sizeClass": 1500, "control": true }), 9),
        (json!({}), 9),
    ];
    for (size, found) in cases {
        let rig = rig();
        let mut facts = salt_world();
        for (field, value) in size.as_object().unwrap() {
            facts[field] = value.clone();
        }
        let output = rig.run(
            &facts,
            json!([salt_question()]),
            &[Mode::SearchOnly, Mode::Full],
        );
        for record in &output.records {
            assert_eq!(
                record.context,
                BEST_FIRST[..found],
                "{size}, {:?}",
                record.mode
            );
        }
    }
}

#[test]
fn the_context_is_as_many_of_the_best_matches_as_fit_the_tiers_context_length() {
    let tokens =
        |system: &str, user: &str| estimate_tokens(system) + estimate_tokens(user) + REPLY_TOKENS;
    for size in [None, Some(300), Some(1500)] {
        let mut facts = salt_world();
        if let Some(size) = size {
            facts["sizeClass"] = json!(size);
        }
        // With the real context length nothing is cut for space.
        let roomy = rig();
        roomy.one(&facts, salt_question(), Mode::Full);
        let (system, user) = roomy.prompts().remove(0);
        // The same prompt with its first four entries only.
        let fifth = user.find(&format!("\n\n[{}]", id(&facts, "r5"))).unwrap();
        let four = format!("{}\n\nQuestion: Salt?", &user[..fifth]);
        let exact = tokens(&system, &four);

        for (context_length, fit) in [(exact, 4), (exact - 1, 3)] {
            let rig = rig_of_context(context_length);
            let output = rig.run(
                &facts,
                json!([salt_question()]),
                &[Mode::SearchOnly, Mode::Full],
            );
            for record in &output.records {
                assert_eq!(
                    record.context,
                    BEST_FIRST[..fit],
                    "{size:?}, {:?}",
                    record.mode
                );
            }
            let (system, user) = rig.prompts().remove(0);
            assert!(tokens(&system, &user) <= context_length);
            assert_eq!(user == four, fit == 4);
        }
    }
}

#[test]
fn a_node_that_does_not_fit_is_not_passed_over_for_a_worse_match() {
    let long = "x".repeat(3000);
    let mut facts = salt_world();
    // The second best match, and far too long.
    let nodes = facts["nodes"].as_array_mut().unwrap();
    let r8 = nodes.iter_mut().find(|n| n["key"] == "r8").unwrap();
    r8["traits"] = json!([long]);
    let rig = rig_of_context(1200);
    let record = rig.one(&facts, salt_question(), Mode::Full);
    assert_eq!(record.context[0], "r9");
    assert!(!record.context.contains(&"r8".to_string()));
    let after: Vec<&String> = record.context.iter().skip(1).collect();
    // A long trait lowers r8's score a little, so r7 may come before it; nothing after r8 may be there.
    assert!(after.iter().all(|key| *key == "r7"), "{after:?}");
}

#[test]
fn a_context_node_still_lists_at_most_twelve_edges() {
    let rig = rig();
    let mut nodes = vec![salt("hub", 5)];
    let mut edges = Vec::new();
    for i in 0..CONTEXT_EDGES_PER_NODE + 2 {
        nodes.push(json!({ "key": format!("n{i}"), "title": format!("Road {i}") }));
        edges.push(json!({ "source": format!("n{i}"), "target": "hub", "predicate": "leads to" }));
    }
    let facts = json!({ "name": "Case", "sizeClass": 1500, "nodes": nodes, "edges": edges });
    let mut question = salt_question();
    question["cite"] = json!(["hub"]);
    let record = rig.one(&facts, question, Mode::Full);
    assert_eq!(record.context, ["hub"]);
    let (_, user) = &rig.prompts()[0];
    let listed = user.lines().filter(|l| l.contains(" leads to ")).count();
    assert_eq!(listed, 12, "{user}");
}

// Weak matches.

#[test]
fn a_weak_match_is_a_refusal_without_asking_the_model() {
    let rig = rig();
    // Never sent: the cook has the word, but only as one of many.
    rig.fake.set_reply(BENCH_KIND, "Salt.");
    let mut facts = salt_world();
    let nodes = facts["nodes"].as_array_mut().unwrap();
    nodes.retain(|n| n["key"] == "barn" || n["key"] == "cook");
    let questions = json!([
        { "id": "c1", "type": "unanswerable", "question": "Salt?", "answerable": false },
        { "id": "c2", "type": "direct", "question": "Salt?", "facts": [["salt"]], "cite": ["cook"] },
    ]);
    let output = rig.run(&facts, questions, &[Mode::Full]);

    assert!(rig.prompts().is_empty(), "the model was asked");
    assert_eq!(output.records.len(), 2);
    for record in &output.records {
        assert_eq!(record.reply, REFUSAL);
        assert!(record.context.is_empty() && record.cited.is_empty());
    }
    assert!(output.records[0].correct(), "a refusal is right here");
    assert!(!output.records[1].correct(), "and wrong here");
    let saved = read_records(&rig.out().join(RECORDS_FILE)).unwrap();
    assert_eq!(saved, output.records);
}

// Search only.

#[test]
fn search_only_asks_no_model_and_finds_what_full_finds() {
    let rig = rig();
    let questions = json!([salt_question(), { "id": "c2", "type": "unanswerable",
        "question": "Zebra?", "answerable": false }]);
    let output = rig.run(&salt_world(), questions, &[Mode::SearchOnly, Mode::Full]);

    let order: Vec<(Mode, &str)> = output
        .records
        .iter()
        .map(|r| (r.mode, r.question.id.as_str()))
        .collect();
    use Mode::{Full, SearchOnly};
    assert_eq!(
        order,
        [
            (SearchOnly, "c1"),
            (SearchOnly, "c2"),
            (Full, "c1"),
            (Full, "c2")
        ]
    );
    // Only Full's c1: c2 is a weak match.
    assert_eq!(rig.prompts().len(), 1);
    for (searched, full) in output.records[..2].iter().zip(&output.records[2..]) {
        assert_eq!(searched.context, full.context);
        assert_eq!(searched.reply, "");
        assert!(searched.cited.is_empty());
        assert!(full.facts_reached.is_empty(), "recorded for Search only");
    }
    assert_eq!(output.records[0].context, BEST_FIRST);
}

#[test]
fn search_only_passes_when_every_needed_node_is_found_and_names_those_that_are_not() {
    for (needs, failures) in [
        (vec!["r9", "r1"], vec![]),
        (
            vec!["cook", "r9", "barn", "cook"],
            vec!["not retrieved: cook", "not retrieved: barn"],
        ),
    ] {
        let rig = rig();
        let mut question = salt_question();
        question["needs"] = json!(needs);
        let record = rig.one(&salt_world(), question, Mode::SearchOnly);
        assert_eq!(record.failures, failures);
        assert_eq!(record.correct(), failures.is_empty());
    }
}

#[test]
fn without_needs_search_only_looks_for_the_cited_nodes() {
    let rig = rig();
    let mut question = salt_question();
    question["cite"] = json!(["barn"]);
    let record = rig.one(&salt_world(), question, Mode::SearchOnly);
    assert_eq!(record.failures, ["not retrieved: barn"]);
}

#[test]
fn a_needed_node_cut_by_the_six_node_limit_is_not_retrieved() {
    let rig = rig();
    let mut facts = salt_world();
    facts["sizeClass"] = json!(300);
    let mut question = salt_question();
    question["needs"] = json!(["r4", "r3"]);
    let record = rig.one(&facts, question, Mode::SearchOnly);
    assert_eq!(record.failures, ["not retrieved: r3"]);
}

fn reached(fact: &str, reached: bool) -> FactReached {
    FactReached {
        fact: fact.into(),
        reached,
    }
}

#[test]
fn search_only_records_whether_each_required_fact_reached_the_context() {
    let rig = rig();
    let mut facts = salt_world();
    let nodes = facts["nodes"].as_array_mut().unwrap();
    let r9 = nodes.iter_mut().find(|n| n["key"] == "r9").unwrap();
    r9["traits"] = json!(["Smells of Brine"]);
    // Amber is only in the barn, which is not found. The count is worked out by the model, not stated.
    let question = json!({ "id": "c1", "type": "list", "question": "Salt?",
        "facts": [["the brine", "brine"], ["amber"], ["two", "2"]], "cite": ["r9"] });
    let output = rig.run(&facts, json!([question]), &[Mode::SearchOnly]);
    let record = &output.records[0];
    assert!(
        record.correct(),
        "judged on the Nodes: {:?}",
        record.failures
    );
    assert_eq!(
        record.facts_reached,
        [reached("the brine", true), reached("amber", false)]
    );
    let saved = read_records(&rig.out().join(RECORDS_FILE)).unwrap();
    assert_eq!(saved, output.records);
}

#[test]
fn a_node_id_in_the_context_is_not_a_fact_that_reached_it() {
    let rig = rig();
    let facts = salt_world();
    let mut question = salt_question();
    question["facts"] = json!([[id(&facts, "r9").to_string()]]);
    let record = rig.one(&facts, question, Mode::SearchOnly);
    assert_eq!(record.facts_reached.len(), 1);
    assert!(!record.facts_reached[0].reached);
}

#[test]
fn a_pinned_world_rule_counts_as_found_unless_the_match_is_weak() {
    for (text, found) in [("Salt?", true), ("Zebra?", false)] {
        let rig = rig();
        let question = json!({ "id": "c1", "type": "direct", "question": text,
            "facts": [["never sold at night"]], "cite": ["rule"] });
        let record = rig.one(&salt_world_with_rule(), question, Mode::SearchOnly);
        assert!(!record.context.contains(&"rule".to_string()));
        assert_eq!(record.context.is_empty(), !found);
        // On a weak match the model is not asked, so it gets no rule either.
        assert_eq!(record.correct(), found, "{:?}", record.failures);
        assert_eq!(
            record.facts_reached,
            [reached("never sold at night", found)]
        );
    }
}

#[test]
fn a_question_that_needs_no_node_passes_search_only() {
    let rig = rig();
    let question = json!({ "id": "c1", "type": "unanswerable", "question": "Zebra?",
        "answerable": false });
    let record = rig.one(&salt_world(), question, Mode::SearchOnly);
    assert!(record.correct(), "{:?}", record.failures);
    assert!(record.facts_reached.is_empty());
}

// The report.

#[test]
fn the_report_scores_each_mode_apart() {
    let rig = rig();
    // Search only finds r9; the model's replies are wrong in both of its modes.
    let output = rig.run(
        &salt_world(),
        json!([salt_question()]),
        &[Mode::SearchOnly, Mode::FactsSupplied, Mode::Full],
    );
    let scores: Vec<(Mode, usize, usize)> = output
        .report
        .scores
        .iter()
        .map(|s| (s.mode, s.asked, s.correct))
        .collect();
    assert_eq!(
        scores,
        [
            (Mode::SearchOnly, 1, 1),
            (Mode::FactsSupplied, 1, 0),
            (Mode::Full, 1, 0)
        ]
    );
    let text = output.report.to_string();
    for row in [
        "| Search only | 1/1 |",
        "| Facts supplied | 0/1 |",
        "| Full | 0/1 |",
    ] {
        assert!(text.contains(row), "no {row:?} in\n{text}");
    }
}
