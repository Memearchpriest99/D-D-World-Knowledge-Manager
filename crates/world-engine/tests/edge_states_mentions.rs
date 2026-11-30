//! Mention Edges and Edge state (ticket 25). A mention creates a current, canon Edge. Flipping that
//! Edge to past or rumor is kept when the Node's text is saved again, and a past or rumored Edge
//! still counts as the one Edge for its mention.

use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, edges_of_node, get_edge, set_edge_certainty,
    set_edge_time_state, set_node_text, Certainty, TextField, TimeState,
};

fn mention(title: &str, id: i64) -> String {
    format!("@[{title}](node:{id})")
}

#[test]
fn a_mention_edge_starts_current_and_canon() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mentions.world");
    create_world(&path, "Mentions").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Old Crown").unwrap().id;

    let saved = set_node_text(
        &path,
        a,
        TextField::Hook,
        &format!("Once ruled from {}.", mention("The Old Crown", b)),
        None,
    )
    .unwrap();

    assert_eq!(saved.created.len(), 1);
    let edge = &saved.created[0];
    assert_eq!(
        (edge.predicate.as_str(), edge.time_state, edge.certainty),
        ("is mentioned", TimeState::Current, Certainty::Canon)
    );
    assert_eq!(edge.source, a);
    assert_eq!(edge.target, b);
}

#[test]
fn a_flipped_mention_edge_keeps_its_state_when_the_text_is_saved_again() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mentions.world");
    create_world(&path, "Mentions").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Old Crown").unwrap().id;
    let text = format!("Once ruled from {}.", mention("The Old Crown", b));
    let first = set_node_text(&path, a, TextField::Hook, &text, None).unwrap();
    let edge = first.created[0].id;

    set_edge_time_state(&path, edge, TimeState::Past).unwrap();
    set_edge_certainty(&path, edge, Certainty::Rumor).unwrap();
    let saved = set_node_text(
        &path,
        a,
        TextField::Hook,
        &format!("{text} It fell in the war."),
        None,
    )
    .unwrap();

    assert!(
        saved.created.is_empty(),
        "the mention's Edge already exists, past or not"
    );
    assert!(saved.removed.is_empty(), "the mention is still in the text");
    assert_eq!(saved.mention_edges.len(), 1);
    assert_eq!(saved.mention_edges[0].id, edge);
    let stored = get_edge(&path, edge).unwrap();
    assert_eq!(
        (stored.time_state, stored.certainty),
        (TimeState::Past, Certainty::Rumor)
    );
    assert_eq!(edges_of_node(&path, a).unwrap().len(), 1);
}

#[test]
fn a_mention_repeated_in_one_text_keeps_one_flipped_edge() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mentions.world");
    create_world(&path, "Mentions").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Old Crown").unwrap().id;
    let text = format!(
        "{} then {} again.",
        mention("The Old Crown", b),
        mention("The Old Crown", b)
    );
    let first = set_node_text(&path, a, TextField::Hook, &text, None).unwrap();
    set_edge_time_state(&path, first.created[0].id, TimeState::Past).unwrap();

    let saved = set_node_text(
        &path,
        a,
        TextField::Hook,
        &format!("{text} Still true."),
        None,
    )
    .unwrap();

    assert!(saved.created.is_empty());
    assert_eq!(
        edges_of_node(&path, a).unwrap().len(),
        1,
        "one Edge per mention target"
    );
}

#[test]
fn a_past_or_rumored_edge_already_linking_the_pair_stops_a_mention_creating_one() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mentions.world");
    create_world(&path, "Mentions").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Old Crown").unwrap().id;
    let manual = create_edge(&path, a, b, "ruled", false).unwrap().id;
    set_edge_time_state(&path, manual, TimeState::Past).unwrap();

    let saved = set_node_text(
        &path,
        a,
        TextField::Hook,
        &format!("Once {}.", mention("The Old Crown", b)),
        None,
    )
    .unwrap();

    assert!(
        saved.created.is_empty(),
        "the past Edge is the one Edge for this pair"
    );
    assert!(saved.mention_edges.is_empty());
    assert_eq!(edges_of_node(&path, a).unwrap().len(), 1);
}

#[test]
fn removing_a_flipped_mention_removes_its_edge() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("mentions.world");
    create_world(&path, "Mentions").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Old Crown").unwrap().id;
    let first = set_node_text(
        &path,
        a,
        TextField::Hook,
        &format!("Once {}.", mention("The Old Crown", b)),
        None,
    )
    .unwrap();
    set_edge_certainty(&path, first.created[0].id, Certainty::Rumor).unwrap();

    let saved = set_node_text(
        &path,
        a,
        TextField::Hook,
        "Once ruled from elsewhere.",
        None,
    )
    .unwrap();

    assert_eq!(saved.removed, vec![first.created[0].id]);
    assert!(edges_of_node(&path, a).unwrap().is_empty());
}
