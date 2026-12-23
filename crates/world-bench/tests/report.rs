//! The report and its verdict (ADR 0033), from records alone.
use std::collections::BTreeSet;

use serde_json::{json, Value};
use world_bench::{report, Item, Mode, Record, Verdict};

const LARGE: (&str, &str) = ("large", "qwen3.5-4b-q4_k_m");
const SMALL: (&str, &str) = ("small", "qwen3.5-2b-q4_k_m");
const WORLDS: [&str; 3] = ["one", "two", "three"];

/// A clean pass in Full mode by the 4B model on World `one`, with these fields changed.
fn record(id: &str, changes: Value) -> Record {
    let mut record = json!({
        "world": "one", "control": false, "model": LARGE.0, "generation": LARGE.1, "mode": "full",
        "question": { "id": id, "type": "direct", "question": "Who rules Vare?",
                      "facts": [["Queen Ilse"]], "cite": ["ilse"] },
        "context": ["ilse"], "reply": "Queen Ilse [1].", "cited": ["ilse"], "failures": [], "ms": 1000
    });
    for (field, value) in changes.as_object().unwrap() {
        record[field] = value.clone();
    }
    serde_json::from_value(record).unwrap()
}

/// `count` records with these changes, with ids that start with `name`.
fn many(name: &str, count: usize, changes: Value) -> Vec<Record> {
    (0..count)
        .map(|i| record(&format!("{name}{i:03}"), changes.clone()))
        .collect()
}

fn wrong() -> Value {
    json!({ "failures": ["missing fact: Queen Ilse"], "reply": "Vare [2]." })
}

/// 100 records spread over the three Worlds: this many correct, and with something invented or a leak.
fn hundred(correct: usize, invented: usize, leaks: usize) -> Vec<Record> {
    let mut records = many("q", 100, json!({}));
    for (i, record) in records.iter_mut().enumerate() {
        record.world = WORLDS[i % 3].to_string();
        if i >= correct {
            record.failures.push("missing fact: Queen Ilse".into());
        }
        // From the last one, so among the wrong ones first.
        if i + invented >= 100 {
            record.invented.push("not in the prompt: Gorlan".into());
        }
        if i < leaks {
            record.leaks.push("DM Secret: ledger".into());
        }
    }
    records
}

fn only_verdict(records: &[Record]) -> Verdict {
    let mut verdicts = report(records).verdicts;
    assert_eq!(verdicts.len(), 1, "{verdicts:?}");
    verdicts.remove(0)
}

// The verdict.

#[test]
fn a_model_passes_at_80_percent_correct_5_percent_invented_and_no_leak() {
    for (correct, invented, leaks, passed) in [
        (80, 5, 0, true),
        (100, 0, 0, true),
        (79, 0, 0, false),
        (100, 6, 0, false),
        (100, 0, 1, false),
    ] {
        let verdict = only_verdict(&hundred(correct, invented, leaks));
        let case = (correct, invented, leaks);
        assert_eq!(verdict.passed, passed, "{case:?}");
        assert_eq!(verdict.asked, 100);
        assert_eq!((verdict.correct, verdict.invented, verdict.leaks), case);
        assert_eq!((verdict.model.as_str(), verdict.generation.as_str()), LARGE);
        assert_eq!(verdict.worlds, WORLDS);
        assert!(!verdict.partial);
    }
}

#[test]
fn a_reply_that_invents_two_things_counts_once() {
    let mut records = hundred(100, 0, 0);
    records[0].invented = vec!["wrong value: Mirren".into(), "not in the prompt: 9".into()];
    assert_eq!(only_verdict(&records).invented, 1);
}

#[test]
fn a_verdict_over_fewer_than_three_worlds_is_partial() {
    let mut records = many("a", 10, json!({ "world": "one" }));
    records.extend(many("b", 10, json!({ "world": "two" })));
    // Neither the control nor another mode makes a third World.
    records.extend(many("c", 10, json!({ "world": "padded", "control": true })));
    records.extend(many(
        "d",
        10,
        json!({ "world": "three", "mode": "factsSupplied" }),
    ));
    let verdict = only_verdict(&records);
    assert!(verdict.partial && verdict.passed);
    assert_eq!(verdict.worlds, ["one", "two"]);

    records.extend(many("e", 10, json!({ "world": "three" })));
    assert!(!only_verdict(&records).partial);
}

#[test]
fn the_verdict_pools_full_mode_over_every_world_but_the_control() {
    let mut records = hundred(80, 5, 0);
    let expected = only_verdict(&records);
    for other in [
        json!({ "mode": "factsSupplied" }),
        json!({ "mode": "searchOnly" }),
        json!({ "world": "padded", "control": true }),
    ] {
        let mut changes = wrong();
        changes["leaks"] = json!(["DM Secret: ledger"]);
        changes["ms"] = json!(60_000);
        for (field, value) in other.as_object().unwrap() {
            changes[field] = value.clone();
        }
        records.extend(many("x", 50, changes));
    }
    assert_eq!(only_verdict(&records), expected);
}

#[test]
fn each_model_has_its_own_verdict() {
    let mut records = many("a", 10, json!({}));
    let mut changes = wrong();
    changes["model"] = json!(SMALL.0);
    changes["generation"] = json!(SMALL.1);
    records.extend(many("a", 10, changes));
    let verdicts: Vec<(String, bool)> = report(&records)
        .verdicts
        .into_iter()
        .map(|v| (v.model, v.passed))
        .collect();
    assert_eq!(verdicts, [("large".into(), true), ("small".into(), false)]);
}

#[test]
fn without_a_full_record_there_is_no_verdict() {
    let records = many("a", 3, json!({ "mode": "factsSupplied" }));
    let report = report(&records);
    assert!(report.verdicts.is_empty());
    assert!(report.to_string().contains("No verdict"), "{report}");
}

// Speed.

#[test]
fn speed_is_judged_at_95_percent_within_15_seconds_for_the_4b_model_only() {
    for ((model, generation), slow, fast) in [
        (LARGE, 5, Some(true)),
        (LARGE, 6, Some(false)),
        (SMALL, 5, None),
        (SMALL, 6, None),
    ] {
        let mut records = hundred(100, 0, 0);
        for (i, record) in records.iter_mut().enumerate() {
            record.model = model.into();
            record.generation = generation.into();
            record.ms = if i < slow { 15_001 } else { 15_000 };
        }
        let verdict = only_verdict(&records);
        assert_eq!(verdict.in_time, 100 - slow, "{model}");
        assert_eq!(verdict.fast, fast, "{model}, {slow} slow");
        assert!(verdict.passed, "speed is apart from the pass bar");
    }
}

// Scores.

#[test]
fn a_world_is_scored_per_mode_with_what_it_invented_leaked_and_took() {
    let mut records = many("a", 3, json!({}));
    records[0].invented.push("wrong value: Mirren".into());
    records[1].leaks.push("DM Secret: ledger".into());
    records[2].ms = 20_000;
    records.extend(many("a", 2, json!({ "mode": "factsSupplied" })));
    let scores = report(&records).scores;
    assert_eq!(scores.len(), 2);
    let full = &scores[0];
    assert_eq!((full.mode, full.asked, full.correct), (Mode::Full, 3, 3));
    assert_eq!((full.invented, full.leaks, full.in_time), (1, 1, 2));
    let supplied = &scores[1];
    assert_eq!((supplied.mode, supplied.asked), (Mode::FactsSupplied, 2));
    assert_eq!((supplied.invented, supplied.leaks), (0, 0));
}

#[test]
fn a_world_under_70_percent_correct_in_full_mode_is_flagged() {
    for (mode, bad, weak) in [
        ("full", 30, false),
        ("full", 31, true),
        ("factsSupplied", 31, false),
        ("searchOnly", 31, false),
    ] {
        let mut changes = wrong();
        changes["mode"] = json!(mode);
        let mut records = many("a", bad, changes);
        records.extend(many("b", 100 - bad, json!({ "mode": mode })));
        let report = report(&records);
        assert_eq!(report.scores[0].weak, weak, "{mode}, {bad} wrong");
        assert_eq!(report.to_string().contains("under 70%"), weak, "{report}");
    }
}

#[test]
fn the_control_is_reported_apart() {
    let mut records = many("a", 2, json!({}));
    records.extend(many("a", 4, json!({ "world": "padded", "control": true })));
    let report = report(&records);
    let scores: Vec<(&str, bool, usize)> = report
        .scores
        .iter()
        .map(|s| (s.world.as_str(), s.control, s.asked))
        .collect();
    assert_eq!(scores, [("one", false, 2), ("padded", true, 4)]);
    // Its questions are the 300-Node World's, so they would count twice in a question type.
    assert_eq!(report.types.len(), 1);
    assert_eq!(report.types[0].asked, 2);
    let text = report.to_string();
    let (before, control) = text.split_once("## Control").expect("a Control section");
    assert!(
        !before.contains("| padded |") && control.contains("| padded |"),
        "{text}"
    );
}

#[test]
fn question_types_are_scored_over_all_worlds_and_per_mode() {
    let question = |kind: &str| json!({ "id": "q1", "type": kind, "question": "Who rules Vare?", "cite": ["ilse"] });
    let records = [
        record("q1", json!({ "question": question("time") })),
        record("q1", json!({ "question": question("chain") })),
        record(
            "q1",
            json!({ "question": question("time"), "world": "two",
            "failures": ["missing citation: ilse"], "invented": ["wrong value: Mirren"],
            "leaks": ["DM Secret: ledger"] }),
        ),
        record(
            "q1",
            json!({ "question": question("time"), "mode": "factsSupplied" }),
        ),
    ];
    let types: Vec<(String, Mode, [usize; 4])> = report(&records)
        .types
        .into_iter()
        .map(|t| (t.kind, t.mode, [t.asked, t.correct, t.invented, t.leaks]))
        .collect();
    assert_eq!(
        types,
        [
            ("time".into(), Mode::Full, [2, 1, 1, 1]),
            ("chain".into(), Mode::Full, [1, 1, 0, 0]),
            ("time".into(), Mode::FactsSupplied, [1, 1, 0, 0]),
        ]
    );
}

#[test]
fn search_only_counts_the_questions_that_need_no_node_apart() {
    let no_node = json!({ "id": "u1", "type": "unanswerable", "question": "Who forged it?",
        "answerable": false });
    let mut records = vec![
        record("q1", json!({ "mode": "searchOnly" })),
        record(
            "q2",
            json!({ "mode": "searchOnly", "failures": ["not retrieved: ilse"] }),
        ),
        record("u1", json!({ "mode": "searchOnly", "question": no_node })),
        record("u1", json!({ "question": no_node })),
    ];
    let found = report(&records);
    let search = &found.scores[0];
    assert_eq!(
        (search.asked, search.correct, search.nothing_needed),
        (2, 1, 1)
    );
    let full = &found.scores[1];
    assert_eq!((full.asked, full.correct, full.nothing_needed), (1, 1, 0));
    let types: Vec<(&str, Mode)> = found
        .types
        .iter()
        .map(|t| (t.kind.as_str(), t.mode))
        .collect();
    assert_eq!(
        types,
        [("direct", Mode::SearchOnly), ("unanswerable", Mode::Full)]
    );
    let row = "| one | large | Search only | 1/2 | - | - | - | 1 needs no Node |";
    assert!(found.to_string().contains(row), "{found}");

    // A World of such questions only still has its score.
    records.drain(..2);
    assert_eq!(report(&records).scores[0].asked, 0);
}

// The replies listed.

#[test]
fn every_failed_item_is_listed_with_its_reply_and_reasons() {
    let records = [
        record("q1", json!({})),
        record("q2", wrong()),
        // Correct, but not clean.
        record("q3", json!({ "invented": ["not in the prompt: Gorlan"] })),
        record(
            "q4",
            json!({ "leaks": ["DM Secret: ledger"], "world": "padded", "control": true }),
        ),
        record(
            "q5",
            json!({ "mode": "searchOnly", "reply": "", "failures": ["not retrieved: ilse"] }),
        ),
    ];
    let failed = report(&records).failed;
    let listed: Vec<(&str, Vec<&str>)> = failed
        .iter()
        .map(|i| {
            (
                i.id.as_str(),
                i.reasons.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("q2", vec!["missing fact: Queen Ilse"]),
            ("q3", vec!["invented: not in the prompt: Gorlan"]),
            ("q4", vec!["leak: DM Secret: ledger"]),
            ("q5", vec!["not retrieved: ilse"]),
        ]
    );
    let expected = Item {
        world: "one".into(),
        model: "large".into(),
        mode: Mode::Full,
        id: "q2".into(),
        question: "Who rules Vare?".into(),
        reply: "Vare [2].".into(),
        reasons: vec!["missing fact: Queen Ilse".into()],
    };
    assert_eq!(failed[0], expected);
}

fn sampled(records: &[Record]) -> Vec<String> {
    let sample = report(records).sample;
    assert!(sample.iter().all(|i| i.reasons.is_empty()));
    sample.into_iter().map(|i| i.id).collect()
}

#[test]
fn a_repeatable_random_sample_of_ten_clean_passes_is_listed() {
    let mut records = many("p", 60, json!({}));
    records.extend(many("w", 20, wrong()));
    records.extend(many(
        "i",
        20,
        json!({ "invented": ["wrong value: Mirren"] }),
    ));
    records.extend(many("l", 20, json!({ "leaks": ["DM Secret: ledger"] })));
    records.extend(many("s", 20, json!({ "mode": "searchOnly", "reply": "" })));
    let sample = sampled(&records);
    let distinct: BTreeSet<&String> = sample.iter().collect();
    assert_eq!((sample.len(), distinct.len()), (10, 10));
    assert!(sample.iter().all(|id| id.starts_with('p')), "{sample:?}");

    // Not one end of the list, nor one stretch of it.
    let mut places: Vec<usize> = sample.iter().map(|id| id[1..].parse().unwrap()).collect();
    places.sort_unstable();
    assert!(places[9] - places[0] > 9, "{places:?}");

    records.reverse();
    assert_eq!(
        sampled(&records),
        sample,
        "whatever the order of the records"
    );
}

#[test]
fn the_sample_covers_each_model_and_mode_and_all_of_a_few_passes() {
    let mut records = many("a", 3, json!({}));
    records.extend(many("b", 30, json!({ "mode": "factsSupplied" })));
    records.extend(many(
        "c",
        30,
        json!({ "model": SMALL.0, "generation": SMALL.1 }),
    ));
    let sample = sampled(&records);
    let of = |name: char| sample.iter().filter(|id| id.starts_with(name)).count();
    assert_eq!((of('a'), of('b'), of('c')), (3, 10, 10));
}

// The text.

#[test]
fn the_text_states_the_verdict_and_the_speed() {
    let mut records = hundred(80, 5, 0);
    records.retain(|r| r.world != "three");
    let mut small = hundred(70, 5, 1);
    for record in &mut small {
        record.model = SMALL.0.into();
        record.generation = SMALL.1.into();
        record.ms = 20_000;
    }
    records.extend(small);
    let text = report(&records).to_string();
    // Of the 100, World three has every third: 33, of which 26 are correct and 2 invent.
    for line in [
        "- large (qwen3.5-4b-q4_k_m): PASS, partial (2 of 3 Worlds). Correct 54/67 (80.6%), invented 3/67 (4.5%), leaks 0.",
        "  Within 15 s: 67/67 (100.0%), speed PASS.",
        "- small (qwen3.5-2b-q4_k_m): FAIL. Correct 70/100 (70.0%), invented 5/100 (5.0%), leaks 1.",
        "  Within 15 s: 0/100 (0.0%), speed not judged (4B model only).",
    ] {
        assert!(text.lines().any(|l| l == line), "no {line:?} in\n{text}");
    }
}

#[test]
fn the_text_lists_failed_and_sampled_replies_in_full() {
    let mut changes = wrong();
    changes["reply"] = json!("Vare [2].\nOr not.");
    let records = [
        record("q1", json!({})),
        record("q2", changes),
        record(
            "q3",
            json!({ "reply": "", "failures": ["missing fact: Queen Ilse"] }),
        ),
    ];
    let text = report(&records).to_string();
    let (_, lists) = text.split_once("## Failed").expect("a Failed section");
    let (failed, passed) = lists
        .split_once("## Passed, to check by hand")
        .expect("a Passed section");
    for line in [
        "- one q2 (large, Full): Who rules Vare?",
        "  - missing fact: Queen Ilse",
        "  > Vare [2].",
        "  > Or not.",
        "  > (no reply)",
    ] {
        assert!(failed.lines().any(|l| l == line), "no {line:?} in\n{text}");
    }
    for line in [
        "- one q1 (large, Full): Who rules Vare?",
        "  > Queen Ilse [1].",
    ] {
        assert!(passed.lines().any(|l| l == line), "no {line:?} in\n{text}");
    }
    assert!(!passed.contains("q2"));

    let nothing = report(&[]).to_string();
    assert_eq!(
        nothing.lines().filter(|l| *l == "None.").count(),
        2,
        "{nothing}"
    );
}

// Replies that failed or timed out.

fn failed() -> Value {
    json!({ "error": "timed out after 120 s", "reply": "Queen Il", "cited": [] })
}

#[test]
fn a_failed_reply_is_not_correct_not_invented_and_never_in_time() {
    let mut records = many("a", 7, json!({}));
    records.extend(many("b", 3, failed()));
    let report = report(&records);
    let verdict = &report.verdicts[0];
    assert_eq!((verdict.asked, verdict.correct), (10, 7));
    assert_eq!((verdict.no_reply, verdict.invented), (3, 0));
    assert!(!verdict.passed);
    // Their time was 1,000 ms, but nothing was complete by then.
    assert_eq!((verdict.in_time, verdict.fast), (7, Some(false)));
    let score = &report.scores[0];
    assert_eq!((score.asked, score.correct, score.no_reply), (10, 7, 3));
    assert_eq!(score.in_time, 7);
    assert_eq!(report.types[0].correct, 7);
    assert_eq!(report.failed.len(), 3);
    assert_eq!(
        report.failed[0].reasons,
        ["no reply: timed out after 120 s"]
    );
    assert_eq!(report.sample.len(), 7);
}

#[test]
fn the_text_counts_and_shows_failed_replies() {
    let mut records = many("a", 7, json!({}));
    records.extend(many("b", 3, failed()));
    let text = report(&records).to_string();
    for line in [
        "- large (qwen3.5-4b-q4_k_m): FAIL, partial (1 of 3 Worlds). Correct 7/10 (70.0%), invented 0/10 (0.0%), leaks 0. No reply: 3.",
        "| one | large | Full | 7/10 | 0/10 | 0 | 7/10 | 3 without a reply |",
        "  - no reply: timed out after 120 s",
        "  > Queen Il",
    ] {
        assert!(text.lines().any(|l| l == line), "no {line:?} in\n{text}");
    }
    let clean = report(&many("a", 7, json!({}))).to_string();
    assert!(!clean.contains("No reply") && !clean.contains("without a reply"));
}

// The setup.

fn setup(gpu: &str, driver: &str, backend: &str) -> Value {
    json!({ "gpu": gpu, "driver": driver, "backend": backend, "contextLength": 4096,
            "generationFile": "Big.gguf", "embeddingFile": "Embed.gguf" })
}

#[test]
fn the_text_states_each_different_setup_once() {
    let mut records = many(
        "a",
        2,
        json!({ "setup": setup("RTX 5060", "621.24", "cuda") }),
    );
    records.extend(many(
        "b",
        2,
        json!({ "setup": setup("RTX 5060", "", "vulkan") }),
    ));
    records.extend(many(
        "c",
        2,
        json!({ "setup": setup("RTX 5060", "621.24", "cuda") }),
    ));
    records.extend(many("d", 1, json!({})));
    let report = report(&records);
    assert_eq!(report.setups.len(), 2);
    let text = report.to_string();
    assert!(
        text.contains(
            "\n\n## Setup\n\n\
             - large: RTX 5060 (driver 621.24), backend cuda, context 4096 tokens\n  Big.gguf, Embed.gguf\n\
             - large: RTX 5060, backend vulkan, context 4096 tokens\n  Big.gguf, Embed.gguf\n\n\
             ## Scores by World\n"
        ),
        "{text}"
    );
}

#[test]
fn without_a_setup_the_text_has_no_setup_section() {
    let text = report(&many("a", 2, json!({}))).to_string();
    assert!(!text.contains("## Setup"), "{text}");
}
