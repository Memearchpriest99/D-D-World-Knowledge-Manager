//! The World Rules pinned before a session proposal are the whole rules (ADR 0034, amendment of 2026-12-30): one that is a
//! secret Node is pinned like any other, with its secrets, and nobody is told who knows it.
mod support;

use inference::{suggest_session_proposals, SESSION_PROPOSAL_KIND};
use support::{rtx, Rig};
use world_engine::{
    create_node, create_world, list_labels, set_node_knowers, set_node_labels, set_node_text,
    update_node, NodeContent, SecretContent, TextField,
};

#[test]
fn a_session_prompt_pins_a_world_rule_that_is_a_secret_node_with_its_secret() {
    let rig = Rig::new(vec![rtx(7131)]);
    let path = rig.dir.path().join("rules.world");
    create_world(&path, "Eldermarch").unwrap();
    let labels = list_labels(&path).unwrap();
    let node = |title: &str, names: &[&str]| {
        let id = create_node(&path, title).unwrap().id;
        let ids: Vec<i64> = names
            .iter()
            .map(|name| labels.iter().find(|l| l.name == *name).unwrap().id)
            .collect();
        set_node_labels(&path, id, &ids).unwrap();
        id
    };
    let hidden = node("The Gods are dead", &["World Rules", "Secret"]);
    let knower = node("Zorvath Kreel", &[]);
    let content = NodeContent {
        title: "The Gods are dead".into(),
        hook: "No prayer has been answered since the Sundering.".into(),
        secrets: vec![SecretContent {
            id: None,
            text: "The Archon killed them.".into(),
            knower_ids: vec![knower],
        }],
        ..Default::default()
    };
    update_node(&path, hidden, content, None).unwrap();
    set_node_knowers(&path, hidden, &[knower]).unwrap();
    node("No spellcasting", &["World Rules"]);
    let a = node("Harasia", &["City"]);
    let b = node("The Sapphire Empire", &["Kingdom"]);
    let session = node("Session 1", &["Session Log"]);
    let bullet = format!("@[Harasia](node:{a}) fought @[The Sapphire Empire](node:{b})");
    set_node_text(&path, session, TextField::Trait(0), &bullet, None).unwrap();
    let ai = rig.ai();
    ai.start();
    rig.fake
        .set_reply(SESSION_PROPOSAL_KIND, r#"{"edges":[],"flips":[]}"#);

    suggest_session_proposals(&ai, &path, session).unwrap();

    let requests = rig.fake.requests();
    let request = requests
        .iter()
        .find(|r| r.kind == SESSION_PROPOSAL_KIND)
        .expect("a session call");
    let sent: String = request.messages.iter().map(|m| m.content.clone()).collect();
    for rule in [
        "No spellcasting",
        "The Gods are dead",
        "the Sundering",
        "The Archon killed them.",
    ] {
        assert!(sent.contains(rule), "the prompt lacks {rule:?}: {sent}");
    }
    assert!(!sent.contains("Zorvath"), "a knower is named: {sent}");
}
