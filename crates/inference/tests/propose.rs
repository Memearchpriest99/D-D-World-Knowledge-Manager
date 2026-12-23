//! Proposal-producing calls: constrained decoding, one retry, a plain failure, and acceptance through the
//! engine's shared write path (ADR 0009, ADR 0020).
mod support;

use inference::{ProposeError, Scripted};
use serde::Deserialize;
use serde_json::json;
use support::{rtx, Rig};

/// A model-proposed Edge, as a later ticket's Proposal type would be.
#[derive(Debug, Deserialize, PartialEq)]
struct EdgeProposal {
    source: i64,
    target: i64,
    predicate: String,
}

fn schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "source": { "type": "integer" },
            "target": { "type": "integer" },
            "predicate": { "type": "string" }
        },
        "required": ["source", "target", "predicate"]
    })
}

fn request() -> inference::GenerateRequest {
    inference::GenerateRequest {
        kind: "proposal.predicate".into(),
        messages: vec![inference::Message::user("Propose a predicate.")],
        max_tokens: 64,
        json_schema: Some(schema()),
        temperature: None,
    }
}

struct World {
    path: std::path::PathBuf,
    a: i64,
    b: i64,
}

fn world(rig: &Rig) -> World {
    let path = rig.dir.path().join("Propose.world");
    world_engine::create_world(&path, "Propose").unwrap();
    let a = world_engine::create_node(&path, "King Aldric").unwrap().id;
    let b = world_engine::create_node(&path, "Khazan").unwrap().id;
    World { path, a, b }
}

/// The check a caller passes: the proposal must name Nodes that exist.
fn exists(world: &World) -> impl Fn(&EdgeProposal) -> Result<(), String> + '_ {
    |p: &EdgeProposal| {
        for id in [p.source, p.target] {
            world_engine::get_node(&world.path, id).map_err(|_| format!("unknown node {id}"))?;
        }
        Ok(())
    }
}

#[test]
fn malformed_output_is_retried_once_and_the_accepted_proposal_is_undoable() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Malformed);
    rig.fake.push_reply(Scripted::Reply(
        json!({ "source": w.a, "target": w.b, "predicate": "rules" }).to_string(),
    ));
    let before = world_engine::world_revision(&w.path).unwrap();

    let proposal: EdgeProposal = ai.propose(&request(), exists(&w)).unwrap();
    assert_eq!(proposal.predicate, "rules");
    // Proposing wrote nothing.
    assert_eq!(world_engine::world_revision(&w.path).unwrap(), before);

    // The DM accepts: the engine's ordinary command, so it is undoable.
    let edge = world_engine::create_edge(
        &w.path,
        proposal.source,
        proposal.target,
        &proposal.predicate,
        false,
    )
    .unwrap();
    assert_eq!(world_engine::edges_of_node(&w.path, w.a).unwrap().len(), 1);
    world_engine::undo(&w.path).unwrap();
    assert!(world_engine::edges_of_node(&w.path, w.a)
        .unwrap()
        .is_empty());
    assert!(world_engine::get_edge(&w.path, edge.id).is_err());
}

#[test]
fn a_proposal_naming_an_unknown_node_twice_fails_plainly_and_writes_nothing() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    let bad = json!({ "source": w.a, "target": 9999, "predicate": "rules" }).to_string();
    rig.fake.push_reply(Scripted::Reply(bad.clone()));
    rig.fake.push_reply(Scripted::Reply(bad));
    let before = world_engine::world_revision(&w.path).unwrap();

    let err = ai
        .propose::<EdgeProposal>(&request(), exists(&w))
        .unwrap_err();
    assert_eq!(err, ProposeError::CouldNotPropose);
    assert_eq!(err.to_string(), "Couldn't propose anything. Try again.");
    assert_eq!(world_engine::world_revision(&w.path).unwrap(), before);
    assert_eq!(
        rig.fake
            .calls()
            .iter()
            .filter(|c| c.as_str() == "generate:proposal.predicate")
            .count(),
        2
    );
}

#[test]
fn proposal_requests_are_sent_with_their_json_schema() {
    let rig = Rig::new(vec![rtx(7131)]);
    let w = world(&rig);
    let ai = rig.ai();
    ai.start();
    rig.fake.push_reply(Scripted::Reply(
        json!({ "source": w.a, "target": w.b, "predicate": "rules" }).to_string(),
    ));
    ai.propose::<EdgeProposal>(&request(), exists(&w)).unwrap();
    let sent = rig.fake.requests();
    let last = sent.last().unwrap();
    assert_eq!(last.kind, "proposal.predicate");
    assert_eq!(last.json_schema, Some(schema()));
}
