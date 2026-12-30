//! Model-assisted Session Log Proposals (Phase 3 ticket 09, ADR 0009): what the engine asks the model, the
//! JSON schema that constrains its answer, the check that rejects unknown Nodes and Edges, and how its choices
//! map onto the mention-based candidates. The model itself is the inference crate's; these tests feed the
//! engine replies directly.

use std::path::{Path, PathBuf};

use serde_json::json;
use tempfile::{tempdir, TempDir};
use world_engine::{
    accept_session_edge, create_edge, create_node, create_world, edge_audiences_of_node, get_edge,
    get_node, list_labels, list_stubs, session_ai_request, session_proposals, set_node_known_by,
    set_node_labels, set_node_text, undo, world_revision, AiSessionReply, KnownByContent,
    KnownByLevel, KnownByScope, TextField,
};

struct World {
    _dir: TempDir,
    path: PathBuf,
    a: i64,
    b: i64,
    c: i64,
    session: i64,
}

fn label_id(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap()
        .id
}

fn mention(id: i64, title: &str) -> String {
    format!("@[{title}](node:{id})")
}

/// Harasia and the Sapphire Empire are mentioned together; Harasia already rules Kazan.
fn world() -> (World, i64) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let c = create_node(&path, "Kazan").unwrap().id;
    let session = create_node(&path, "Session 1").unwrap().id;
    set_node_labels(&path, session, &[label_id(&path, "Session Log")]).unwrap();
    let rules = create_edge(&path, a, c, "rules", false).unwrap().id;
    set_node_text(
        &path,
        session,
        TextField::Trait(0),
        &format!(
            "{} lost the war to {}",
            mention(a, "Harasia"),
            mention(b, "The Sapphire Empire")
        ),
        None,
    )
    .unwrap();
    (
        World {
            _dir: dir,
            path,
            a,
            b,
            c,
            session,
        },
        rules,
    )
}

fn reply(value: serde_json::Value) -> AiSessionReply {
    serde_json::from_value(value).unwrap()
}

#[test]
fn the_request_shows_the_model_the_bullets_and_candidates_and_writes_nothing() {
    let (w, rules) = world();
    let before = world_revision(&w.path).unwrap();

    let request = session_ai_request(&w.path, w.session).unwrap().unwrap();

    assert_eq!(world_revision(&w.path).unwrap(), before);
    assert_eq!(
        request.proposals,
        session_proposals(&w.path, w.session).unwrap()
    );
    assert!(request
        .prompt
        .contains("Harasia lost the war to The Sapphire Empire"));
    assert!(
        !request.prompt.contains("node:"),
        "mention tokens are shown as titles"
    );
    assert!(request.prompt.contains(&format!("edge {rules}")));
}

#[test]
fn the_schema_allows_only_candidate_pairs_in_either_direction_and_candidate_edges() {
    let (w, rules) = world();
    let request = session_ai_request(&w.path, w.session).unwrap().unwrap();
    let schema = &request.schema;

    let pairs: Vec<(i64, i64)> = schema["properties"]["edges"]["items"]["anyOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            (
                o["properties"]["source"]["const"].as_i64().unwrap(),
                o["properties"]["target"]["const"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(pairs, vec![(w.a, w.b), (w.b, w.a)]);
    assert_eq!(
        schema["properties"]["flips"]["items"]["properties"]["edge"]["enum"],
        json!([rules])
    );
    assert_eq!(schema["required"], json!(["edges", "flips"]));
}

#[test]
fn a_session_log_with_no_candidates_asks_the_model_nothing() {
    let (w, _) = world();
    set_node_text(
        &w.path,
        w.session,
        TextField::Trait(0),
        "A quiet night.",
        None,
    )
    .unwrap();

    assert!(session_ai_request(&w.path, w.session).unwrap().is_none());
}

#[test]
fn a_reply_naming_an_unknown_node_or_edge_or_a_pair_that_is_not_a_candidate_is_rejected() {
    let (w, rules) = world();
    let request = session_ai_request(&w.path, w.session).unwrap().unwrap();

    let unknown_node = reply(json!({
        "edges": [{ "source": w.a, "target": 9999, "predicate": "rules" }],
        "flips": []
    }));
    let not_a_candidate = reply(json!({
        "edges": [{ "source": w.a, "target": w.c, "predicate": "rules" }],
        "flips": []
    }));
    let unknown_edge = reply(json!({ "edges": [], "flips": [{ "edge": 9999 }] }));
    let blank_predicate = reply(json!({
        "edges": [{ "source": w.a, "target": w.b, "predicate": "  " }],
        "flips": []
    }));
    for bad in [unknown_node, not_a_candidate, unknown_edge, blank_predicate] {
        assert!(request.check(&bad).is_err(), "{bad:?} should be rejected");
    }

    let good = reply(json!({
        "edges": [{ "source": w.b, "target": w.a, "predicate": "conquered" }],
        "flips": [{ "edge": rules }]
    }));
    assert_eq!(request.check(&good), Ok(()));
}

#[test]
fn suggestions_carry_the_model_direction_and_predicate_and_the_candidate_fingerprints() {
    let (w, rules) = world();
    let request = session_ai_request(&w.path, w.session).unwrap().unwrap();
    let new_fp = request.proposals.new_edges[0].fingerprint.clone();
    let end_fps = request
        .proposals
        .end_edge_groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .find(|r| r.edge_id == rules)
        .unwrap()
        .fingerprints
        .clone();

    let s = request
        .suggestions(
            &w.path,
            &reply(json!({
                "edges": [
                    { "source": w.b, "target": w.a, "predicate": " conquered " },
                    { "source": w.a, "target": w.b, "predicate": "a second opinion" }
                ],
                "flips": [{ "edge": rules }, { "edge": rules }]
            })),
        )
        .unwrap();

    assert_eq!(s.session_node_id, w.session);
    assert_eq!(s.predicates.len(), 1, "one suggestion per pair");
    let p = &s.predicates[0];
    assert_eq!((p.source_id, p.target_id), (w.b, w.a));
    assert_eq!(p.source_title, "The Sapphire Empire");
    assert_eq!(p.target_title, "Harasia");
    assert_eq!(p.predicate, "conquered");
    assert_eq!(p.fingerprints, vec![new_fp]);
    assert_eq!(s.flips.len(), 1);
    assert_eq!(s.flips[0].edge_id, rules);
    assert_eq!(s.flips[0].fingerprints, end_fps);
}

/// The same bullet, now also saying who knows it; `Ashen Cult` is not a Node yet. The audience sentence sits in
/// the bullet that mentions the pair, because only mention bullets are the notes the model sees.
fn world_with_audience_bullet() -> World {
    let (w, _) = world();
    set_node_text(
        &w.path,
        w.session,
        TextField::Trait(0),
        &format!(
            "{} lost the war to {}. Only the Ashen Cult knows this.",
            mention(w.a, "Harasia"),
            mention(w.b, "The Sapphire Empire")
        ),
        None,
    )
    .unwrap();
    w
}

#[test]
fn an_audience_the_notes_do_not_name_is_rejected() {
    let (w, _) = world();
    let request = session_ai_request(&w.path, w.session).unwrap().unwrap();

    let guessed = reply(json!({
        "edges": [{ "source": w.b, "target": w.a, "predicate": "conquered", "audience": "Ashen Cult" }],
        "flips": []
    }));
    assert!(request.check(&guessed).is_err());
}

#[test]
fn an_explicit_audience_is_suggested_and_an_absent_one_is_not() {
    let w = world_with_audience_bullet();
    let request = session_ai_request(&w.path, w.session).unwrap().unwrap();

    let named = request.suggestions(&w.path, &reply(json!({
        "edges": [{ "source": w.b, "target": w.a, "predicate": "conquered", "audience": "Ashen Cult" }],
        "flips": []
    }))).unwrap();
    let shown = named.predicates[0].named_known_by.as_ref().unwrap();
    assert_eq!(shown.new_knower.as_deref(), Some("Ashen Cult"));
    assert_eq!(request.check(&reply(json!({
        "edges": [{ "source": w.b, "target": w.a, "predicate": "conquered", "audience": "Ashen Cult" }],
        "flips": []
    }))), Ok(()));

    let silent = request.suggestions(&w.path, &reply(json!({
        "edges": [{ "source": w.b, "target": w.a, "predicate": "conquered", "audience": null }],
        "flips": []
    }))).unwrap();
    assert_eq!(silent.predicates[0].named_known_by, None);
    let omitted = request
        .suggestions(
            &w.path,
            &reply(json!({
                "edges": [{ "source": w.b, "target": w.a, "predicate": "conquered" }],
                "flips": []
            })),
        )
        .unwrap();
    assert_eq!(omitted.predicates[0].named_known_by, None);
}

#[test]
fn accepting_with_an_audience_makes_the_edge_known_by_that_node() {
    let (w, _) = world();
    let nodes_before = list_stubs(&w.path).unwrap().len();

    let edge = accept_session_edge(&w.path, w.b, w.a, "conquered", Some("harasia")).unwrap();

    let known = edge_audiences_of_node(&w.path, w.a).unwrap();
    let mine = known.iter().find(|e| e.edge_id == edge.id).unwrap();
    assert_eq!(mine.audiences.len(), 1);
    assert_eq!(
        mine.audiences[0].id, w.a,
        "the existing Node is named, not copied"
    );
    assert_eq!(list_stubs(&w.path).unwrap().len(), nodes_before);
}

#[test]
fn accepting_with_an_unknown_audience_creates_a_stub_for_it() {
    let w = world_with_audience_bullet();

    let edge = accept_session_edge(&w.path, w.b, w.a, "conquered", Some("Ashen Cult")).unwrap();

    let stubs = list_stubs(&w.path).unwrap();
    let cult = stubs.iter().find(|n| n.title == "Ashen Cult").unwrap();
    let known = edge_audiences_of_node(&w.path, w.a).unwrap();
    let mine = known.iter().find(|e| e.edge_id == edge.id).unwrap();
    assert_eq!(
        mine.audiences.iter().map(|n| n.id).collect::<Vec<_>>(),
        vec![cult.id]
    );
    assert!(get_node(&w.path, cult.id).unwrap().stub);
}

#[test]
fn accepting_without_an_audience_is_a_plain_edge_and_one_undo_removes_the_edge_with_its_stub() {
    let w = world_with_audience_bullet();

    let plain = accept_session_edge(&w.path, w.b, w.a, "conquered", None).unwrap();
    let blank = accept_session_edge(&w.path, w.b, w.a, "shattered", Some("   ")).unwrap();
    assert!(edge_audiences_of_node(&w.path, w.a)
        .unwrap()
        .iter()
        .all(|e| e.edge_id != plain.id && e.edge_id != blank.id));

    let with_stub = accept_session_edge(&w.path, w.b, w.a, "hid", Some("Ashen Cult")).unwrap();
    undo(&w.path).unwrap();
    assert!(get_edge(&w.path, with_stub.id).is_err());
    assert!(list_stubs(&w.path)
        .unwrap()
        .iter()
        .all(|n| n.title != "Ashen Cult"));
    assert!(get_edge(&w.path, blank.id).is_ok());
}

/// The older call has no way to say who knows the Edge but a title, so without one it takes the start the review would show
/// (ADR 0034, known-by ticket 09). It is never public because nobody was named.
#[test]
fn accepting_by_title_without_an_audience_takes_the_start_of_the_pair() {
    let (w, _) = world();
    let limited = |scope, being_hidden, knower_ids: &[i64]| KnownByContent {
        scope,
        being_hidden,
        knower_ids: knower_ids.to_vec(),
    };
    for (known, level) in [
        (
            limited(KnownByScope::Nobody, false, &[]),
            KnownByLevel::Unknown,
        ),
        (
            limited(KnownByScope::Some, true, &[w.c]),
            KnownByLevel::Secret,
        ),
    ] {
        set_node_known_by(&w.path, w.a, known.clone()).unwrap();
        for audience in [None, Some("   ")] {
            let edge = accept_session_edge(&w.path, w.b, w.a, "conquered", audience).unwrap();
            assert_eq!(edge.level, Some(level));
            let listed = edge_audiences_of_node(&w.path, w.a).unwrap();
            let mine = listed.iter().find(|e| e.edge_id == edge.id).unwrap();
            let ids: Vec<i64> = mine.audiences.iter().map(|n| n.id).collect();
            assert_eq!(ids, known.knower_ids);
        }
    }

    // A title is who knows it, as before.
    let edge = accept_session_edge(&w.path, w.b, w.a, "conquered", Some("Kazan")).unwrap();
    assert_eq!(edge.level, Some(KnownByLevel::LittleKnown));
}
