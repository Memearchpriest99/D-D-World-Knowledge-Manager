//! Checking a World folder against the writing rules of ADR 0033, with no AI backend: `check` takes none.
use crate::common::{tiers, tiny, tiny_facts, who_rules, who_rules_with};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use inference::FakeBackend;
use serde_json::{json, Value};
use tempfile::TempDir;
use world_bench::{check, run, BenchError, Check, Mode, Models, RunPlan};
use world_engine::{estimate_tokens, ModelTiers};

/// The counts of a World of 300, 700 and 1,500 Nodes: ADR 0033's table, with five more `secret` questions on the
/// 300-Node World, about who knows a fact and whether they hide it (ADR 0034).
const ADR_COUNTS: [(&str, usize, usize, usize); 9] = [
    ("direct", 3, 7, 15),
    ("relationship", 4, 9, 20),
    ("chain", 6, 14, 30),
    ("time", 5, 12, 25),
    ("list", 3, 7, 15),
    ("rumor", 2, 5, 10),
    ("secret", 8, 7, 15),
    ("unanswerable", 4, 9, 20),
    ("membership", 4, 9, 20),
];

/// The real tiers with another context length on each.
fn tiers_of(context_length: usize) -> ModelTiers {
    let mut tiers = tiers();
    for tier in tiers.backends.iter_mut().flat_map(|b| &mut b.tiers) {
        tier.context_length = u32::try_from(context_length).unwrap();
    }
    tiers
}

/// A World folder named `case` with these facts and questions.
fn folder(facts: &Value, questions: &Value) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("case");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
    fs::write(folder.join("questions.json"), questions.to_string()).unwrap();
    (dir, folder)
}

fn check_with(facts: &Value, questions: &Value, tiers: &ModelTiers) -> Check {
    let (_dir, folder) = folder(facts, questions);
    check(&folder, tiers).unwrap()
}

fn check_of(facts: &Value, questions: &Value) -> Check {
    check_with(facts, questions, &tiers())
}

/// The reasons given for the one question asked of the fixture World.
fn reasons(question: Value) -> Vec<String> {
    let id = question["id"].as_str().unwrap().to_string();
    let found = check_of(&tiny_facts(), &json!([question]));
    found
        .problems
        .into_iter()
        .map(|p| {
            assert_eq!(p.question.as_ref(), Some(&id), "{}", p.reason);
            p.reason
        })
        .collect()
}

/// Asserts that there is exactly one reason and that it contains each of `parts`.
fn assert_one(reasons: &[String], parts: &[&str]) {
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    for part in parts {
        assert!(reasons[0].contains(part), "no {part:?} in {reasons:?}");
    }
}

// A good World.

#[test]
fn a_good_world_has_no_problems() {
    let found = check(&tiny(), &tiers()).unwrap();
    assert_eq!(found.problems, []);
    assert_eq!(found.world, "tiny");
}

#[test]
fn a_check_writes_nothing_to_the_world_folder() {
    let (_dir, folder) = folder(&tiny_facts(), &json!([who_rules()]));
    check(&folder, &tiers()).unwrap();
    let mut files: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["facts.json", "questions.json"]);
    assert_eq!(
        fs::read_dir(folder.parent().unwrap()).unwrap().count(),
        1,
        "nothing beside it either"
    );
}

// The question's text.

#[test]
fn a_question_that_contains_its_own_answer_is_refused() {
    for text in [
        "Which city does Queen Ilse rule?",
        // Another accepted spelling, in other case, before a possessive.
        "Whose city is ILSE\u{2019}s?",
    ] {
        let found = reasons(who_rules_with("question", json!(text)));
        assert_one(&found, &["contains its own answer", "Ilse"]);
    }
    // Any one of several facts is enough.
    let question = json!({ "id": "c1", "type": "list", "question": "Who joined the Salt Guild with Mirren?",
        "facts": [["Tam Oake", "Tam"], ["Mirren"]], "cite": ["tam", "mirren"] });
    assert_one(&reasons(question), &["contains its own answer", "Mirren"]);
}

#[test]
fn a_number_is_the_same_with_and_without_its_thousands_separator() {
    let mut facts = tiny_facts();
    assert_eq!(facts["nodes"][2]["key"], "ilse");
    facts["nodes"][2]["hook"] = json!("Crowned under 1,500 candles.");
    let reasons = |text: &str| -> Vec<String> {
        let question = json!({ "id": "c1", "type": "direct", "question": text,
                               "facts": [["1500"]], "cite": ["ilse"] });
        let found = check_of(&facts, &json!([question]));
        found.problems.into_iter().map(|p| p.reason).collect()
    };
    let good = reasons("How many candles did Queen Ilse have?");
    assert!(good.is_empty(), "the context states it: {good:?}");
    let given_away = reasons("Who was crowned under 1,500 candles?");
    assert_one(&given_away, &["contains its own answer", "1500"]);
}

#[test]
fn an_answer_inside_a_longer_word_does_not_give_it_away() {
    let text = "Who rules the city where the Ilsean fleet lies?";
    let found = reasons(who_rules_with("question", json!(text)));
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_yes_or_no_question_is_refused() {
    for text in [
        "Does Tam Oake serve Harrow?",
        "is Vare in Harrow?",
        "Isn\u{2019}t Vare in Harrow?",
        "Didn't Tam Oake serve Harrow?",
        "In year 405, was Tam Oake a pilot?",
        "When the Salt War ended, had Harrow won?",
        "Vare is a city. Is it in Harrow?",
    ] {
        let found = reasons(who_rules_with("question", json!(text)));
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(found[0].contains("yes/no"), "{text}: {found:?}");
    }
}

#[test]
fn an_open_question_is_not_taken_for_a_yes_or_no_one() {
    for text in [
        "Who rules Vare?",
        "When was Harrow founded?",
        "In which kingdom is Vare?",
        "Which members of the Salt Guild, if any, are pilots?",
        "Of the members of the Salt Guild, who serves Harrow?",
        "Who, had the war been lost, would rule Vare?",
        "Vare is a city. Who rules it?",
        "Name the ruler of Vare.",
    ] {
        let found = reasons(who_rules_with("question", json!(text)));
        assert!(found.is_empty(), "{text}: {found:?}");
    }
}

#[test]
fn a_question_whose_answer_is_yes_or_no_is_refused_however_it_is_put() {
    let mut question = who_rules_with("question", json!("Say whether Tam Oake serves Harrow."));
    question["facts"] = json!([["Yes"]]);
    let found = reasons(question);
    assert!(found.iter().any(|r| r.contains("yes/no")), "{found:?}");
}

// Facts and citations.

#[test]
fn a_required_fact_the_world_does_not_hold_is_refused() {
    let found = reasons(who_rules_with(
        "facts",
        json!([["Queen Ilsabet", "Ilsabet"]]),
    ));
    assert_one(&found, &["Queen Ilsabet", "not in the World's facts"]);
}

#[test]
fn one_accepted_spelling_in_the_context_is_enough() {
    let found = reasons(who_rules_with(
        "facts",
        json!([["Her Majesty", "Queen Ilse"]]),
    ));
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_required_fact_the_needed_nodes_do_not_give_is_refused_even_when_a_distractor_does() {
    // Queen Ilse is on no line of Tam Oake's entry. The distractors depend on the question's id, so over 12 ids
    // some of the prompts sent hold her.
    let questions: Vec<Value> = (0..12)
        .map(|i| {
            let mut question = who_rules_with("cite", json!(["tam"]));
            question["id"] = json!(format!("c{i}"));
            question
        })
        .collect();
    let found = check_of(&tiny_facts(), &json!(questions)).problems;
    assert_eq!(found.len(), 12, "{found:?}");
    for (i, problem) in found.iter().enumerate() {
        assert_eq!(problem.question, Some(format!("c{i}")));
        assert!(problem.reason.contains("Queen Ilse"), "{problem:?}");
        assert!(
            problem.reason.contains("not in the Facts supplied context"),
            "{problem:?}"
        );
    }
}

#[test]
fn a_secret_is_told_to_every_question() {
    let plain = json!({ "id": "c1", "type": "secret",
        "question": "What lies beneath the palace in Vare?",
        "facts": [["drowned bell"]], "cite": ["ilse"] });
    let mut marked = plain.clone();
    marked["secrets"] = json!(true);
    for question in [plain, marked] {
        let found = reasons(question);
        assert!(found.is_empty(), "{found:?}");
    }
}

#[test]
fn dates_audiences_world_rules_and_the_timeline_are_told() {
    for (fact, cite) in [
        ("12 Thaw 1 AK", json!(["founding"])),
        ("since Highsun 405", json!(["ilse"])),
        // An Audience of an Edge of Queen Ilse.
        ("Mirren", json!(["ilse", "mirren"])),
        ("cannot be spoken", json!(["tide_rule"])),
        ("3 Highsun 412", json!([])),
    ] {
        let mut question = who_rules_with("facts", json!([[fact]]));
        question["cite"] = cite;
        let found = reasons(question);
        assert!(found.is_empty(), "{fact}: {found:?}");
    }
}

#[test]
fn the_id_of_a_node_and_the_instructions_are_not_facts() {
    // The Night Market is Node 9, named as [9] in Queen Ilse's entry; "unconfirmed" is in the system prompt only.
    for fact in ["9", "unconfirmed"] {
        let found = reasons(who_rules_with("facts", json!([[fact]])));
        assert_one(&found, &[fact, "not in the World's facts"]);
    }
}

#[test]
fn a_count_in_a_list_question_is_not_looked_for() {
    let question = |kind: &str| {
        json!({ "id": "c1", "type": kind, "question": "How many members does the Salt Guild have?",
            "facts": [["two", "2"]], "cite": ["salt_guild"] })
    };
    let found = reasons(question("list"));
    assert!(found.is_empty(), "{found:?}");
    assert_one(
        &reasons(question("direct")),
        &["two", "not in the Facts supplied context"],
    );
}

#[test]
fn an_answerable_question_needs_a_required_fact_and_an_unanswerable_one_does_not() {
    for facts in [json!([]), json!([["Queen Ilse"], []])] {
        assert_one(
            &reasons(who_rules_with("facts", facts)),
            &["no required fact"],
        );
    }
    let unanswerable = json!({ "id": "c1", "type": "unanswerable",
        "question": "Who forged the crown of Vare?", "answerable": false });
    assert!(reasons(unanswerable).is_empty());
}

#[test]
fn a_key_no_node_has_is_a_problem_and_the_other_questions_are_still_checked() {
    let mut bad_cite = who_rules_with("cite", json!(["ilsa"]));
    bad_cite["id"] = json!("c1");
    let mut bad_need = who_rules_with("needs", json!(["ilse", "vere"]));
    bad_need["id"] = json!("c2");
    let mut own_answer = who_rules_with("question", json!("What does Ilse rule?"));
    own_answer["id"] = json!("c3");
    let found = check_of(&tiny_facts(), &json!([bad_cite, bad_need, own_answer]));
    let ids: Vec<Option<&str>> = found
        .problems
        .iter()
        .map(|p| p.question.as_deref())
        .collect();
    assert_eq!(ids, [Some("c1"), Some("c2"), Some("c3")]);
    assert!(found.problems[0].reason.contains("ilsa"));
    assert!(found.problems[1].reason.contains("vere"));
    assert!(found.problems[2].reason.contains("contains its own answer"));
    // The review leaves the unknown key out.
    let needed: Vec<&str> = found.questions[1]
        .needed
        .iter()
        .map(|n| n.key.as_str())
        .collect();
    assert_eq!(needed, ["ilse"]);
}

#[test]
fn a_required_citation_the_context_does_not_name_is_refused() {
    // The hub has two more Edges than an entry lists, oldest first.
    let mut nodes = vec![json!({ "key": "hub", "title": "Hub", "hook": "A crossroads." })];
    let mut edges = Vec::new();
    for i in 0..14 {
        nodes.push(json!({ "key": format!("n{i}"), "title": format!("Road {i}") }));
        edges.push(json!({ "source": format!("n{i}"), "target": "hub", "predicate": "leads to" }));
    }
    let facts = json!({ "name": "Case", "nodes": nodes, "edges": edges });
    let question = |cite: &str| {
        json!([{ "id": "c1", "type": "direct", "question": "What is the hub?",
            "facts": [["crossroads"]], "cite": ["hub", cite], "needs": ["hub"] }])
    };
    assert_eq!(check_of(&facts, &question("n11")).problems, []);
    let found = check_of(&facts, &question("n12")).problems;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].reason.contains("n12"), "{found:?}");
    assert!(found[0].reason.contains("cannot be cited"), "{found:?}");
}

// Limits.

#[test]
fn a_300_node_question_needs_at_most_six_nodes() {
    let seven = json!(["ilse", "vare", "harrow", "tam", "mirren", "aldric", "beacon"]);
    // Six different Nodes, one of them twice.
    let six = json!(["ilse", "vare", "harrow", "tam", "mirren", "aldric", "ilse"]);
    let found = |size: Option<u32>, control: bool, needs: &Value| -> Vec<String> {
        let mut facts = tiny_facts();
        facts["control"] = json!(control);
        if let Some(size) = size {
            facts["sizeClass"] = json!(size);
        }
        // The World's own problems are the type counts of this one-question World.
        check_of(&facts, &json!([who_rules_with("needs", needs.clone())]))
            .problems
            .into_iter()
            .filter(|p| p.question.is_some())
            .map(|p| p.reason)
            .collect()
    };
    assert_one(&found(Some(300), false, &seven), &["7"]);
    assert!(found(Some(300), false, &six).is_empty());
    for (size, control) in [(Some(700), false), (Some(1500), false), (None, false)] {
        assert!(found(size, control, &seven).is_empty(), "{size:?}");
    }
    // The control is asked the 300-Node World's questions.
    assert_one(&found(Some(1500), true, &seven), &["7"]);
}

/// A World of 40 long Nodes, and a question that needs the first `needed` of them.
fn long_world(needed: usize) -> (Value, Value) {
    let nodes: Vec<Value> = (0..40)
        .map(|i| {
            json!({ "key": format!("n{i}"), "title": format!("Hall {i}"),
            "traits": ["Cold stone and old smoke. ".repeat(20)] })
        })
        .collect();
    let needs: Vec<String> = (0..needed).map(|i| format!("n{i}")).collect();
    let question = json!([{ "id": "c1", "type": "direct", "question": "What are the halls made of?",
        "facts": [["cold stone"]], "cite": ["n0"], "needs": needs }]);
    (json!({ "name": "Case", "nodes": nodes }), question)
}

#[test]
fn needed_nodes_that_do_not_fit_the_context_are_refused_on_any_world() {
    let (facts, question) = long_world(40);
    // Two backends with two tiers each, and one problem.
    let found = check_of(&facts, &question).problems;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].question.as_deref(), Some("c1"));
    assert!(found[0].reason.contains("do not fit"), "{found:?}");
    assert!(found[0].reason.contains("4096"), "{found:?}");

    // The length comes from the tier file.
    assert_eq!(check_with(&facts, &question, &tiers_of(32768)).problems, []);
    let mut one_small = tiers_of(32768);
    one_small.backends[1].tiers[0].context_length = 4096;
    assert_eq!(check_with(&facts, &question, &one_small).problems, found);
}

#[test]
fn the_context_must_also_hold_the_reply() {
    // Eight Nodes are needed, so a run adds no distractor and sends exactly the prompt that is measured.
    let (facts, question) = long_world(8);
    let (dir, folder) = folder(&facts, &question);
    let gib = 1024 * 1024 * 1024;
    let fake = Arc::new(FakeBackend::new(vec![FakeBackend::gpu(
        1,
        "Test GPU",
        8 * gib,
        7 * gib,
        false,
    )]));
    let models = Models {
        backends: vec![fake.clone()],
        tiers: tiers(),
        settings_file: dir.path().join("ai-settings.json"),
        lock_file: dir.path().join("run.lock"),
    };
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into()],
        modes: vec![Mode::FactsSupplied],
        ..RunPlan::default()
    };
    run(
        &models,
        std::slice::from_ref(&folder),
        &plan,
        &dir.path().join("out"),
    )
    .unwrap();
    let requests = fake.requests();
    let sent = requests.last().unwrap();
    let prompt: usize = sent
        .messages
        .iter()
        .map(|m| estimate_tokens(&m.content))
        .sum();
    // A reply may take 512 tokens.
    let exact = prompt + 512;
    assert_eq!(check(&folder, &tiers_of(exact)).unwrap().problems, []);
    let found = check(&folder, &tiers_of(exact - 1)).unwrap().problems;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].reason.contains("do not fit"), "{found:?}");
}

// Question types.

/// Unanswerable questions, which no other rule touches, with this many of each type.
fn mix(counts: &[(&str, usize)]) -> Value {
    let mut questions = Vec::new();
    for (kind, count) in counts {
        for i in 0..*count {
            questions.push(json!({ "id": format!("{kind}-{i}"), "type": kind,
                "question": "Who forged the crown of Vare?", "answerable": false }));
        }
    }
    json!(questions)
}

#[test]
fn the_counts_per_type_must_be_those_of_the_size_class() {
    let small: Vec<(&str, usize)> = ADR_COUNTS.iter().map(|c| (c.0, c.1)).collect();
    let middle: Vec<(&str, usize)> = ADR_COUNTS.iter().map(|c| (c.0, c.2)).collect();
    let large: Vec<(&str, usize)> = ADR_COUNTS.iter().map(|c| (c.0, c.3)).collect();
    let found = |size: u32, control: bool, counts: &[(&str, usize)]| {
        let facts = json!({ "name": "Case", "sizeClass": size, "control": control,
            "nodes": [{ "key": "vare", "title": "Vare" }] });
        check_of(&facts, &mix(counts)).problems
    };
    assert_eq!(found(300, false, &small), []);
    assert_eq!(found(700, false, &middle), []);
    assert_eq!(found(1500, false, &large), []);
    // The control is padded to 1,500 Nodes and asked the 300-Node World's questions.
    assert_eq!(found(1500, true, &small), []);
    assert_eq!(found(1500, true, &large).len(), 9);

    let mut wrong = small.clone();
    wrong[3].1 = 4; // time, one short
    wrong[5].1 = 0; // rumor, none at all
    wrong[8].1 = 6; // membership, two over
    let problems = found(300, false, &wrong);
    assert_eq!(problems.len(), 3, "{problems:?}");
    for (problem, parts) in problems.iter().zip([
        ["time", "4", "5"],
        ["rumor", "0", "2"],
        ["membership", "6", "4"],
    ]) {
        assert_eq!(problem.question, None);
        for part in parts {
            assert!(problem.reason.contains(part), "no {part} in {problem:?}");
        }
    }
}

#[test]
fn a_type_that_adr_0033_does_not_have_is_refused_on_any_world() {
    let found = reasons(who_rules_with("type", json!("relationships")));
    assert_one(&found, &["relationships"]);
}

#[test]
fn a_secret_question_marked_secrets_off_is_counted_but_not_checked() {
    let small: Vec<(&str, usize)> = ADR_COUNTS.iter().map(|c| (c.0, c.1)).collect();
    let mut facts = tiny_facts();
    facts["sizeClass"] = json!(300);
    let mut questions = mix(&small);
    let first = ADR_COUNTS.iter().take_while(|c| c.0 != "secret");
    let first: usize = first.map(|c| c.1).sum();
    // Two of the `secret` ones, the first with a mistake that nobody needs to correct any more. And a `direct` one,
    // which is not skipped.
    for place in [first, first + 1, 0] {
        questions[place]["secrets"] = json!(false);
    }
    questions[first]["question"] = json!("Is Vare a city?");
    let found = check_of(&facts, &questions);
    // The skipped ones still count for the mix of types, so a World from before the change stays valid.
    assert_eq!(found.problems, []);
    assert_eq!(found.skipped, 2);
    assert_eq!(found.questions.len(), 37);
    let text = found.to_string();
    let top = "World case: no problems\nSkipped 2 secret questions marked as asked with secrets off.\n\ndirect-0 (direct)\n";
    assert!(text.starts_with(top), "{text}");

    // One, after the problems. None: no line, as the sheet of the fixture shows.
    // The mark alone does not spare a question of another type.
    let mut wrong = who_rules_with("question", json!("Which city does Ilse rule?"));
    wrong["secrets"] = json!(false);
    let mut off = who_rules_with("id", json!("c2"));
    off["type"] = json!("secret");
    off["secrets"] = json!(false);
    let text = check_of(&tiny_facts(), &json!([wrong, off])).to_string();
    assert!(
        text.contains(
            "\nSkipped 1 secret question marked as asked with secrets off.\n\nc1 (relationship)\n"
        ),
        "{text}"
    );
    assert!(text.starts_with("World case: 1 problem\n- c1: "), "{text}");
}

#[test]
fn a_size_class_other_than_300_700_or_1500_is_refused() {
    let mut facts = tiny_facts();
    facts["sizeClass"] = json!(500);
    let (_dir, folder) = folder(&facts, &json!([who_rules()]));
    let error = check(&folder, &tiers()).unwrap_err();
    assert!(matches!(error, BenchError::Json(..)), "{error:?}");
    assert!(error.to_string().contains("500"), "{error}");
}

#[test]
fn a_world_that_cannot_be_made_is_an_error() {
    let mut facts = tiny_facts();
    facts["nodes"][1]["key"] = json!("vare");
    let (_dir, folder) = folder(&facts, &json!([who_rules()]));
    let error = check(&folder, &tiers()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    assert!(error.to_string().contains("vare"), "{error}");
}

// The review sheet.

#[test]
fn every_question_is_shown_with_the_nodes_it_needs() {
    let found = check(&tiny(), &tiers()).unwrap();
    let shown: Vec<(&str, Vec<&str>)> = found
        .questions
        .iter()
        .map(|r| {
            let keys = r.needed.iter().map(|n| n.key.as_str()).collect();
            (r.question.id.as_str(), keys)
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("q001", vec!["ilse"]),
            ("q002", vec!["ilse", "vare", "harrow"]),
            ("q003", vec!["tam", "mirren"]),
            ("q004", vec![]),
            ("q005", vec!["ilse"]),
            (
                "q006",
                vec![
                    "tam",
                    "mirren",
                    "salt_guild",
                    "harrow",
                    "vare",
                    "ilse",
                    "aldric"
                ]
            ),
            ("b001", vec!["mirren", "harrow"]),
            ("b002", vec!["vare", "salt_guild"]),
            ("b003", vec!["lantern", "vare"]),
            ("b004", vec!["harrow", "vare", "beacon"]),
        ]
    );
    // The entry is what the model gets, secrets included, whether or not the question is marked with them.
    for node in [&found.questions[0].needed[0], &found.questions[4].needed[0]] {
        assert!(
            node.entry.starts_with("[3] Queen Ilse (Person)\nHook: "),
            "{}",
            node.entry
        );
        assert!(node.entry.contains("drowned bell"), "{}", node.entry);
    }
}

#[test]
fn the_review_sheet_shows_problems_facts_wrong_values_and_needed_nodes() {
    let good = check(&tiny(), &tiers()).unwrap().to_string();
    assert!(
        good.starts_with("World tiny: no problems\n\nq001 "),
        "{good}"
    );
    for block in [
        "\n\nq001 (relationship)\nQuestion: Who rules Vare?\nFact: Queen Ilse / Ilse\n\
         Wrong value: Aldric\nCite: ilse\nNeeds: ilse\n[3] Queen Ilse (Person)\n",
        "\nFact: Tam Oake / Tam\nFact: Mirren\nWrong value: Ilse\nCite: tam, mirren\nNeeds: tam, mirren\n",
        "\n\nq004 (unanswerable)\nQuestion: Who forged the crown of Vare?\n\
         Answer: none, the model must refuse\n\nq005 (secret)\n",
    ] {
        assert!(good.contains(block), "no {block:?} in\n{good}");
    }

    let mut facts = tiny_facts();
    facts["sizeClass"] = json!(300);
    let mut counts: Vec<(&str, usize)> = ADR_COUNTS.iter().map(|c| (c.0, c.1)).collect();
    counts[0].1 = 2;
    let mut questions = mix(&counts);
    questions[2] = who_rules_with("question", json!("Which city does Ilse rule?"));
    let found = check_of(&facts, &questions);
    assert_eq!(found.problems.len(), 2, "{:?}", found.problems);
    let expected = format!(
        "World case: 2 problems\n- {}\n- c1: {}\n\n",
        found.problems[0].reason, found.problems[1].reason
    );
    let sheet = found.to_string();
    assert!(sheet.starts_with(&expected), "{sheet}");
}

// Ids.

#[test]
fn a_question_id_used_twice_is_reported_on_each_later_question() {
    let mut other = who_rules();
    other["id"] = json!("c2");
    let questions = json!([who_rules(), other, who_rules(), who_rules()]);
    let found = check_of(&tiny_facts(), &questions);
    assert_eq!(found.questions.len(), 4);
    let ids: Vec<Option<&str>> = found
        .problems
        .iter()
        .map(|p| p.question.as_deref())
        .collect();
    assert_eq!(ids, [Some("c1"), Some("c1")], "{:?}", found.problems);
    for problem in &found.problems {
        assert_eq!(problem.reason, "another question has the same id");
    }
}

// Building tasks.

/// A good building task: a new Node with an Edge, and an Edge that ends.
fn building_task() -> Value {
    json!({ "id": "c1", "type": "building", "question": "Can you add a smith in Vare, and end the Lantern's stay?",
            "needs": ["vare", "salt_guild", "lantern"],
            "expect": { "actions": [
                { "do": "createNode", "key": "smith", "labels": ["Person"], "inside": "vare" },
                { "do": "addEdge", "source": "smith", "target": "salt_guild" },
                { "do": "endEdge", "source": "lantern", "target": "vare" }] } })
}

/// `building_task` with these actions expected.
fn expecting(actions: Value) -> Value {
    let mut task = building_task();
    task["expect"] = json!({ "actions": actions });
    task
}

#[test]
fn a_good_building_task_has_no_problems() {
    assert_eq!(reasons(building_task()), Vec::<String>::new());
    let mut unclear = building_task();
    unclear["expect"] = json!({ "ask": [["Vare"], ["The Old Beacon", "Old Beacon"]] });
    assert_eq!(reasons(unclear), Vec::<String>::new());
}

#[test]
fn expect_and_the_type_building_go_together() {
    let mut task = building_task();
    task.as_object_mut().unwrap().remove("expect");
    assert_one(&reasons(task), &["a building task needs expect"]);
    let mut question = building_task();
    question["type"] = json!("direct");
    assert_one(
        &reasons(question),
        &["expect is only for the type building"],
    );
}

#[test]
fn a_building_task_has_no_facts_no_wrong_values_and_is_answerable() {
    for (field, value) in [
        ("facts", json!([["Vare"]])),
        ("forbidden", json!(["Aldric"])),
        ("answerable", json!(false)),
    ] {
        let mut task = building_task();
        task[field] = value;
        let expected = "a building task has expect in place of facts, forbidden and answerable";
        // A required fact in the request's own words is reported too.
        let found = reasons(task);
        assert!(found.iter().any(|r| r == expected), "{field}: {found:?}");
    }
}

#[test]
fn a_key_in_expect_that_no_node_has_is_a_problem_and_stops_a_run() {
    for actions in [
        json!([{ "do": "createNode", "inside": "vere" }]),
        json!([{ "do": "editNode", "node": "vere" }]),
        json!([{ "do": "addEdge", "source": "vare", "target": "vere" }]),
        json!([{ "do": "endEdge", "source": "vere", "target": "vare" }]),
    ] {
        let found = reasons(expecting(actions));
        assert_one(&found, &["vere", "no Node has that key"]);
    }
    // A new Node can be named by an addEdge alone, and only when it is in the list.
    let create = json!({ "do": "createNode", "key": "smith" });
    let edit = json!([create, { "do": "editNode", "node": "smith" }]);
    assert_one(
        &reasons(expecting(edit)),
        &["smith", "no Node has that key"],
    );
    let alone = json!([{ "do": "addEdge", "source": "smith", "target": "vare" }]);
    let (_dir, folder) = folder(&tiny_facts(), &json!([expecting(alone)]));
    let out = tempfile::tempdir().unwrap();
    // `export` reads a folder as `run` does.
    let error = world_bench::export(&[folder], out.path()).unwrap_err();
    assert!(matches!(error, BenchError::World(_)), "{error:?}");
    let text = error.to_string();
    assert!(text.contains("c1") && text.contains("smith"), "{text}");
}

#[test]
fn a_node_in_expect_that_the_context_does_not_name_is_refused() {
    let edit = json!([{ "do": "editNode", "node": "mirren" }, { "do": "editNode", "node": "night_market" }]);
    // Mirren is named by the Salt Guild's Edge; nothing needed names the Night Market.
    assert_eq!(
        reasons(expecting(edit)),
        ["night_market cannot be used: the Facts supplied context does not name it"]
    );
}

#[test]
fn an_expect_that_no_reply_can_meet_is_refused() {
    let edits = vec![json!({ "do": "editNode", "node": "vare" }); 7];
    for (actions, reason) in [
        (json!([]), "expect has no action"),
        (
            json!(edits),
            "expect has 7 actions, and a reply has at most 6",
        ),
        (
            json!([{ "do": "createNode", "key": "vare" }]),
            "the key vare of the new Node is taken",
        ),
        (
            json!([{ "do": "createNode", "key": "a" }, { "do": "createNode", "key": "a" }]),
            "the key a of the new Node is taken",
        ),
        // The Edge runs from the Lantern to Vare.
        (
            json!([{ "do": "reverseEdge", "source": "vare", "target": "lantern" }]),
            "no Edge goes from vare to lantern",
        ),
    ] {
        assert_eq!(reasons(expecting(actions)), [reason]);
    }
    for (options, reason) in [
        (
            json!([["Vare"]]),
            "an Ask has two to four options, and expect has 1",
        ),
        (
            json!([["A"], ["B"], ["C"], ["D"], ["E"]]),
            "an Ask has two to four options, and expect has 5",
        ),
        (
            json!([["Vare"], []]),
            "expect has an option with no spelling",
        ),
    ] {
        let mut task = building_task();
        task["expect"] = json!({ "ask": options });
        assert_eq!(reasons(task), [reason]);
    }
}

#[test]
fn building_tasks_belong_on_the_300_node_world_only() {
    let reason = "building tasks belong on the 300-Node World only";
    for (size, control, allowed) in [
        (300, false, true),
        (300, true, false),
        (700, false, false),
        (1500, false, false),
        (1500, true, false),
    ] {
        let mut facts = tiny_facts();
        facts["sizeClass"] = json!(size);
        facts["control"] = json!(control);
        let found = check_of(&facts, &json!([building_task()]));
        // The counts per type are the World's problems; a building task is not one of those types.
        let of_task: Vec<&str> = found
            .problems
            .iter()
            .filter(|p| p.question.is_some())
            .map(|p| p.reason.as_str())
            .collect();
        let expected: &[&str] = if allowed { &[] } else { &[reason] };
        assert_eq!(of_task, expected, "{size}, control {control}");
        assert!(found
            .problems
            .iter()
            .all(|p| !p.reason.contains("type building")));
    }
}

#[test]
fn the_review_sheet_shows_what_a_building_task_expects() {
    let sheet = check(&tiny(), &tiers()).unwrap().to_string();
    for block in [
        "\n\nb002 (building)\n\
         Request: Create a smith who lives in Vare and is a member of the Salt Guild.\n\
         Expect: createNode smith (Person) inside vare\nExpect: addEdge smith -> salt_guild\n\
         Needs: vare, salt_guild\n[1] Vare (City)\n",
        "\nExpect an option: Vare\nExpect an option: The Old Beacon / Old Beacon\nNeeds: harrow, vare, beacon\n",
    ] {
        assert!(sheet.contains(block), "no {block:?} in\n{sheet}");
    }
}

// Multi-step building tasks.

/// A good task in which the model asks.
fn asking_task() -> Value {
    json!({ "id": "c1", "type": "building-asks", "question": "Add a smith who is in the Salt Guild.",
            "needs": ["vare", "salt_guild"],
            "dmKnows": [{ "answer": "He lives in Vare.", "about": ["where", "live"], "values": [["Vare"]] }],
            "expect": { "actions": [
                { "do": "createNode", "key": "smith", "labels": ["Person"], "inside": "vare" },
                { "do": "addEdge", "source": "smith", "target": "salt_guild" }] } })
}

/// A good task in which the DM follows up.
fn following_task() -> Value {
    json!({ "id": "c1", "type": "building-follow-ups", "question": "Mirren now serves Harrow.",
            "needs": ["mirren", "harrow", "vare"], "followUps": ["No, she serves Vare."],
            "expect": { "actions": [{ "do": "addEdge", "source": "mirren", "target": "vare" }] } })
}

/// The task with one field changed.
fn with(mut task: Value, field: &str, value: Value) -> Value {
    task[field] = value;
    task
}

#[test]
fn a_good_multi_step_task_has_no_problems() {
    assert_eq!(reasons(asking_task()), Vec::<String>::new());
    assert_eq!(reasons(following_task()), Vec::<String>::new());
}

#[test]
fn a_multi_step_type_and_its_script_go_together() {
    let without = |mut task: Value, field: &str| {
        task.as_object_mut().unwrap().remove(field);
        task
    };
    for (task, expected) in [
        (
            without(asking_task(), "dmKnows"),
            "building-asks needs dmKnows",
        ),
        (
            without(following_task(), "followUps"),
            "building-follow-ups needs followUps",
        ),
        (
            with(asking_task(), "followUps", json!(["And a dog."])),
            "followUps is only for the type building-follow-ups",
        ),
        (
            with(asking_task(), "type", json!("building")),
            "dmKnows is only for the type building-asks",
        ),
        (
            without(asking_task(), "expect"),
            "a building task needs expect",
        ),
    ] {
        assert_eq!(reasons(task), [expected]);
    }
}

#[test]
fn a_multi_step_task_expects_changes() {
    let ask = json!({ "ask": [["Vare"], ["Harrow"]] });
    for task in [asking_task(), following_task()] {
        assert_eq!(
            reasons(with(task, "expect", ask.clone())),
            ["a multi-step task expects the final changes, not an Ask"]
        );
    }
}

#[test]
fn the_dm_sends_two_to_four_messages() {
    for (follow_ups, sent) in [(0, 1), (1, 2), (3, 4), (4, 5)] {
        let task = with(
            following_task(),
            "followUps",
            json!(vec!["More."; follow_ups]),
        );
        let expected: Vec<String> = if (2..=4).contains(&sent) {
            Vec::new()
        } else {
            vec![format!(
                "the DM sends two to four messages, and this task has {sent}"
            )]
        };
        assert_eq!(reasons(task), expected);
    }
    let blank = with(following_task(), "followUps", json!([" "]));
    assert_eq!(reasons(blank), ["the DM has a blank message"]);
}

#[test]
fn what_the_dm_knows_can_be_asked_for_and_is_missing_from_the_request() {
    let knows = |known: Value| reasons(with(asking_task(), "dmKnows", known));
    assert_eq!(knows(json!([])), ["the DM knows nothing"]);
    assert_eq!(
        knows(json!([{ "answer": "In Vare.", "about": [] }])),
        ["the answer \"In Vare.\" has no word to match a question by"]
    );
    assert_eq!(
        knows(json!([{ "answer": "In Vare.", "about": ["where"], "values": [[]] }])),
        ["the answer \"In Vare.\" has a value with no spelling"]
    );
    assert_eq!(
        knows(json!([{ "answer": "In the city.", "about": ["where"], "values": [["Vare"]] }])),
        ["the answer \"In the city.\" does not state Vare"]
    );
    assert_eq!(
        knows(
            json!([{ "answer": "The Salt Guild.", "about": ["guild"], "values": [["Salt Guild"]] }])
        ),
        ["the request already states Salt Guild"]
    );
}

#[test]
fn multi_step_tasks_belong_on_the_300_and_700_node_worlds_ten_of_a_kind() {
    let reason = "multi-step building tasks belong on the 300 and 700-Node Worlds only";
    for (size, control, allowed) in [
        (300, false, true),
        (700, false, true),
        (1500, false, false),
        (300, true, false),
    ] {
        let mut facts = tiny_facts();
        facts["sizeClass"] = json!(size);
        facts["control"] = json!(control);
        let found = check_of(&facts, &json!([asking_task()]));
        let of_task: Vec<&str> = found
            .problems
            .iter()
            .filter(|p| p.question.is_some())
            .map(|p| p.reason.as_str())
            .collect();
        let expected: &[&str] = if allowed { &[] } else { &[reason] };
        assert_eq!(of_task, expected, "{size}, control {control}");
        let of_world = |reason: &str| {
            let mut problems = found.problems.iter();
            problems.any(|p| p.question.is_none() && p.reason == reason)
        };
        assert!(of_world("type building-asks: 1 tasks, not 10"));
        // A World without any of a kind is not held to it.
        assert!(!of_world("type building-follow-ups: 0 tasks, not 10"));
    }
}

#[test]
fn the_review_sheet_shows_the_script_of_the_dm() {
    let mut second = following_task();
    second["id"] = json!("c2");
    let sheet = check_of(&tiny_facts(), &json!([asking_task(), second])).to_string();
    for block in [
        "\nRequest: Add a smith who is in the Salt Guild.\n\
         When asked about where / live: He lives in Vare. (value: Vare)\nExpect: createNode smith",
        "\nRequest: Mirren now serves Harrow.\nThen: No, she serves Vare.\nExpect: addEdge mirren -> vare\n",
    ] {
        assert!(sheet.contains(block), "no {block:?} in\n{sheet}");
    }
}
