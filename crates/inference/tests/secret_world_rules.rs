//! The World Rules pinned before a session proposal (ADR 0034, amendment of 2026-12-30): one that is a secret Node is pinned
//! like any other, with its title, hook and traits. No secret text of a World Rule or an Era is sent, because that prompt
//! has little space, and that prompt says nothing about who knows a rule. The rules the Lore Assistant pins have both.
mod support;

use inference::{pinned_rules, suggest_session_proposals, SESSION_PROPOSAL_KIND};
use support::{rtx, Rig};
use world_engine::{
    calendar_preset, create_node, create_world, list_labels, save_calendar, save_card, save_eras,
    set_node_known_by, set_node_labels, set_node_text, CalendarPreset, CardContent, EraInput,
    KnownByContent, KnownByScope, NotationKind, SecretEntry, TextField,
};

#[test]
fn a_session_prompt_pins_a_world_rule_that_is_a_secret_node_and_sends_no_secret_text() {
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
    let hidden = node("The Gods are dead", &["World Rules"]);
    let knower = node("Zorvath Kreel", &["Person"]);
    let content = CardContent {
        title: "The Gods are dead".into(),
        hook: "No prayer has been answered since the Sundering.".into(),
        traits: vec!["Temples stand empty".into()],
        secrets: vec![SecretEntry {
            id: None,
            text: "The Archon killed them.".into(),
            known_by: KnownByContent {
                scope: KnownByScope::Some,
                being_hidden: true,
                knower_ids: vec![knower],
            },
        }],
    };
    save_card(&path, hidden, content, None).unwrap();
    let hidden_by = KnownByContent {
        scope: KnownByScope::Some,
        being_hidden: true,
        knower_ids: vec![knower],
    };
    set_node_known_by(&path, hidden, hidden_by).unwrap();
    node("No spellcasting", &["World Rules"]);
    save_calendar(&path, calendar_preset(CalendarPreset::Blank)).unwrap();
    let era = EraInput {
        name: "Age of Ash".into(),
        start: None,
        epoch: None,
        primary: NotationKind::After,
        hook: None,
        secret: true,
        dm_secret: Some("A comet caused it.".into()),
    };
    save_eras(&path, vec![era]).unwrap();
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
        "Temples stand empty",
    ] {
        assert!(sent.contains(rule), "the prompt lacks {rule:?}: {sent}");
    }
    for left_out in ["Archon", "comet", "Zorvath"] {
        assert!(!sent.contains(left_out), "{left_out:?} is sent: {sent}");
    }
    for words in [
        "known only to",
        "hidden by",
        "known to nobody",
        "only when the question asks",
    ] {
        assert!(!sent.contains(words), "{words:?} is sent: {sent}");
    }
    // The assistant and the World Rules status read the same rules with their secrets and who knows each.
    let whole = pinned_rules(&ai, &path).unwrap();
    let known = format!("(secret, hidden by Zorvath Kreel [{knower}])");
    let line = format!(
        "- [{hidden}] The Gods are dead {known}: No prayer has been answered since the Sundering. \
         Traits: Temples stand empty. DM Secrets {known}: The Archon killed them."
    );
    assert_eq!(whole.text.lines().nth(1), Some(line.as_str()));
    let named: Vec<i64> = whole.knowers.iter().map(|k| k.id).collect();
    assert_eq!(named, [knower], "each once");
}
