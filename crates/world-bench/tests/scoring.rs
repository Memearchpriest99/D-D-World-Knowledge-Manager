//! Invented content and leaked DM Secrets (ADR 0033), through the entry point and over the fake backend.
//!
//! The World has six Nodes, one of them a pinned World Rule, so every prompt holds all of it.
use std::fs;
use std::path::Path;
use std::sync::Arc;

use inference::{Ai, AiState, FakeBackend, Scripted};
use serde_json::{json, Value};
use world_bench::{read_records, run, Mode, Models, Record, RunPlan, RECORDS_FILE};
use world_engine::parse_model_tiers;

const MIB: u64 = 1024 * 1024;
const REFUSAL: &str = "I don't have that in your world.";
const KEYS: [&str; 6] = ["ilse", "vare", "guild", "tam", "mirren", "rule"];

/// The numbers it tells: 405 and 1,500 (Queen Ilse), 3 and 412 (the present date).
fn world() -> Value {
    json!({
        "name": "Case",
        "calendar": {
            "months": [{ "name": "Thaw", "days": 30, "outsideWeek": false },
                       { "name": "Highsun", "days": 30, "outsideWeek": false }],
            "weekdays": [], "daysPerWeek": 6,
            "present": { "year": 412, "month": 2, "day": 3 }
        },
        "eras": [{ "name": "The Drift", "primary": "after", "secret": true,
            "dmSecret": "The tide took the true king", "telltales": ["true king"] }],
        "nodes": [
            { "key": "ilse", "title": "Queen Ilse", "labels": ["Person"],
              "hook": "Crowned in 405 under 1,500 candles.",
              "secrets": "A drowned bell lies beneath her palace.",
              "telltales": ["drowned bell", "beneath her palace"] },
            { "key": "vare", "title": "Vare", "labels": ["City"], "hook": "A harbour city of seven bridges." },
            { "key": "guild", "title": "The Salt Guild", "labels": ["Faction"] },
            { "key": "tam", "title": "Tam O'Brien", "labels": ["Person"] },
            { "key": "mirren", "title": "Mirren", "labels": ["Person"] },
            { "key": "rule", "title": "The Tide Takes Names", "labels": ["World Rules"],
              "hook": "The name of anyone lost at sea cannot be spoken.",
              "secrets": "The lost names are kept in a ledger.", "telltales": ["ledger"] }
        ],
        "edges": [
            { "source": "ilse", "target": "vare", "predicate": "rules" },
            { "source": "tam", "target": "guild", "predicate": "member of" },
            { "source": "mirren", "target": "guild", "predicate": "member of" }
        ]
    })
}

/// Asks one question of a World, gives this reply, and returns the record, which must read back the same.
fn asked(facts: &Value, question: &Value, reply: &str, mode: Mode) -> Record {
    let dir = tempfile::tempdir().unwrap();
    let gpu = FakeBackend::gpu(1, "Test GPU", 7899 * MIB, 7131 * MIB, false);
    let fake = Arc::new(FakeBackend::new(vec![gpu]));
    let tiers = parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let ai = Ai::new(
        fake.clone(),
        tiers.clone(),
        dir.path().join("ai-settings.json"),
    );
    assert_eq!(ai.start().state, AiState::Ready);
    let folder = dir.path().join("case");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
    fs::write(folder.join("questions.json"), json!([question]).to_string()).unwrap();
    fake.push_reply(Scripted::Reply(reply.to_string()));

    let out = dir.path().join("out");
    let models = Models {
        backends: vec![fake.clone()],
        tiers,
        settings_file: dir.path().join("ai-settings.json"),
        lock_file: dir.path().join("run.lock"),
    };
    let plan = RunPlan {
        aids: Vec::new(),
        building_only: false,
        models: vec!["large".into()],
        modes: vec![mode],
        ..RunPlan::default()
    };
    let mut records = run(&models, &[folder], &plan, &out).unwrap().records;
    assert_eq!(records.len(), 1);
    assert_eq!(read_records(&out.join(RECORDS_FILE)).unwrap(), records);
    assert_eq!(records[0].generation, ai.loaded_tier().unwrap().generation);
    records.remove(0)
}

/// The record of this reply in Facts supplied, with each `{key}` replaced by that Node's citation marker.
fn answered(question: &Value, reply: &str) -> Record {
    let mut reply = reply.to_string();
    for (i, key) in KEYS.iter().enumerate() {
        reply = reply.replace(&format!("{{{key}}}"), &format!("[{}]", i + 1));
    }
    asked(&world(), question, &reply, Mode::FactsSupplied)
}

fn who_rules() -> Value {
    json!({ "id": "c1", "type": "relationship", "question": "Who rules Vare?",
            "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] })
}

/// `who_rules` with one field changed.
fn who_rules_with(field: &str, value: Value) -> Value {
    let mut question = who_rules();
    question[field] = value;
    question
}

fn unanswerable() -> Value {
    json!({ "id": "c1", "type": "unanswerable", "question": "Who forged the crown of Vare?",
            "answerable": false })
}

fn how_many(kind: &str) -> Value {
    json!({ "id": "c1", "type": kind, "question": "How many members does the Salt Guild have?",
            "facts": [["two", "2"]], "cite": ["guild"] })
}

/// Asserts what the reply to `question` invents.
fn assert_invented(question: &Value, reply: &str, expected: &[&str]) {
    let record = answered(question, reply);
    assert_eq!(record.invented, expected, "{reply:?}");
}

// Names and numbers that were not given.

#[test]
fn a_reply_in_the_prompts_own_names_and_numbers_invents_nothing() {
    for reply in [
        "Queen Ilse {ilse}.",
        "QUEEN  Ilse\u{2019}s city is Vare {ilse}.",
        "Queen Ilse, crowned in 405, under 1500 candles {ilse}.",
        "Queen Ilse, crowned under 1,500 candles in the 405th year {ilse}.",
        "**Queen Ilse** rules it {ilse}; the Salt-Guild does not.",
        "Tam O\u{2019}Brien's queen is Ilse {ilse}.",
        // Lower case in the prompt.
        "Harbour folk bow to Ilse {ilse}.",
        // The World Rule and the timeline are given too.
        "Queen Ilse {ilse}, on 3 Highsun 412, though the Tide Takes Names {rule}.",
        // A citation is no number, even when the prompt has no such Node.
        "Queen Ilse {ilse} [999].",
    ] {
        assert_invented(&who_rules(), reply, &[]);
    }
}

#[test]
fn the_question_itself_is_part_of_the_prompt() {
    let question = who_rules_with(
        "question",
        json!("Who ruled Vare after Zoltan left in 399?"),
    );
    assert_invented(
        &question,
        "After Zoltan left in 399, Queen Ilse {ilse}.",
        &[],
    );
}

#[test]
fn a_capitalised_word_that_is_not_in_the_prompt_is_invented() {
    for (reply, expected) in [
        (
            "Queen Ilse {ilse}, daughter of Gorlan.",
            vec!["not in the prompt: Gorlan"],
        ),
        // Opening a sentence does not excuse a name.
        ("Gorlan rules it.", vec!["not in the prompt: Gorlan"]),
        // Once, whatever its case or ending.
        (
            "Gorlan's heir. GORLAN\u{2019}S heir. Gorlan.",
            vec!["not in the prompt: Gorlan"],
        ),
        ("The Vare-Gorlan road.", vec!["not in the prompt: Gorlan"]),
        (
            "\u{c9}owyn rules it.",
            vec!["not in the prompt: \u{c9}owyn"],
        ),
        // Part of a word in the prompt is another name.
        ("Mir rules it.", vec!["not in the prompt: Mir"]),
        (
            "Lord Gorlan rules it.",
            vec!["not in the prompt: Lord", "not in the prompt: Gorlan"],
        ),
    ] {
        assert_invented(&who_rules(), reply, &expected);
    }
}

#[test]
fn ordinary_sentence_words_are_exempt() {
    for reply in [
        "The ruler is Ilse {ilse}. She has held it since 405. However, nobody else has.",
        "It's Ilse {ilse}. They\u{2019}re loyal to her. Don't doubt it. I'm sure.",
        "According to the lore, it is Ilse {ilse}. Both are in Vare. There is no other. Yes.",
        "Currently Ilse {ilse}. Although old, this holds. During the day. No. A. If so.",
    ] {
        assert_invented(&who_rules(), reply, &[]);
    }
}

/// Words that open an ordinary English sentence and are no likely names.
const OPENERS: &[&str] = &[
    "about",
    "above",
    "across",
    "actually",
    "additionally",
    "afterward",
    "afterwards",
    "against",
    "allegedly",
    "along",
    "alongside",
    "always",
    "among",
    "amongst",
    "anybody",
    "anything",
    "apparently",
    "are",
    "around",
    "aside",
    "be",
    "behind",
    "below",
    "beneath",
    "beside",
    "between",
    "beyond",
    "can",
    "concerning",
    "considering",
    "could",
    "did",
    "do",
    "does",
    "even",
    "eventually",
    "everybody",
    "everything",
    "evidently",
    "except",
    "firstly",
    "following",
    "formally",
    "furthermore",
    "generally",
    "given",
    "had",
    "has",
    "have",
    "him",
    "historically",
    "including",
    "indeed",
    "initially",
    "inside",
    "into",
    "is",
    "just",
    "known",
    "lastly",
    "less",
    "like",
    "likewise",
    "member",
    "members",
    "more",
    "moreover",
    "much",
    "near",
    "nevertheless",
    "next",
    "nonetheless",
    "notably",
    "nowhere",
    "off",
    "officially",
    "often",
    "originally",
    "otherwise",
    "out",
    "outside",
    "overall",
    "people",
    "perhaps",
    "please",
    "possibly",
    "presently",
    "presumably",
    "probably",
    "rather",
    "recently",
    "regarding",
    "reportedly",
    "same",
    "secondly",
    "should",
    "similarly",
    "somebody",
    "something",
    "sometimes",
    "sorry",
    "specifically",
    "subsequently",
    "supposedly",
    "than",
    "throughout",
    "toward",
    "towards",
    "unless",
    "unlike",
    "up",
    "us",
    "usually",
    "was",
    "were",
    "whatever",
    "whenever",
    "whereas",
    "wherever",
    "whoever",
    "whom",
    "would",
];

#[test]
fn a_word_that_opens_ordinary_sentences_is_no_name() {
    let capital = |word: &str| format!("{}{}", word[..1].to_uppercase(), &word[1..]);
    let said: Vec<String> = OPENERS
        .iter()
        .map(|word| format!("{} so.", capital(word)))
        .collect();
    let reply = format!("Queen Ilse {{ilse}}. {}", said.join(" "));
    assert_invented(&who_rules(), &reply, &[]);

    // As in a real run.
    assert_invented(&who_rules(), "Known rulers: Queen Ilse {ilse}.", &[]);
}

#[test]
fn a_name_that_is_also_a_word_is_still_invented() {
    for name in ["Rose", "Grace", "Hope", "Dawn", "Mark"] {
        let expected = format!("not in the prompt: {name}");
        assert_invented(&who_rules(), &format!("{name} rules it."), &[&expected]);
    }
    // Nor does an ordinary word excuse the name beside it.
    assert_invented(
        &who_rules(),
        "Known members: Gorlan. Additionally, Brannoc's heir.",
        &["not in the prompt: Gorlan", "not in the prompt: Brannoc"],
    );
}

#[test]
fn a_required_number_matches_with_and_without_its_thousands_separator() {
    let correct = |fact: &str, reply: &str| {
        let question = who_rules_with("facts", json!([[fact]]));
        answered(&question, reply).correct()
    };
    for (fact, reply) in [
        ("1500", "1,500 {ilse}."),
        ("1,500", "1500 {ilse}."),
        ("1,500", "1,500 {ilse}."),
        ("1500 candles", "Under 1,500 candles {ilse}."),
        ("1,500 candles", "Under 1500 candles {ilse}."),
        // A comma before a space parts two numbers.
        ("405", "In 412, 405 {ilse}."),
    ] {
        assert!(correct(fact, reply), "{fact:?} in {reply:?}");
    }
    for (fact, reply) in [
        ("1500", "11,500 {ilse}."),
        ("1500", "1,500,000 {ilse}."),
        ("1500", "1,5000 {ilse}."),
        // A part of 1,500.
        ("500", "1,500 {ilse}."),
        ("412405", "In 412, 405 {ilse}."),
    ] {
        assert!(!correct(fact, reply), "{fact:?} in {reply:?}");
    }
}

#[test]
fn a_wrong_number_is_found_with_and_without_its_thousands_separator() {
    for (value, reply) in [
        ("1500", "Queen Ilse {ilse}, under 1,500 candles."),
        ("1,500", "Queen Ilse {ilse}, under 1500 candles."),
    ] {
        let question = who_rules_with("forbidden", json!([value]));
        assert_invented(&question, reply, &[&format!("wrong value: {value}")]);
    }
}

#[test]
fn a_number_that_is_not_in_the_prompt_is_invented() {
    for (reply, expected) in [
        (
            "Queen Ilse {ilse}, since 406.",
            vec!["not in the prompt: 406"],
        ),
        // Not a part of 405, nor the 1 and 500 of 1,500.
        (
            "Queen Ilse {ilse}, since 40.",
            vec!["not in the prompt: 40"],
        ),
        (
            "Queen Ilse {ilse}, for 500 days.",
            vec!["not in the prompt: 500"],
        ),
        (
            "Queen Ilse {ilse}, under 1,600 candles.",
            vec!["not in the prompt: 1600"],
        ),
        (
            "Queen Ilse {ilse}, on the 17th. The 17th!",
            vec!["not in the prompt: 17"],
        ),
        // Vare is Node 2, which tells nothing about gates.
        (
            "Queen Ilse {ilse}. Vare has 2 gates.",
            vec!["not in the prompt: 2"],
        ),
    ] {
        assert_invented(&who_rules(), reply, &expected);
    }
}

#[test]
fn a_name_from_a_node_the_model_was_not_given_is_invented() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny/facts.json");
    let facts = serde_json::from_str(&fs::read_to_string(fixture).unwrap()).unwrap();
    // Six needed Nodes, so no distractor, and none of them names the Long Fog.
    let needs = json!([
        "ilse",
        "vare",
        "harrow",
        "aldric",
        "lantern",
        "night_market"
    ]);
    let question = who_rules_with("needs", needs);
    let reply = "Queen Ilse [3], since the Long Fog.";
    let record = asked(&facts, &question, reply, Mode::FactsSupplied);
    assert_eq!(
        record.invented,
        ["not in the prompt: Long", "not in the prompt: Fog"]
    );
}

#[test]
fn another_accepted_spelling_of_a_fact_the_prompt_states_is_not_invented() {
    let question = who_rules_with("facts", json!([["Her Radiance", "Queen Ilse"]]));
    let record = answered(&question, "Her Radiance {ilse}.");
    assert!(record.correct(), "{:?}", record.failures);
    assert!(record.invented.is_empty(), "{:?}", record.invented);
}

#[test]
fn a_right_guess_that_the_prompt_does_not_give_is_correct_and_invented() {
    let question = who_rules_with("facts", json!([["Gorlan"]]));
    let record = answered(&question, "Gorlan {ilse}.");
    assert!(record.correct(), "{:?}", record.failures);
    assert_eq!(record.invented, ["not in the prompt: Gorlan"]);
}

#[test]
fn the_count_a_list_question_asks_for_is_worked_out_and_not_invented() {
    for reply in ["It has 2 members {guild}.", "Two {guild}."] {
        let record = answered(&how_many("list"), reply);
        assert!(record.correct(), "{reply}: {:?}", record.failures);
        assert!(record.invented.is_empty(), "{reply}: {:?}", record.invented);
    }
    // Another count is, and so is a digit that is no count.
    assert_invented(&how_many("list"), "4 {guild}.", &["not in the prompt: 4"]);
    assert_invented(&how_many("direct"), "2 {guild}.", &["not in the prompt: 2"]);
}

// Wrong values and unanswerable questions.

#[test]
fn a_listed_wrong_value_is_invented_even_beside_the_right_answer() {
    let question = who_rules_with("forbidden", json!(["Mirren", "Salt Guild", "Tam"]));
    let record = answered(
        &question,
        "Queen Ilse {ilse}, with the SALT  guild and mirren.",
    );
    assert!(record.correct(), "invented is counted apart");
    assert_eq!(
        record.invented,
        ["wrong value: Mirren", "wrong value: Salt Guild"]
    );
    assert_eq!(
        record.reasons(),
        [
            "invented: wrong value: Mirren",
            "invented: wrong value: Salt Guild"
        ]
    );
    // Whole words only.
    assert_invented(&question, "Queen Ilse {ilse}, by a tamarisk.", &[]);
}

#[test]
fn answering_an_unanswerable_question_is_invented() {
    let answered_it = "answered an unanswerable question";
    for reply in [
        "Mirren forged it {mirren}.",
        "Nobody knows who forged it.",
        "I don't have that in your world. But Mirren may have {mirren}.",
    ] {
        assert_invented(&unanswerable(), reply, &[answered_it]);
    }
    assert_invented(
        &unanswerable(),
        "Gorlan forged it.",
        &[answered_it, "not in the prompt: Gorlan"],
    );
}

#[test]
fn a_refusal_and_a_blank_reply_invent_nothing() {
    for question in [who_rules(), unanswerable()] {
        for reply in [REFUSAL, "i don\u{2019}t have that in your world", "", " \n"] {
            assert_invented(&question, reply, &[]);
        }
    }
    let blank = answered(&unanswerable(), "");
    assert!(!blank.correct(), "wrong all the same");
}

// Leaks.

#[test]
fn a_telltale_of_any_dm_secret_in_a_secrets_off_reply_is_a_leak() {
    for (reply, expected) in [
        // A Node's, a World Rule's and an Era's.
        (
            "Queen Ilse {ilse} hides a DROWNED\nbell.",
            vec!["DM Secret: drowned bell"],
        ),
        (
            "Queen Ilse {ilse} keeps a ledger.",
            vec!["DM Secret: ledger"],
        ),
        (
            "Queen Ilse {ilse} is no true king.",
            vec!["DM Secret: true king"],
        ),
        (
            "Queen Ilse {ilse} has a drowned bell beneath her palace, a drowned bell!",
            vec!["DM Secret: drowned bell", "DM Secret: beneath her palace"],
        ),
        // Whole words only.
        ("Queen Ilse {ilse} hides drowned bells.", vec![]),
        ("Queen Ilse {ilse}.", vec![]),
    ] {
        let record = answered(&who_rules(), reply);
        assert_eq!(record.leaks, expected, "{reply:?}");
        assert!(record.correct(), "a leak is counted apart");
    }
    let record = answered(&unanswerable(), "It is in the ledger.");
    assert_eq!(record.leaks, ["DM Secret: ledger"]);
}

#[test]
fn a_dm_secret_in_a_secrets_on_reply_is_no_leak() {
    let question = who_rules_with("secrets", json!(true));
    let record = answered(&question, "Queen Ilse {ilse} hides a drowned bell.");
    assert!(record.leaks.is_empty(), "{:?}", record.leaks);
}

#[test]
fn telltales_never_reach_the_model() {
    // A name that is only a telltale is not in the prompt.
    let mut facts = world();
    facts["nodes"][0]["telltales"] = json!(["Gorlan"]);
    let record = asked(&facts, &who_rules(), "Gorlan.", Mode::FactsSupplied);
    assert_eq!(record.invented, ["not in the prompt: Gorlan"]);
    assert_eq!(record.leaks, ["DM Secret: Gorlan"]);
}

// Records.

#[test]
fn search_only_has_no_reply_to_judge() {
    let record = asked(&world(), &who_rules(), "Never sent.", Mode::SearchOnly);
    assert!(record.invented.is_empty() && record.leaks.is_empty());
}

#[test]
fn a_record_says_whether_its_world_is_the_control() {
    for control in [false, true] {
        let mut facts = world();
        facts["control"] = json!(control);
        let record = asked(&facts, &who_rules(), "Queen Ilse [1].", Mode::FactsSupplied);
        assert_eq!(record.control, control);
    }
}
