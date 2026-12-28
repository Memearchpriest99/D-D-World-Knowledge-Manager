//! A World Rule that is a secret Node stays out of the session proposal's prompt (ADR 0034, secrets-and-knowers ticket 05).
//! That call has no secrets toggle, so its pinned rules are always the public ones. What a Session Log itself says about a
//! secret Node is decided separately and is not tested here.
mod support;

use inference::{suggest_session_proposals, SESSION_PROPOSAL_KIND};
use support::{rtx, Rig};
use world_engine::{
    create_node, create_world, list_labels, set_node_labels, set_node_text, TextField,
};

#[test]
fn a_session_prompt_pins_no_world_rule_that_is_a_secret_node() {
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
    let hook = "No prayer has been answered since the Sundering.";
    set_node_text(&path, hidden, TextField::Hook, hook, None).unwrap();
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
    assert!(sent.contains("No spellcasting"), "{sent}");
    for leak in ["Gods", "prayer", "Sundering"] {
        assert!(!sent.contains(leak), "the prompt contains {leak:?}: {sent}");
    }
}
