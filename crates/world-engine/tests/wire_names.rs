//! The field names of the engine types that cross the wire for the audiences work (ADR 0028). The UI reads these
//! names as JSON, so a missing camelCase rename shows up only in the app. These tests pin the names on the engine side.

use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, delete_node_refusal, edge_audiences_of_node,
    hidden_in_view, set_edge_audiences, AiPredicateSuggestion, EdgeFilter, EngineError,
};

/// The keys of a JSON object, sorted, and checked to be exactly `expected` (camelCase, no more, no fewer).
fn assert_keys(value: &serde_json::Value, expected: &[&str], what: &str) {
    let object = value
        .as_object()
        .unwrap_or_else(|| panic!("{what} is not an object: {value}"));
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    got.sort();
    let mut want = expected.to_vec();
    want.sort();
    assert_eq!(got, want, "field names of {what}");
}

#[test]
fn edge_audiences_serialise_as_edge_id_and_audiences() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "Kazan").unwrap().id;
    let cult = create_node(&path, "The Cult").unwrap().id;
    let edge = create_edge(&path, a, b, "rules", false).unwrap().id;
    set_edge_audiences(&path, edge, &[cult]).unwrap();

    let list = edge_audiences_of_node(&path, a).unwrap();
    let value = serde_json::to_value(&list[0]).unwrap();
    assert_keys(&value, &["edgeId", "audiences"], "an EdgeAudiences entry");
    assert_eq!(value["edgeId"], edge);
}

#[test]
fn the_hidden_set_serialises_as_node_ids_and_edge_ids() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let hidden = hidden_in_view(&path, EdgeFilter::default()).unwrap();
    let value = serde_json::to_value(&hidden).unwrap();
    assert_keys(&value, &["nodeIds", "edgeIds"], "the hidden view result");
}

#[test]
fn a_proposal_carries_its_audience_as_a_named_field() {
    let suggestion = AiPredicateSuggestion {
        fingerprints: vec!["fp".to_string()],
        source_id: 1,
        source_title: "Harasia".to_string(),
        target_id: 2,
        target_title: "Kazan".to_string(),
        predicate: "rules".to_string(),
        audience: Some("The Cult".to_string()),
    };
    let value = serde_json::to_value(&suggestion).unwrap();
    assert_keys(
        &value,
        &[
            "fingerprints",
            "sourceId",
            "sourceTitle",
            "targetId",
            "targetTitle",
            "predicate",
            "audience",
        ],
        "a predicate suggestion (the Proposal's Audience)",
    );
    assert_eq!(value["audience"], "The Cult");
}

#[test]
fn the_sole_audience_delete_refusal_serialises_with_the_keys_the_dialog_reads() {
    let refusal = delete_node_refusal(EngineError::SoleAudience {
        name: "The Cult".to_string(),
        count: 1,
        edge_ids: vec![4],
        edge_names: vec!["Harasia —rules→ Kazan".to_string()],
    });
    let value = serde_json::to_value(&refusal).unwrap();
    assert_keys(
        &value,
        &["kind", "message", "name", "count", "edge_ids", "edge_names"],
        "the sole-Audience delete refusal",
    );
    assert_eq!(value["kind"], "sole_audience");
}
