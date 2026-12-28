//! A secret Node in a benchmark World (ADR 0034, secrets-and-knowers ticket 05). The benchmark adds dates and Audiences to
//! the Lore Assistant's entries, so an Edge the assistant leaves out must not shift them onto the next one.
use crate::common::tiny_facts;
use std::fs;

use serde_json::json;
use world_bench::export;

#[test]
fn edges_to_a_secret_node_are_left_out_and_the_others_keep_their_own_dates() {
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
    let question = |id: &str, secrets: bool| {
        json!({ "id": id, "type": "direct", "secrets": secrets,
            "question": "Who guards The Old Beacon?",
            "facts": [["Queen Ilse", "Ilse"]], "cite": ["ilse"] })
    };
    let questions = json!([question("q001", false), question("q002", true)]);
    fs::write(folder.join("questions.json"), questions.to_string()).unwrap();

    let prompts = export(&[folder], &dir.path().join("out")).unwrap();

    let (off, on) = (&prompts[0].text, &prompts[1].text);
    assert!(on.contains("betrothed to Queen Ilse"), "{on}");
    assert!(!off.contains("Aldric"), "{off}");
    // The betrothal comes before this Edge, and has no dates and no Audience.
    let guards = format!(
        "- Queen Ilse guards The Old Beacon [{}] (since Highsun 405) (known only to The Salt Guild [{}], Mirren [{}])",
        id("beacon"),
        id("salt_guild"),
        id("mirren"),
    );
    for text in [off, on] {
        assert!(
            text.lines().any(|l| l == guards),
            "no {guards:?} in\n{text}"
        );
    }
}
