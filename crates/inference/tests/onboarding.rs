//! The onboarding harness (ADR 0014) over the fake backend: modes and stages come from the data file, each
//! turn sends the model only the system prompt, the stage, the accepted-content summary and the last few
//! messages, and everything the model proposes comes back as Proposals that write nothing (ADR 0009).
mod support;

use inference::{
    parse_onboarding, AiState, Message, Onboarding, OnboardingError, ProposeError, Redo, Scripted,
    Turn,
};
use serde_json::json;
use support::{rtx, Rig};
use world_engine::{GraphSummary, NodeProposal};

fn data() -> Onboarding {
    parse_onboarding(include_str!("../../../data/onboarding/modes.json"))
        .expect("onboarding data file")
}

fn turn(text: &str) -> Turn {
    Turn {
        mode: "conversational".into(),
        stage: 0,
        summary: GraphSummary::default(),
        known_titles: vec![],
        labels: vec!["City".into(), "Person".into()],
        history: vec![],
        text: text.into(),
    }
}

fn proposals_reply(proposals: serde_json::Value) -> String {
    json!({ "reply": "Who rules Harasia?", "proposals": proposals }).to_string()
}

fn harasia() -> serde_json::Value {
    json!({
        "title": "Harasia",
        "label": "City",
        "hook": "A port city of glass towers.",
        "traits": ["Ruled by a merchant council"],
        "links": []
    })
}

#[test]
fn the_data_file_has_a_conversational_mode_with_one_open_ended_stage() {
    let onboarding = data();
    let mode = onboarding
        .mode("conversational")
        .expect("conversational mode");
    assert_eq!(mode.name, "Conversational");
    assert_eq!(mode.stages.len(), 1);
    assert!(!mode.stages[0].opener.is_empty());
    assert_eq!(onboarding.stage_after("conversational", 0), None);
}

#[test]
fn a_data_file_with_a_mode_without_stages_or_a_duplicate_mode_is_refused() {
    let base = json!({
        "schemaVersion": 1, "recentMessages": 4, "harnessPrompt": "h", "redoPrompt": "r",
        "modes": [{ "id": "a", "name": "A", "description": "d", "systemPrompt": "s",
                    "stages": [{ "id": "s1", "name": "One", "guidance": "g", "opener": "o" }] }]
    });
    assert!(parse_onboarding(&base.to_string()).is_ok());
    let mut no_stages = base.clone();
    no_stages["modes"][0]["stages"] = json!([]);
    assert!(parse_onboarding(&no_stages.to_string()).is_err());
    let mut duplicate = base.clone();
    let mode = duplicate["modes"][0].clone();
    duplicate["modes"].as_array_mut().unwrap().push(mode);
    assert!(parse_onboarding(&duplicate.to_string()).is_err());
    let mut no_modes = base;
    no_modes["modes"] = json!([]);
    assert!(parse_onboarding(&no_modes.to_string()).is_err());
}

#[test]
fn a_turn_returns_the_reply_and_proposals_and_writes_nothing() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake
        .set_reply("onboarding.turn", &proposals_reply(json!([harasia()])));
    let path = rig.dir.path().join("New.world");
    world_engine::create_world(&path, "New").unwrap();

    let reply = data()
        .turn(&ai, &turn("My world has a port city called Harasia."))
        .unwrap();

    assert_eq!(reply.reply, "Who rules Harasia?");
    assert_eq!(reply.proposals.len(), 1);
    assert_eq!(reply.proposals[0].title, "Harasia");
    assert_eq!(reply.proposals[0].label.as_deref(), Some("City"));
    assert!(world_engine::list_nodes(&path).unwrap().is_empty());
    assert_eq!(world_engine::world_revision(&path).unwrap(), 0);
    let request = rig.fake.requests().pop().unwrap();
    assert!(
        request.json_schema.is_some(),
        "turns use constrained decoding"
    );
}

#[test]
fn the_model_sees_the_accepted_summary_and_only_the_last_few_messages() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake
        .set_reply("onboarding.turn", &proposals_reply(json!([])));
    let path = rig.dir.path().join("New.world");
    world_engine::create_world(&path, "New").unwrap();
    world_engine::create_node(&path, "The Sapphire Empire").unwrap();
    let mut history = vec![Message::user("FIRST-MESSAGE-OUT-OF-WINDOW")];
    for i in 0..20 {
        history.push(Message::user(format!("message {i}")));
    }
    let t = Turn {
        summary: world_engine::graph_summary(&path, None).unwrap(),
        history,
        ..turn("NEWEST")
    };

    data().turn(&ai, &t).unwrap();

    let request = rig.fake.requests().pop().unwrap();
    let sent: String = request
        .messages
        .iter()
        .map(|m| m.content.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        sent.contains("The Sapphire Empire"),
        "accepted content reaches the model"
    );
    assert!(sent.contains("NEWEST"));
    assert!(sent.contains("message 19"));
    assert!(
        !sent.contains("FIRST-MESSAGE-OUT-OF-WINDOW"),
        "old messages stay out"
    );
    assert!(request.messages.len() <= 1 + 6 + 1);
}

#[test]
fn a_link_to_a_node_the_world_does_not_have_is_retried_once_then_refused() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    let mut bad = harasia();
    bad["links"] = json!([{ "predicate": "located in", "target": "Nowhere", "containment": true }]);
    rig.fake
        .push_reply(Scripted::Reply(proposals_reply(json!([bad.clone()]))));
    rig.fake
        .push_reply(Scripted::Reply(proposals_reply(json!([bad]))));

    let err = data().turn(&ai, &turn("Harasia.")).unwrap_err();

    assert_eq!(err, OnboardingError::Propose(ProposeError::CouldNotPropose));
    assert_eq!(err.to_string(), "Couldn't propose anything. Try again.");
}

#[test]
fn links_may_name_accepted_nodes_or_another_proposal_in_the_same_reply() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    let mut harbour = harasia();
    harbour["title"] = json!("The Glass Harbour");
    harbour["links"] = json!([
        { "predicate": "located in", "target": "harasia", "containment": true },
        { "predicate": "trades with", "target": "The Sapphire Empire", "containment": false }
    ]);
    rig.fake.push_reply(Scripted::Malformed);
    rig.fake.push_reply(Scripted::Reply(proposals_reply(json!([
        harasia(),
        harbour
    ]))));
    let t = Turn {
        known_titles: vec!["The Sapphire Empire".into()],
        ..turn("Harasia has a harbour.")
    };

    let reply = data().turn(&ai, &t).unwrap();

    assert_eq!(reply.proposals.len(), 2);
}

#[test]
fn sending_a_proposal_back_with_a_note_redoes_just_that_item() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    rig.fake.set_reply(
        "onboarding.redo",
        &json!({ "title": "The Merchant Council", "label": "Faction", "hook": "Rules Harasia.",
                 "traits": [], "links": [] })
        .to_string(),
    );
    let original: NodeProposal = serde_json::from_value(harasia()).unwrap();

    let redone = data()
        .redo(
            &ai,
            &Redo {
                mode: "conversational".into(),
                stage: 0,
                summary: GraphSummary::default(),
                known_titles: vec![],
                labels: vec!["Faction".into()],
                proposal: original,
                note: "make this a Faction".into(),
            },
        )
        .unwrap();

    assert_eq!(redone.title, "The Merchant Council");
    assert_eq!(redone.label.as_deref(), Some("Faction"));
    let request = rig.fake.requests().pop().unwrap();
    assert_eq!(request.kind, "onboarding.redo");
    let sent: String = request.messages.iter().map(|m| m.content.clone()).collect();
    assert!(sent.contains("make this a Faction"));
}

#[test]
fn an_unknown_mode_or_stage_is_refused_before_the_model_is_asked() {
    let rig = Rig::new(vec![rtx(7131)]);
    let ai = rig.ai();
    ai.start();
    let unknown_mode = Turn {
        mode: "sideways".into(),
        ..turn("hi")
    };
    assert_eq!(
        data().turn(&ai, &unknown_mode).unwrap_err(),
        OnboardingError::UnknownMode("sideways".into())
    );
    let unknown_stage = Turn {
        stage: 3,
        ..turn("hi")
    };
    assert!(matches!(
        data().turn(&ai, &unknown_stage).unwrap_err(),
        OnboardingError::UnknownStage { .. }
    ));
    assert!(rig.fake.requests().iter().all(|r| r.kind == "self-test"));
}

#[test]
fn without_ai_a_turn_reports_ai_unavailable() {
    let rig = Rig::new(vec![]);
    let ai = rig.ai();
    ai.start();
    assert_eq!(ai.status().state, AiState::Unavailable);

    let err = data().turn(&ai, &turn("hi")).unwrap_err();

    assert!(matches!(
        err,
        OnboardingError::Propose(ProposeError::Unavailable(_))
    ));
}
