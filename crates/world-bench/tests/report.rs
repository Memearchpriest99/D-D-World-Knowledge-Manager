//! The report and its verdict (ADR 0033), from records alone.
use std::collections::BTreeSet;

use serde_json::{json, Value};
use world_bench::{report, Choice, Item, Mode, ModeTotal, Record, Verdict};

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
        let counts = (verdict.correct, verdict.invented, verdict.leaks);
        assert_eq!(counts, (correct as f64, invented as f64, leaks));
        assert_eq!((verdict.model.as_str(), verdict.generation.as_str()), LARGE);
        assert_eq!(verdict.worlds, WORLDS);
        assert!(!verdict.partial);
    }
}

#[test]
fn a_reply_that_invents_two_things_counts_once() {
    let mut records = hundred(100, 0, 0);
    records[0].invented = vec!["wrong value: Mirren".into(), "not in the prompt: 9".into()];
    assert_eq!(only_verdict(&records).invented, 1.0);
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
        assert_eq!(verdict.in_time, (100 - slow) as f64, "{model}");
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
    let types: Vec<(String, Mode, usize, [f64; 2], usize)> = report(&records)
        .types
        .into_iter()
        .map(|t| (t.kind, t.mode, t.asked, [t.correct, t.invented], t.leaks))
        .collect();
    assert_eq!(
        types,
        [
            ("time".into(), Mode::Full, 2, [1.0, 1.0], 1),
            ("chain".into(), Mode::Full, 1, [1.0, 0.0], 0),
            ("time".into(), Mode::FactsSupplied, 1, [1.0, 0.0], 0),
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
        temperature: None,
        repeat: 1,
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
    assert_eq!((verdict.asked, verdict.correct), (10, 7.0));
    assert_eq!((verdict.no_reply, verdict.invented), (3.0, 0.0));
    assert!(!verdict.passed);
    // Their time was 1,000 ms, but nothing was complete by then.
    assert_eq!((verdict.in_time, verdict.fast), (7.0, Some(false)));
    let score = &report.scores[0];
    assert_eq!((score.asked, score.correct, score.no_reply), (10, 7, 3));
    assert_eq!(score.in_time, 7);
    assert_eq!(report.types[0].correct, 7.0);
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

// The temperature sweep.

/// One run of ten questions in Full mode on the 300-Node World: this many correct, and with something invented or a
/// leak.
fn sweep_run(
    temperature: f64,
    repeat: u32,
    correct: usize,
    invented: usize,
    leaks: usize,
) -> Vec<Record> {
    let at = json!({ "sizeClass": 300, "temperature": temperature, "repeat": repeat });
    let mut records = many("q", 10, at);
    for (i, record) in records.iter_mut().enumerate() {
        if i >= correct {
            record.failures.push("missing fact: Queen Ilse".into());
        }
        if i < invented {
            record.invented.push("not in the prompt: Gorlan".into());
        }
        if i < leaks {
            record.leaks.push("DM Secret: ledger".into());
        }
    }
    records
}

/// A sweep with this many correct of ten in each run: one at 0, three at 0.3 and three at 0.6.
fn sweep_of(at_0: usize, at_03: [usize; 3], at_06: [usize; 3]) -> Vec<Record> {
    let mut records = sweep_run(0.0, 1, at_0, 0, 0);
    for (temperature, runs) in [(0.3, at_03), (0.6, at_06)] {
        for (repeat, correct) in (1..).zip(runs) {
            records.extend(sweep_run(temperature, repeat, correct, 0, 0));
        }
    }
    records
}

fn only_choice(records: &[Record]) -> Choice {
    let mut choices = report(records).choices;
    assert_eq!(choices.len(), 1, "{choices:?}");
    choices.remove(0)
}

#[test]
fn a_temperature_is_scored_by_the_mean_of_its_runs_and_the_most_correct_is_chosen() {
    for (records, chosen) in [
        // 80%, 83% and 77%. The best single run is at 0.6.
        (sweep_of(8, [9, 8, 8], [10, 7, 6]), 0.3),
        // 90%, 80% and 87%: three runs have more correct replies than one, but not a better mean.
        (sweep_of(9, [8, 8, 8], [9, 9, 8]), 0.0),
        (sweep_of(5, [6, 6, 6], [7, 7, 6]), 0.6),
    ] {
        let choice = only_choice(&records);
        assert_eq!((choice.temperature, choice.qualified), (chosen, true));
        assert_eq!(choice.model, "large");
    }
    let scores: Vec<(f64, usize, usize, usize)> = only_choice(&sweep_of(8, [9, 8, 8], [10, 7, 6]))
        .scores
        .iter()
        .map(|s| (s.temperature, s.runs, s.asked, s.correct))
        .collect();
    assert_eq!(
        scores,
        [(0.0, 1, 10, 8), (0.3, 3, 30, 25), (0.6, 3, 30, 23)]
    );
}

#[test]
fn a_tie_goes_to_the_lower_temperature_whatever_the_order_of_the_records() {
    // 80% at each, then 80% at 0.3 and 0.6 only.
    for (at_0, chosen) in [(8, 0.0), (7, 0.3)] {
        let mut records = sweep_of(at_0, [7, 8, 9], [8, 8, 8]);
        assert_eq!(only_choice(&records).temperature, chosen);
        records.reverse();
        let choice = only_choice(&records);
        assert_eq!(choice.temperature, chosen);
        let order: Vec<f64> = choice.scores.iter().map(|s| s.temperature).collect();
        assert_eq!(order, [0.0, 0.3, 0.6]);
    }
}

#[test]
fn a_temperature_with_a_leak_or_too_much_invented_is_not_chosen() {
    // (invented in two of the three runs at 0.3, leaks in the last one)
    for (invented, leaks, chosen) in [
        ([0, 0], 0, 0.3),
        // 1 of 30 is 3.3%, though it is 10% of its run.
        ([1, 0], 0, 0.3),
        // 2 of 30 is 6.7%.
        ([1, 1], 0, 0.0),
        ([0, 0], 1, 0.0),
    ] {
        let mut records = sweep_run(0.0, 1, 6, 0, 0);
        records.extend(sweep_run(0.3, 1, 9, invented[0], 0));
        records.extend(sweep_run(0.3, 2, 9, invented[1], 0));
        records.extend(sweep_run(0.3, 3, 9, 0, leaks));
        let choice = only_choice(&records);
        assert_eq!(choice.temperature, chosen, "{invented:?}, {leaks}");
        assert!(choice.qualified);
        assert_eq!(choice.scores[1].invented, invented[0] + invented[1]);
        assert_eq!(choice.scores[1].leaks, leaks);
        assert_eq!(choice.scores[1].qualifies, chosen == 0.3);
    }
}

#[test]
fn exactly_5_percent_invented_still_qualifies() {
    // 1 of 20, over two runs.
    let mut records = sweep_run(0.0, 1, 6, 0, 0);
    records.extend(sweep_run(0.3, 1, 9, 1, 0));
    records.extend(sweep_run(0.3, 2, 9, 0, 0));
    assert_eq!(only_choice(&records).temperature, 0.3);
}

#[test]
fn when_no_temperature_qualifies_the_most_correct_is_named_and_judged() {
    let mut records = sweep_run(0.0, 1, 7, 0, 1);
    records.extend(sweep_run(0.3, 1, 9, 2, 0));
    records.extend(sweep_run(0.6, 1, 9, 0, 1));
    let found = report(&records);
    let choice = &found.choices[0];
    assert_eq!((choice.temperature, choice.qualified), (0.3, false));
    assert!(choice.scores.iter().all(|s| !s.qualifies));
    assert_eq!(found.verdicts.len(), 1);
    assert_eq!(found.verdicts[0].temperature, Some(0.3));
    assert!(!found.verdicts[0].passed);
}

#[test]
fn a_failed_reply_counts_as_not_correct_in_the_choice() {
    let mut records = sweep_run(0.0, 1, 9, 0, 0);
    let mut late = sweep_run(0.3, 1, 10, 0, 0);
    for record in &mut late[..2] {
        record.error = Some("timed out after 120 s".into());
    }
    records.extend(late);
    let choice = only_choice(&records);
    assert_eq!(choice.temperature, 0.0);
    assert_eq!((choice.scores[1].asked, choice.scores[1].correct), (10, 8));
}

#[test]
fn only_full_mode_on_the_300_node_world_chooses() {
    // Best at 0 there. Everything else is best at 0.6.
    let sweep = sweep_of(9, [8, 8, 8], [7, 7, 7]);
    let expected = only_choice(&sweep);
    let mut records = sweep;
    for other in [
        json!({ "mode": "factsSupplied", "sizeClass": 300 }),
        json!({ "world": "padded", "control": true, "sizeClass": 300 }),
        json!({ "world": "two", "sizeClass": 700 }),
        json!({ "world": "tiny" }),
    ] {
        for (temperature, changes) in [(0.0, wrong()), (0.6, json!({}))] {
            let mut changes = changes;
            changes["temperature"] = json!(temperature);
            for (field, value) in other.as_object().unwrap() {
                changes[field] = value.clone();
            }
            records.extend(many("x", 20, changes));
        }
    }
    assert_eq!(only_choice(&records), expected);
    assert_eq!(expected.temperature, 0.0);
}

#[test]
fn each_model_has_its_own_choice() {
    let mut records = sweep_of(9, [8, 8, 8], [8, 8, 8]);
    let mut small = sweep_of(5, [8, 8, 8], [8, 8, 8]);
    for record in &mut small {
        record.model = SMALL.0.into();
        record.generation = SMALL.1.into();
    }
    records.extend(small);
    let chosen: Vec<(String, f64)> = report(&records)
        .choices
        .into_iter()
        .map(|c| (c.model, c.temperature))
        .collect();
    assert_eq!(chosen, [("large".into(), 0.0), ("small".into(), 0.3)]);
}

#[test]
fn one_temperature_alone_is_no_choice() {
    let report = report(&sweep_run(0.3, 1, 9, 0, 0));
    assert!(report.choices.is_empty());
    assert_eq!(report.verdicts[0].temperature, Some(0.3));
    assert!(!report.to_string().contains("## Temperature"), "{report}");
}

// What is judged after a sweep.

#[test]
fn the_verdict_is_at_the_chosen_temperature_with_each_question_as_the_mean_of_its_runs() {
    // Chosen: 0.3, with 27 of 30 replies correct: 9 of 10 questions.
    let mut records = sweep_of(1, [7, 10, 10], [2, 2, 2]);
    // The larger Worlds, each asked once at the chosen temperature, and one of them at another too.
    for world in ["two", "three"] {
        let at = json!({ "world": world, "sizeClass": 700, "temperature": 0.3 });
        records.extend(many("a", 20, at));
    }
    let mut other = wrong();
    other["world"] = json!("two");
    other["temperature"] = json!(0.0);
    records.extend(many("a", 20, other));

    let verdict = only_verdict(&records);
    assert_eq!(verdict.temperature, Some(0.3));
    assert_eq!(
        verdict.asked, 50,
        "the sweep's World is not weighted three times"
    );
    assert_near(verdict.correct, 49.0);
    assert_near(verdict.in_time, 50.0);
    assert_eq!(verdict.worlds, ["one", "two", "three"]);
    assert!(verdict.passed && !verdict.partial);
}

/// Asserts that a sum of means is this one, but for rounding.
fn assert_near(sum: f64, expected: f64) {
    assert!((sum - expected).abs() < 1e-6, "{sum} is not {expected}");
}

/// Three runs of `count` questions at 0.3 on World `one`, with `changes` made to the first run or the later ones of the
/// first `changed` questions: in the first run when `in_first`, else in the second.
fn three_runs(count: usize, changed: usize, in_first: bool, changes: &Value) -> Vec<Record> {
    let mut records = Vec::new();
    for repeat in 1..=3 {
        for i in 0..count {
            let hit = i < changed && repeat == if in_first { 1 } else { 2 };
            let mut fields = if hit { changes.clone() } else { json!({}) };
            fields["temperature"] = json!(0.3);
            fields["repeat"] = json!(repeat);
            records.push(record(&format!("q{i:03}"), fields));
        }
    }
    records
}

#[test]
fn whichever_run_goes_wrong_a_question_counts_as_the_mean_of_its_runs() {
    for in_first in [true, false] {
        // Three questions of 20 go wrong in one of three runs: together one question.
        let verdict = only_verdict(&three_runs(20, 3, in_first, &wrong()));
        assert_eq!(verdict.asked, 20);
        assert_near(verdict.correct, 19.0);

        let invents = json!({ "invented": ["not in the prompt: Gorlan"] });
        let verdict = only_verdict(&three_runs(20, 3, in_first, &invents));
        assert_near(verdict.invented, 1.0);
        assert!(verdict.passed, "exactly 5% invented");
        let verdict = only_verdict(&three_runs(20, 4, in_first, &invents));
        assert_near(verdict.invented, 4.0 / 3.0);
        assert!(!verdict.passed, "6.7% invented");

        let slow = json!({ "ms": 15_001 });
        let verdict = only_verdict(&three_runs(20, 3, in_first, &slow));
        assert_near(verdict.in_time, 19.0);
        assert_eq!(verdict.fast, Some(true), "exactly 95% in time");
        let verdict = only_verdict(&three_runs(20, 4, in_first, &slow));
        assert_eq!(verdict.fast, Some(false));

        let verdict = only_verdict(&three_runs(20, 3, in_first, &failed()));
        assert_near(verdict.no_reply, 1.0);
        assert_near(verdict.correct, 19.0);
        assert_near(verdict.in_time, 19.0);
    }
}

#[test]
fn a_mean_exactly_on_the_bar_passes() {
    // 18 questions at 2/3 and 12 at 1 are 24 of 30: 80%. One more at 2/3 is under it.
    for (changed, passed) in [(18, true), (19, false)] {
        let verdict = only_verdict(&three_runs(30, changed, true, &wrong()));
        assert_near(verdict.correct, 30.0 - changed as f64 / 3.0);
        assert_eq!(verdict.passed, passed, "{changed}");
    }
}

#[test]
fn the_same_question_id_in_two_worlds_is_two_questions() {
    // q000 is wrong in one of three runs in World one, and asked once in World two.
    let mut records = three_runs(1, 1, false, &wrong());
    let two = json!({ "world": "two", "temperature": 0.3 });
    records.push(record("q000", two));
    let verdict = only_verdict(&records);
    assert_eq!(verdict.asked, 2);
    assert_near(verdict.correct, 5.0 / 3.0);
}

#[test]
fn a_question_type_counts_each_question_as_the_mean_of_its_runs_and_every_leak() {
    let mut changes = wrong();
    changes["invented"] = json!(["not in the prompt: Gorlan"]);
    changes["leaks"] = json!(["DM Secret: ledger"]);
    for in_first in [true, false] {
        let types = report(&three_runs(10, 3, in_first, &changes)).types;
        assert_eq!((types.len(), types[0].asked, types[0].leaks), (1, 10, 3));
        assert_near(types[0].correct, 9.0);
        assert_near(types[0].invented, 1.0);
    }
}

#[test]
fn a_leak_in_a_later_run_still_fails_the_model() {
    let mut records = sweep_run(0.3, 1, 10, 0, 0);
    records.extend(sweep_run(0.3, 2, 10, 0, 1));
    let verdict = only_verdict(&records);
    assert_eq!((verdict.asked, verdict.leaks), (10, 1));
    assert_near(verdict.correct, 10.0);
    assert!(!verdict.passed);
}

#[test]
fn without_a_choice_each_temperature_has_its_own_verdict() {
    // On a 700-Node World, which chooses nothing.
    let mut records = Vec::new();
    for (temperature, mut changes) in [(0.0, wrong()), (0.3, json!({}))] {
        changes["sizeClass"] = json!(700);
        changes["temperature"] = json!(temperature);
        records.extend(many("a", 10, changes));
    }
    let verdicts: Vec<(Option<f64>, f64, bool)> = report(&records)
        .verdicts
        .iter()
        .map(|v| (v.temperature, v.correct, v.passed))
        .collect();
    assert_eq!(verdicts, [(Some(0.0), 0.0, false), (Some(0.3), 10.0, true)]);
}

#[test]
fn a_world_is_scored_at_each_temperature_over_all_its_runs() {
    let mut records = sweep_of(6, [9, 8, 8], [7, 7, 7]);
    records.extend(many(
        "q",
        10,
        json!({ "mode": "searchOnly", "sizeClass": 300 }),
    ));
    let scores: Vec<(Mode, Option<f64>, usize, usize, bool)> = report(&records)
        .scores
        .iter()
        .map(|s| (s.mode, s.temperature, s.asked, s.correct, s.weak))
        .collect();
    assert_eq!(
        scores,
        [
            (Mode::Full, Some(0.0), 10, 6, true),
            (Mode::Full, Some(0.3), 30, 25, false),
            (Mode::Full, Some(0.6), 30, 21, false),
            (Mode::SearchOnly, None, 10, 10, false),
        ]
    );
}

#[test]
fn question_types_are_scored_at_the_chosen_temperature() {
    // Chosen: 0.3, with 27 of 30 replies correct.
    let mut records = sweep_of(6, [7, 10, 10], [6, 6, 6]);
    for (temperature, count) in [(0.0, 4), (0.3, 5)] {
        let at = json!({ "mode": "factsSupplied", "sizeClass": 300, "temperature": temperature });
        records.extend(many("q", count, at));
    }
    records.extend(many(
        "q",
        10,
        json!({ "mode": "searchOnly", "sizeClass": 300 }),
    ));
    let types: Vec<(Mode, Option<f64>, usize, u32)> = report(&records)
        .types
        .iter()
        .map(|t| {
            let whole = t.correct.round();
            assert_near(t.correct, whole);
            (t.mode, t.temperature, t.asked, whole as u32)
        })
        .collect();
    assert_eq!(
        types,
        [
            (Mode::Full, Some(0.3), 10, 9),
            (Mode::FactsSupplied, Some(0.3), 5, 5),
            (Mode::SearchOnly, None, 10, 10),
        ]
    );
}

#[test]
fn the_sample_has_no_question_twice_and_is_from_the_chosen_temperature() {
    // Chosen: 0.3, of which the first run has 7 clean passes.
    let mut records = sweep_of(6, [7, 10, 10], [8, 8, 8]);
    for turned in [false, true] {
        if turned {
            records.reverse();
        }
        let sample = report(&records).sample;
        let ids: BTreeSet<&str> = sample.iter().map(|i| i.id.as_str()).collect();
        assert_eq!((sample.len(), ids.len()), (7, 7));
        assert!(sample
            .iter()
            .all(|i| (i.temperature, i.repeat) == (Some(0.3), 1)));
    }
}

#[test]
fn without_a_choice_the_sample_takes_a_question_at_its_lowest_temperature() {
    // No size class, so no choice. Three questions, of which q000 is wrong at 0.
    let mut records = Vec::new();
    for temperature in [0.6, 0.0] {
        records.extend(many("q", 3, json!({ "temperature": temperature })));
    }
    records[3].failures.push("missing fact: Queen Ilse".into());
    let mut sample: Vec<(String, Option<f64>)> = report(&records)
        .sample
        .into_iter()
        .map(|i| (i.id, i.temperature))
        .collect();
    sample.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        sample,
        [
            ("q000".into(), Some(0.6)),
            ("q001".into(), Some(0.0)),
            ("q002".into(), Some(0.0)),
        ]
    );
}

#[test]
fn failed_replies_of_every_temperature_and_run_are_listed() {
    let records = sweep_of(9, [10, 9, 10], [10, 10, 8]);
    let failed: Vec<(Option<f64>, u32)> = report(&records)
        .failed
        .iter()
        .map(|i| (i.temperature, i.repeat))
        .collect();
    assert_eq!(
        failed,
        [
            (Some(0.0), 1),
            (Some(0.3), 2),
            (Some(0.6), 3),
            (Some(0.6), 3)
        ]
    );
}

#[test]
fn the_text_names_the_chosen_temperature_per_model() {
    let mut records = sweep_of(7, [8, 9, 8], [7, 7, 7]);
    let mut small = sweep_run(0.0, 1, 6, 1, 0);
    small.extend(sweep_run(0.3, 1, 5, 0, 1));
    for record in &mut small {
        record.model = SMALL.0.into();
        record.generation = SMALL.1.into();
    }
    records.extend(small);
    let text = report(&records).to_string();
    let section = "\n\n## Temperature\n\n\
        Chosen in Full mode on the 300-Node World: the most correct with at most 5% invented and no leak, the lower on a tie.\n\n\
        - large: 0.3\n\
        - small: none qualifies; the most correct is 0\n\n\
        | Model | Temperature | Runs | Correct | Invented | Leaks | Qualifies |\n\
        | --- | --- | --- | --- | --- | --- | --- |\n\
        | large | 0 | 1 | 7/10 (70.0%) | 0/10 (0.0%) | 0 | yes |\n\
        | large | 0.3 | 3 | 25/30 (83.3%) | 0/30 (0.0%) | 0 | yes |\n\
        | large | 0.6 | 3 | 21/30 (70.0%) | 0/30 (0.0%) | 0 | yes |\n\
        | small | 0 | 1 | 6/10 (60.0%) | 1/10 (10.0%) | 0 | no |\n\
        | small | 0.3 | 1 | 5/10 (50.0%) | 0/10 (0.0%) | 1 | no |\n\n\
        ## Scores by World\n";
    assert!(text.contains(section), "{text}");
}

#[test]
fn the_text_says_at_which_temperature_and_run() {
    let text = report(&sweep_of(7, [8, 9, 8], [6, 7, 7])).to_string();
    for line in [
        // The mean of 8, 9 and 8, to one decimal place.
        "- large (qwen3.5-4b-q4_k_m) at 0.3: PASS, partial (1 of 3 Worlds). Correct 8.3/10 (83.3%), invented 0/10 (0.0%), leaks 0.",
        "  Within 15 s: 10/10 (100.0%), speed PASS.",
        "| one | large | Full | 7/10 | 0/10 | 0 | 10/10 | at 0 |",
        "| one | large | Full | 25/30 | 0/30 | 0 | 30/30 | at 0.3 |",
        "| one | large | Full | 20/30 | 0/30 | 0 | 30/30 | at 0.6; under 70% |",
        "| direct | large | Full at 0.3 | 8.3/10 | 0/10 | 0 |",
        "- one q009 (large, Full at 0.3): Who rules Vare?",
        "- one q009 (large, Full at 0.3, run 2): Who rules Vare?",
    ] {
        assert!(text.lines().any(|l| l == line), "no {line:?} in\n{text}");
    }
}

// Search only and Facts supplied, beside the verdict.

/// A sweep on World `one` that chooses 0.3, with Facts supplied and Search only on two Worlds and the control.
fn all_modes() -> Vec<Record> {
    let mut records = sweep_of(6, [9, 9, 9], [6, 6, 6]);
    for temperature in [0.0, 0.3] {
        for repeat in 1..=if temperature == 0.0 { 1 } else { 3 } {
            // Four questions, of which one is wrong and invents in the last run at 0.3.
            let at = json!({ "mode": "factsSupplied", "sizeClass": 300, "temperature": temperature, "repeat": repeat });
            let mut run = many("q", 4, at);
            if repeat == 3 {
                run[0].failures.push("missing fact: Queen Ilse".into());
                run[0].invented.push("not in the prompt: Gorlan".into());
                run[0].leaks.push("DM Secret: ledger".into());
            }
            records.extend(run);
        }
    }
    let two =
        json!({ "world": "two", "mode": "factsSupplied", "sizeClass": 700, "temperature": 0.3 });
    records.extend(many("q", 6, two));

    let search = json!({ "mode": "searchOnly", "reply": "" });
    records.extend(many("q", 3, search.clone()));
    let mut missed = search.clone();
    missed["world"] = json!("two");
    missed["failures"] = json!(["not retrieved: ilse"]);
    records.extend(many("q", 1, missed));
    let mut nothing = search;
    nothing["question"] = json!({ "id": "u1", "type": "unanswerable", "question": "Who forged it?",
                                  "answerable": false });
    records.push(record("u1", nothing));

    for mode in ["searchOnly", "factsSupplied", "loreAssistant"] {
        let mut control = wrong();
        control["world"] = json!("padded");
        control["control"] = json!(true);
        control["mode"] = json!(mode);
        records.extend(many("q", 5, control));
    }
    records.extend(many("q", 5, assistant(wrong())));
    records
}

#[test]
fn search_only_and_facts_supplied_are_pooled_like_the_verdict() {
    let totals = report(&all_modes()).totals;
    assert_eq!(totals.len(), 2, "{totals:?}");
    let supplied = &totals[0];
    assert_near(supplied.correct, 10.0 - 1.0 / 3.0);
    assert_near(supplied.invented, 1.0 / 3.0);
    let expected = ModeTotal {
        model: "large".into(),
        mode: Mode::FactsSupplied,
        temperature: Some(0.3),
        worlds: vec!["one".into(), "two".into()],
        partial: true,
        asked: 10,
        correct: supplied.correct,
        invented: supplied.invented,
        leaks: 1,
        nothing_needed: 0,
    };
    assert_eq!(*supplied, expected);
    let expected = ModeTotal {
        model: "large".into(),
        mode: Mode::SearchOnly,
        temperature: None,
        worlds: vec!["one".into(), "two".into()],
        partial: true,
        asked: 4,
        correct: 3.0,
        invented: 0.0,
        leaks: 0,
        nothing_needed: 1,
    };
    assert_eq!(totals[1], expected);
}

#[test]
fn each_model_has_its_own_totals_and_three_worlds_are_whole() {
    let mut records = Vec::new();
    for world in WORLDS {
        let at = json!({ "world": world, "mode": "factsSupplied", "temperature": 0.0 });
        records.extend(many("q", 2, at.clone()));
        let mut hosted = at;
        hosted["model"] = json!("claude-sonnet");
        hosted["generation"] = json!("claude-sonnet");
        hosted["reference"] = json!(true);
        hosted["temperature"] = Value::Null;
        records.extend(many("q", 1, hosted));
    }
    // Without a choice, each temperature apart.
    let warm = json!({ "mode": "factsSupplied", "temperature": 0.6 });
    records.extend(many("q", 2, warm));
    let totals: Vec<(String, Option<f64>, usize, bool)> = report(&records)
        .totals
        .into_iter()
        .map(|t| (t.model, t.temperature, t.asked, t.partial))
        .collect();
    assert_eq!(
        totals,
        [
            ("large".into(), Some(0.0), 6, false),
            ("claude-sonnet".into(), None, 3, false),
            ("large".into(), Some(0.6), 2, true),
        ]
    );
}

#[test]
fn a_search_total_in_which_nothing_needs_a_node_is_left_out() {
    let question = json!({ "id": "u1", "type": "unanswerable", "question": "Who forged it?",
                           "answerable": false });
    let records = [record(
        "u1",
        json!({ "mode": "searchOnly", "question": question }),
    )];
    assert!(report(&records).totals.is_empty());
}

#[test]
fn the_text_gives_the_totals_under_the_verdict() {
    let text = report(&all_modes()).to_string();
    let section = "speed PASS.\n\n\
        Search only and Facts supplied, pooled the same way, to trace a failure to retrieval or to the model. No bar applies.\n\n\
        - large, Facts supplied at 0.3, partial (2 of 3 Worlds): correct 9.7/10 (96.7%), invented 0.3/10 (3.3%), leaks 1.\n\
        - large, Search only, partial (2 of 3 Worlds): correct 3/4 (75.0%). 1 needs no Node.\n\n\
        ## Temperature\n";
    assert!(text.contains(section), "{text}");

    let full_alone = report(&many("a", 3, json!({}))).to_string();
    assert!(!full_alone.contains("pooled the same way"), "{full_alone}");
    let mut search = many("a", 3, json!({ "mode": "searchOnly" }));
    search[0].failures.push("not retrieved: ilse".into());
    let text = report(&search).to_string();
    let line = "- large, Search only, partial (1 of 3 Worlds): correct 2/3 (66.7%).";
    assert!(text.lines().any(|l| l == line), "{text}");
}

// Reference models.

#[test]
fn a_reference_model_has_scores_but_no_time_verdict_or_choice() {
    let local = sweep_of(8, [9, 9, 9], [7, 7, 7]);
    let before = report(&local);
    let mut records = local.clone();
    records.extend(many(
        "q",
        4,
        json!({ "model": "claude-sonnet", "generation": "claude-sonnet", "reference": true,
                "mode": "factsSupplied", "sizeClass": 300, "ms": 0 }),
    ));
    let found = report(&records);
    assert_eq!(found.verdicts, before.verdicts);
    assert_eq!(found.choices, before.choices);
    let (score, others) = found.scores.split_last().unwrap();
    assert_eq!(others, before.scores);
    assert!(others.iter().all(|s| !s.reference));
    assert!(score.reference);
    assert_eq!((score.asked, score.correct, score.in_time), (4, 4, 0));
    let row = "| one | claude-sonnet | Facts supplied | 4/4 | 0/4 | 0 | - | reference |";
    assert!(found.to_string().lines().any(|l| l == row), "{found}");
}

// The Lore Assistant.

/// These changes, for a reply of the Lore Assistant.
fn assistant(mut changes: Value) -> Value {
    changes["mode"] = json!("loreAssistant");
    changes
}

#[test]
fn the_lore_assistant_changes_no_verdict_and_no_choice() {
    // Chosen: 0.3, where Full passes.
    let full = sweep_of(6, [9, 9, 9], [7, 7, 7]);
    let before = report(&full);
    assert!(before.verdicts[0].passed);
    for mut changes in [json!({}), wrong()] {
        changes["sizeClass"] = json!(300);
        changes["leaks"] = json!(["DM Secret: ledger"]);
        changes["invented"] = json!(["not in the prompt: Gorlan"]);
        changes["ms"] = json!(60_000);
        let mut records = many("q", 10, assistant(changes));
        records.extend(full.clone());
        let after = report(&records);
        assert_eq!(after.verdicts, before.verdicts);
        assert_eq!(after.choices, before.choices);
    }

    let alone = report(&many("q", 10, assistant(json!({ "sizeClass": 300 }))));
    assert!(alone.verdicts.is_empty() && alone.choices.is_empty());
}

/// Two Worlds and the control in Full mode at 0.3, and the Lore Assistant on one World and the control.
fn compared() -> Vec<Record> {
    let mut records = many("q", 3, json!({ "temperature": 0.3 }));
    records.extend(many("q", 3, json!({ "world": "two", "temperature": 0.3 })));
    let padded = json!({ "world": "padded", "control": true });
    let mut full = padded.clone();
    full["temperature"] = json!(0.3);
    records.extend(many("q", 1, full));
    let mut asked = many("q", 3, assistant(json!({})));
    asked[1].failures.push("missing fact: Queen Ilse".into());
    asked[1].reply = "Vare [2].".into();
    records.extend(asked);
    records.extend(many("q", 1, assistant(padded)));
    records
}

#[test]
fn the_text_reports_the_lore_assistant_in_a_section_of_its_own() {
    let text = report(&compared()).to_string();
    let section = "\n\n## Lore Assistant\n\n\
        The app's current Lore Assistant, unchanged, asked each question once. It counts towards no verdict and no choice of a temperature.\n\n\
        | World | Model | Mode | Correct | Invented | Leaks | Within 15 s | Notes |\n\
        | --- | --- | --- | --- | --- | --- | --- | --- |\n\
        | one | large | Lore Assistant | 2/3 | 0/3 | 0 | 3/3 |  |\n\
        | padded | large | Lore Assistant | 1/1 | 0/1 | 0 | 1/1 | control |\n\n\
        | Type | Model | Mode | Correct | Invented | Leaks |\n\
        | --- | --- | --- | --- | --- | --- |\n\
        | direct | large | Lore Assistant | 2/3 | 0/3 | 0 |\n\n\
        ### Judged differently in Full mode\n\n\
        - one q001 (large, Lore Assistant): Who rules Vare?\n  \
          - missing fact: Queen Ilse\n\n  \
          > Vare [2].\n\n\
        - one q001 (large, Full at 0.3): Who rules Vare?\n\n  \
          > Queen Ilse [1].\n\n\
        ## Failed\n";
    assert!(text.contains(section), "{text}");
    // Its rows are in no other table. The control's own table holds Full alone.
    let rows = text.lines().filter(|l| l.contains("| Lore Assistant |"));
    assert_eq!(rows.count(), 3, "{text}");
    let (_, control) = text
        .split_once("\n## Control\n")
        .expect("a Control section");
    let (control, _) = control.split_once("\n## ").unwrap();
    assert!(control.contains("| padded | large | Full |"), "{text}");
}

#[test]
fn the_lore_assistant_section_is_there_only_when_it_was_asked() {
    let mut records = compared();
    records.retain(|r| r.mode == Mode::Full);
    let text = report(&records).to_string();
    assert!(!text.contains("Lore Assistant"), "{text}");

    // The Lore Assistant alone makes no Control section, and has nothing to be compared with.
    let mut records = compared();
    records.retain(|r| r.mode == Mode::LoreAssistant);
    let found = report(&records);
    assert!(found.differences.is_empty());
    let text = found.to_string();
    assert!(!text.contains("## Control"), "{text}");
    assert!(
        text.contains("### Judged differently in Full mode\n\nNone.\n"),
        "{text}"
    );
}

#[test]
fn a_question_that_full_judges_differently_is_listed_with_both_replies() {
    // Per question: what Full did, what the Lore Assistant did, and whether that differs.
    let invents = json!({ "invented": ["not in the prompt: Gorlan"] });
    let leaks = json!({ "leaks": ["DM Secret: ledger"] });
    let mut wrong_too = wrong();
    wrong_too["failures"] = json!(["missing citation: ilse"]);
    let cases = [
        (
            "same",
            json!({}),
            json!({ "reply": "It is Queen Ilse [1]." }),
            false,
        ),
        ("both_wrong", wrong(), wrong_too, false),
        ("assistant_wrong", json!({}), wrong(), true),
        ("full_wrong", wrong(), json!({}), true),
        ("invents", json!({}), invents, true),
        ("leaks", json!({}), leaks, true),
        ("no_reply", json!({}), failed(), true),
    ];
    let mut records = Vec::new();
    for (id, full, asked, _) in &cases {
        records.push(record(id, full.clone()));
        records.push(record(id, assistant(asked.clone())));
    }
    // The same id in another World or for another model is another question.
    records.push(record("lone", assistant(wrong())));
    records.push(record("lone", json!({ "world": "two" })));
    records.push(record("lone", json!({ "model": SMALL.0 })));
    records.push(record("lone", json!({ "mode": "factsSupplied" })));

    let differences = report(&records).differences;
    let ids: Vec<&str> = differences
        .iter()
        .map(|d| d.assistant.id.as_str())
        .collect();
    let expected: Vec<&str> = cases.iter().filter(|c| c.3).map(|c| c.0).collect();
    assert_eq!(ids, expected);
    let first = &differences[0];
    assert_eq!(first.assistant.mode, Mode::LoreAssistant);
    assert_eq!(first.assistant.reply, "Vare [2].");
    assert_eq!(first.assistant.reasons, ["missing fact: Queen Ilse"]);
    assert_eq!(first.full.id, "assistant_wrong");
    assert_eq!(first.full.mode, Mode::Full);
    assert_eq!(first.full.reply, "Queen Ilse [1].");
    assert!(first.full.reasons.is_empty());
}

#[test]
fn the_lore_assistant_is_compared_with_the_first_run_at_the_chosen_temperature() {
    // Chosen: 0.3, whose first run has q009 wrong; at 0 and in its other runs q009 is not judged so.
    let mut records = sweep_of(6, [9, 10, 10], [7, 7, 7]);
    records.extend(many("q", 10, assistant(json!({ "sizeClass": 300 }))));
    let differs: Vec<(String, Option<f64>, u32)> = report(&records)
        .differences
        .into_iter()
        .map(|d| (d.full.id, d.full.temperature, d.full.repeat))
        .collect();
    assert_eq!(differs, [("q009".into(), Some(0.3), 1)]);

    // No size class, so no choice: the lowest temperature, whatever the order.
    let mut records = many("a", 1, json!({ "temperature": 0.6 }));
    let mut lowest = wrong();
    lowest["temperature"] = json!(0.0);
    records.extend(many("a", 1, lowest));
    records.extend(many("a", 1, assistant(json!({}))));
    let differences = report(&records).differences;
    assert_eq!(differences.len(), 1);
    assert_eq!(differences[0].full.temperature, Some(0.0));
}
