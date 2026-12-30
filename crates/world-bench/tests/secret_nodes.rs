//! A secret Node in a benchmark World (ADR 0034). Every question is asked with secrets on, so its Edges are listed, and
//! the dates and Audiences that the benchmark adds stay with their own Edge.
use crate::common::tiny_facts;
use std::fs;

use serde_json::json;
use world_bench::export;

#[test]
fn edges_to_a_secret_node_are_listed_and_the_others_keep_their_own_dates() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("case");
    fs::create_dir(&folder).unwrap();
    let mut facts = tiny_facts();
    let nodes = facts["nodes"].as_array_mut().unwrap();
    let id = |key: &str| {
        // Nodes are created in file order, from 1.
        let facts = tiny_facts();
        let nodes = facts["nodes"].as_array().unwrap();
        nodes.iter().position(|n| n["key"] == key).unwrap() + 1
    };
    nodes[id("aldric") - 1]["labels"] = json!(["Person", "Secret"]);
    fs::write(folder.join("facts.json"), facts.to_string()).unwrap();
    let questions = json!([{ "id": "q001", "type": "direct", "question": "Who guards The Old Beacon?",
        "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] }]);
    fs::write(folder.join("questions.json"), questions.to_string()).unwrap();

    let prompts = export(&[folder], &dir.path().join("out")).unwrap();

    let text = &prompts[0].text;
    let betrothed = format!(
        "- King Aldric [{}] betrothed to Queen Ilse (past, rumor)",
        id("aldric")
    );
    assert!(
        text.lines().any(|l| l == betrothed),
        "no {betrothed:?} in\n{text}"
    );
    // The betrothal comes before this Edge, and has no dates and no Audience.
    let guards = format!(
        "- Queen Ilse guards The Old Beacon [{}] (since Highsun 405) (known only to The Salt Guild [{}], Mirren [{}])",
        id("beacon"),
        id("salt_guild"),
        id("mirren"),
    );
    assert!(
        text.lines().any(|l| l == guards),
        "no {guards:?} in\n{text}"
    );
}
