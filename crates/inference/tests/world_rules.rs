//! World Rules as pinned context (ADR 0027) over the fake backend: the onboarding turn and the model-assisted
//! session proposal both open with the pinned text, identical on every call, and the pinned budget follows the
//! tier in use (the tier file's figure, the smallest tier's when none is loaded).
mod support;

use inference::{pinned_rules, suggest_session_proposals, Scripted, Turn, SESSION_PROPOSAL_KIND};
use serde_json::json;
use support::{gpu, rtx, Rig};
use world_engine::{
    create_node, create_world, list_labels, parse_model_tiers, set_node_labels, set_node_text,
    update_node, NodeContent, TextField, WORLD_RULES_LABEL,
};

const HEADER: &str = "World Rules. These hold in this World";

/// A World with a World Rules Node and a Session Log that mentions two Nodes, so a session call has candidates.
fn world(rig: &Rig) -> (std::path::PathBuf, i64) {
    let path = rig.dir.path().join("rules.world");
    create_world(&path, "Eldermarch").unwrap();
    let rules_label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == WORLD_RULES_LABEL)
        .unwrap()
        .id;
    let rule = create_node(&path, "No spellcasting").unwrap().id;
    update_node(
        &path,
        rule,
        NodeContent {
            title: "No spellcasting".into(),
            hook: "Magic is not cast by anyone.".into(),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    set_node_labels(&path, rule, &[rules_label]).unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let session_label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Session Log")
        .unwrap()
        .id;
    let session = create_node(&path, "Session 1").unwrap().id;
    set_node_labels(&path, session, &[session_label]).unwrap();
    set_node_text(
        &path,
        session,
        TextField::Trait(0),
        &format!("@[Harasia](node:{a}) lost the war to @[The Sapphire Empire](node:{b})"),
        None,
    )
    .unwrap();
    (path, session)
}

#[test]
fn the_session_prompt_opens_with_the_pinned_rules_before_the_session_instructions() {
    let rig = Rig::new(vec![rtx(7131)]);
    let (path, session) = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Reply(
        json!({ "edges": [], "flips": [] }).to_string(),
    ));

    suggest_session_proposals(&ai, &path, session).unwrap();

    let request = rig
        .fake
        .requests()
        .into_iter()
        .find(|r| r.kind == SESSION_PROPOSAL_KIND)
        .expect("a session call");
    let system = &request.messages[0].content;
    assert!(system.starts_with(HEADER), "pinned rules first: {system}");
    assert!(system.contains("- [") && system.contains("No spellcasting"));
    assert!(system.contains("You help a Dungeon Master"));
}

#[test]
fn an_onboarding_turn_opens_with_the_pinned_rules_and_keeps_the_harness_after_them() {
    let rig = Rig::new(vec![rtx(7131)]);
    let (path, _) = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.set_reply(
        "onboarding.turn",
        &json!({ "reply": "Noted.", "proposals": [] }).to_string(),
    );
    let onboarding =
        inference::parse_onboarding(include_str!("../../../data/onboarding/modes.json"))
            .expect("onboarding data file");
    let rules = pinned_rules(&ai, &path, false).unwrap();
    let turn = Turn {
        mode: "conversational".into(),
        stage: 0,
        labels: vec!["City".into()],
        text: "Magic comes from the moons.".into(),
        rules: rules.clone(),
        ..Default::default()
    };

    onboarding.turn(&ai, &turn).unwrap();

    let request = rig.fake.requests().pop().unwrap();
    let system = &request.messages[0].content;
    assert!(rules.text.starts_with(HEADER));
    assert!(system.starts_with(&rules.text), "pinned text at the start");
    assert!(system.contains(onboarding.harness_prompt.trim()));
}

#[test]
fn the_pinned_budget_is_the_smallest_tiers_when_no_tier_is_loaded_and_the_loaded_tiers_otherwise() {
    let tiers = parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    let backend = &tiers.backends[0];
    let figure = |id: &str| {
        backend
            .tiers
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .pinned_rules_tokens as usize
    };
    // Not started: no tier is in use, so the smallest tier's figure applies.
    let idle = Rig::new(vec![rtx(7131)]);
    assert_eq!(idle.ai().pinned_rules_budget(), figure("small"));

    // Small tier loaded: a 4000 MiB card's half is enough for the Small footprint, not the Large one.
    let small = Rig::new(vec![gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        7899,
        4000,
        false,
    )]);
    let ai = small.ai();
    ai.start();
    assert_eq!(ai.status().tier.map(|t| t.id), Some("small".to_string()));
    assert_eq!(ai.pinned_rules_budget(), figure("small"));

    // Large tier loaded on a card with enough free memory for it.
    let large = Rig::new(vec![gpu(
        1,
        "NVIDIA GeForce RTX 5060 Laptop GPU",
        8192,
        7500,
        false,
    )]);
    let ai = large.ai();
    ai.start();
    assert_eq!(ai.status().tier.map(|t| t.id), Some("large".to_string()));
    assert_eq!(ai.pinned_rules_budget(), figure("large"));
    assert!(
        figure("large") >= figure("small"),
        "a larger class never gets less"
    );
}

#[test]
fn every_tier_budget_is_positive_and_fits_inside_its_context() {
    let tiers = parse_model_tiers(include_str!("../../../data/ai/model-tiers.json")).unwrap();
    for backend in &tiers.backends {
        for tier in &backend.tiers {
            assert!(tier.pinned_rules_tokens > 0, "{} has a budget", tier.id);
            assert!(
                tier.pinned_rules_tokens < tier.context_length,
                "{}: the pinned rules leave room for the reply and the rest",
                tier.id
            );
        }
    }
}
