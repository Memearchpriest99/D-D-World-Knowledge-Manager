//! The JSON names of a secret Node and of who knows it (ADR 0034, secrets-and-knowers ticket 04). The UI reads `secret`
//! and `knowers` on a Node, so a renamed or missing field would show only in the app.
use serde_json::json;
use tempfile::tempdir;
use world_engine::{
    create_node, create_world, list_labels, neighbourhood_page, set_node_knowers, set_node_labels,
    EdgeFilter, HopLimit,
};

#[test]
fn a_node_says_whether_it_is_secret_and_who_knows_it() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let silas = create_node(&path, "Silas Quint").unwrap().id;
    let cult = create_node(&path, "The Cult").unwrap().id;
    let secret = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Secret")
        .unwrap()
        .id;
    set_node_labels(&path, cult, &[secret]).unwrap();

    let node = serde_json::to_value(set_node_knowers(&path, cult, &[silas]).unwrap()).unwrap();

    let mut keys: Vec<&str> = node
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "hook",
            "id",
            "is_session_log",
            "knowers",
            "labels",
            "over_trait_nudge",
            "secret",
            "secrets",
            "stub",
            "title",
            "traits",
        ]
    );
    assert_eq!(node["secret"], true);
    assert_eq!(
        node["knowers"],
        json!([{ "id": silas, "title": "Silas Quint" }])
    );

    // Viewed as an Audience the fields stay, and the list is empty.
    let view = EdgeFilter {
        audience: Some(silas),
        ..EdgeFilter::default()
    };
    let hood = neighbourhood_page(&path, cult, HopLimit::All, 0, view).unwrap();
    let seen = serde_json::to_value(&hood.nodes[0].node).unwrap();
    assert_eq!(seen["secret"], true);
    assert_eq!(seen["knowers"], json!([]));
}
