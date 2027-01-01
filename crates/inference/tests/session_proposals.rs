//! Model-assisted Session Log Proposals (ticket 09) over the fake backend: the model's Predicates and flips
//! come back as suggestions tied to the mention-based candidates, constrained by the engine's schema, retried
//! once, never written; accepting one is the engine's ordinary, undoable command (ADR 0009, ADR 0020).
mod support;

use inference::{
    suggest_session_proposals, ProposeError, Scripted, SessionSuggestError, SESSION_PROPOSAL_KIND,
};
use serde_json::json;
use support::{gpu, rtx, Rig};
use world_engine::{
    create_edge, create_node, create_world, edges_of_node, get_edge, list_labels,
    session_ai_request, session_proposals, set_edges_time_state, set_node_known_by,
    set_node_labels, set_node_text, undo, world_revision, KnownByContent, KnownByLevel,
    KnownByScope, TextField, TimeState,
};

struct World {
    path: std::path::PathBuf,
    a: i64,
    b: i64,
    session: i64,
    rules: i64,
}

/// Harasia and the Sapphire Empire are mentioned together; Harasia rules Kazan.
fn world(rig: &Rig) -> World {
    let path = rig.dir.path().join("Session.world");
    create_world(&path, "Eldermarch").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let c = create_node(&path, "Kazan").unwrap().id;
    let session = create_node(&path, "Session 1").unwrap().id;
    let label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Session Log")
        .unwrap()
        .id;
    set_node_labels(&path, session, &[label]).unwrap();
    let rules = create_edge(&path, a, c, "rules", false).unwrap().id;
    set_node_text(
        &path,
        session,
        TextField::Trait(0),
        &format!("@[Harasia](node:{a}) lost the war to @[The Sapphire Empire](node:{b})"),
        None,
    )
    .unwrap();
    World {
        path,
        a,
        b,
        session,
        rules,
    }
}

fn answer(w: &World, target: i64) -> String {
    json!({
        "edges": [{ "source": w.b, "target": target, "predicate": "conquered" }],
        "flips": [{ "edge": w.rules }]
    })
    .to_string()
}

#[test]
fn with_ai_the_model_suggests_a_predicate_and_a_flip_and_accepting_them_is_undoable() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Reply(answer(&w, w.a)));
    let before = world_revision(&w.path).unwrap();
    let candidates = session_proposals(&w.path, w.session).unwrap();

    let s = suggest_session_proposals(&ai, &w.path, w.session).unwrap();

    // Asking wrote nothing, and the mention-based candidates are unchanged.
    assert_eq!(world_revision(&w.path).unwrap(), before);
    assert_eq!(session_proposals(&w.path, w.session).unwrap(), candidates);
    assert_eq!(s.predicates.len(), 1);
    let p = &s.predicates[0];
    assert_eq!(
        (p.source_id, p.target_id, p.predicate.as_str()),
        (w.b, w.a, "conquered")
    );
    assert_eq!(
        p.fingerprints,
        vec![candidates.new_edges[0].fingerprint.clone()]
    );
    assert_eq!(s.flips.len(), 1);
    assert_eq!(s.flips[0].edge_id, w.rules);

    // The DM accepts both: ordinary Edge commands on the shared write path.
    let edge = create_edge(&w.path, p.source_id, p.target_id, &p.predicate, false).unwrap();
    set_edges_time_state(&w.path, &[s.flips[0].edge_id], TimeState::Past).unwrap();
    assert_eq!(
        get_edge(&w.path, w.rules).unwrap().time_state,
        TimeState::Past
    );

    undo(&w.path).unwrap();
    assert_eq!(
        get_edge(&w.path, w.rules).unwrap().time_state,
        TimeState::Current
    );
    undo(&w.path).unwrap();
    assert!(get_edge(&w.path, edge.id).is_err());
    assert!(edges_of_node(&w.path, w.b)
        .unwrap()
        .iter()
        .all(|e| e.edge.predicate != "conquered"));
}

#[test]
fn the_request_carries_the_engine_schema_built_from_the_candidates() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Reply(answer(&w, w.a)));

    suggest_session_proposals(&ai, &w.path, w.session).unwrap();

    let sent = rig.fake.requests();
    let last = sent.last().unwrap();
    assert_eq!(last.kind, SESSION_PROPOSAL_KIND);
    let expected = session_ai_request(&w.path, w.session).unwrap().unwrap();
    assert_eq!(last.json_schema.as_ref(), Some(&expected.schema));
}

#[test]
fn malformed_output_is_retried_once() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Malformed);
    rig.fake.push_reply(Scripted::Reply(answer(&w, w.a)));

    let s = suggest_session_proposals(&ai, &w.path, w.session).unwrap();
    assert_eq!(s.predicates[0].predicate, "conquered");
}

#[test]
fn an_unknown_node_id_twice_fails_plainly_and_writes_nothing() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Reply(answer(&w, 9999)));
    rig.fake.push_reply(Scripted::Reply(answer(&w, 9999)));
    let before = world_revision(&w.path).unwrap();

    let err = suggest_session_proposals(&ai, &w.path, w.session).unwrap_err();

    assert_eq!(
        err,
        SessionSuggestError::Propose(ProposeError::CouldNotPropose)
    );
    assert_eq!(err.to_string(), "Couldn't propose anything. Try again.");
    assert_eq!(world_revision(&w.path).unwrap(), before);
    let calls = rig.fake.calls();
    let asked = format!("generate:{SESSION_PROPOSAL_KIND}");
    assert_eq!(calls.iter().filter(|c| **c == asked).count(), 2);
}

#[test]
fn without_ai_nothing_is_asked_and_the_candidates_stay_as_they_were() {
    // A GPU too small for any tier: AI is unavailable.
    let rig = Rig::new(vec![gpu(0, "Intel(R) UHD Graphics", 4096, 1800, true)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    let candidates = session_proposals(&w.path, w.session).unwrap();

    let err = suggest_session_proposals(&ai, &w.path, w.session).unwrap_err();

    assert!(matches!(
        err,
        SessionSuggestError::Propose(ProposeError::Unavailable(_))
    ));
    assert_eq!(session_proposals(&w.path, w.session).unwrap(), candidates);
    assert!(rig
        .fake
        .requests()
        .iter()
        .all(|r| r.kind != SESSION_PROPOSAL_KIND));
}

#[test]
fn a_session_log_with_no_candidates_does_not_call_the_model() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    set_node_text(
        &w.path,
        w.session,
        TextField::Trait(0),
        "A quiet night.",
        None,
    )
    .unwrap();

    let s = suggest_session_proposals(&ai, &w.path, w.session).unwrap();

    assert!(s.predicates.is_empty() && s.flips.is_empty());
    assert!(rig
        .fake
        .requests()
        .iter()
        .all(|r| r.kind != SESSION_PROPOSAL_KIND));
}

#[test]
fn the_fake_with_nothing_scripted_answers_within_the_schema() {
    // The e2e build relies on this: the fake has no canned reply for proposals, so it answers with the first
    // choice the schema allows.
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();

    let s = suggest_session_proposals(&ai, &w.path, w.session).unwrap();

    assert_eq!(s.predicates.len(), 1);
    assert_eq!(
        (s.predicates[0].source_id, s.predicates[0].target_id),
        (w.a, w.b)
    );
    assert!(!s.predicates[0].predicate.trim().is_empty());
    assert_eq!(s.flips.len(), 1);
    assert_eq!(s.flips[0].edge_id, w.rules);
}

#[test]
fn an_audience_the_model_names_from_the_notes_comes_back_as_a_suggestion() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Reply(
        json!({
            "edges": [{ "source": w.b, "target": w.a, "predicate": "conquered", "audience": "Harasia" }],
            "flips": []
        })
        .to_string(),
    ));

    let s = suggest_session_proposals(&ai, &w.path, w.session).unwrap();

    let named = s.predicates[0].named_known_by.as_ref().unwrap();
    assert_eq!(named.from.level, KnownByLevel::Public);
    assert_eq!(named.known_by.level, KnownByLevel::LittleKnown);
    let knowers: Vec<i64> = named.known_by.knowers.iter().map(|k| k.id).collect();
    assert_eq!(knowers, [w.a]);
    assert_eq!(named.new_knower, None);
}

/// The whole call, system message and pinned World Rules included (ADR 0034, amendment of 2026-12-30): a level leaves
/// nothing out and adds nothing.
#[test]
fn the_model_is_sent_the_same_messages_whatever_the_levels() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let rule = create_node(&w.path, "No spellcasting").unwrap().id;
    let labels = list_labels(&w.path).unwrap();
    let rules = labels.iter().find(|l| l.name == "World Rules").unwrap().id;
    set_node_labels(&w.path, rule, &[rules]).unwrap();
    let knower = create_node(&w.path, "Zorvath Kreel").unwrap().id;
    let ai = rig.ai();
    ai.start();
    rig.fake
        .set_reply(SESSION_PROPOSAL_KIND, r#"{"edges":[],"flips":[]}"#);
    let sent = |scope, being_hidden, knower_ids: &[i64]| {
        for node in [w.a, w.b, w.session, rule] {
            let known_by = KnownByContent {
                scope,
                being_hidden,
                knower_ids: knower_ids.to_vec(),
            };
            set_node_known_by(&w.path, node, known_by).unwrap();
        }
        suggest_session_proposals(&ai, &w.path, w.session).unwrap();
        let requests = rig.fake.requests();
        let last = requests.last().unwrap();
        assert_eq!(last.kind, SESSION_PROPOSAL_KIND);
        let texts: Vec<String> = last.messages.iter().map(|m| m.content.clone()).collect();
        texts.join("\n")
    };

    let public = sent(KnownByScope::Everyone, false, &[]);

    for part in ["No spellcasting", "Harasia", "The Sapphire Empire"] {
        assert!(public.contains(part), "{part:?} is missing: {public}");
    }
    assert_eq!(sent(KnownByScope::Some, false, &[knower]), public);
    assert_eq!(sent(KnownByScope::Some, true, &[knower]), public);
    assert_eq!(sent(KnownByScope::Nobody, false, &[]), public);
}
