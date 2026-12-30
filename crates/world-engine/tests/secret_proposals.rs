//! Session Log suggestions and Nodes that not everyone knows (ADR 0034, secrets-and-knowers ticket 07, known-by ticket 06).
//! A suggested Edge that touches such a Node is never made public by accident, and the Historical Event of such a log gets
//! the log's Known by when the DM says so. What the model is sent is in `secret_leaks.rs`; accepting an Audience by its title is in `session_ai.rs`.
mod support;

use support::links::{
    cards, everyone, hidden_by, listed, nobody, node_known_by, only, secret, sent_back, Cards,
};
use support::{assert_sound, content, stored_node_knowers, stored_node_known_by};
use world_engine::{
    accept_session_edge_known_by, clear_undo_history, create_historical_event, create_label,
    create_node, get_node, history_labels, list_labels, redo, set_node_known_by, set_node_labels,
    undo, update_node, Certainty, EngineError, KnownByContent, NodeContent, TimeState,
    HISTORICAL_EVENT_LABEL, SESSION_LOG_LABEL,
};

fn set_labels(w: &Cards, node: i64, names: &[&str]) {
    let labels = list_labels(&w.path).unwrap();
    let ids: Vec<i64> = names
        .iter()
        .map(|name| labels.iter().find(|l| l.name == *name).unwrap().id)
        .collect();
    set_node_labels(&w.path, node, &ids).unwrap();
}

/// The Boar Guard is known by Silas, who hides it. The other Nodes are public, and the Undo history is empty.
fn world() -> Cards {
    let w = cards();
    set_node_known_by(&w.path, w.guard, hidden_by(&[w.silas])).unwrap();
    clear_undo_history(&w.path);
    w
}

/// Undoes and redoes the one step made since `before`, twice over. The step is called `name`.
#[track_caller]
fn assert_one_step(w: &Cards, before: &[(String, Vec<String>)], name: &str) {
    let after = content(&w.path);
    assert_ne!(after, before, "the write changed nothing");
    for _ in 0..2 {
        let labels = history_labels(&w.path).unwrap();
        assert_eq!(labels.undo_label.as_deref(), Some(name));
        undo(&w.path).unwrap();
        assert_eq!(content(&w.path), before, "undo of {name}");
        assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
        redo(&w.path).unwrap();
        assert_eq!(content(&w.path), after, "redo of {name}");
        assert_sound(&w.path);
    }
}

// ---- a suggested Edge --------------------------------------------------------------------------

#[test]
fn an_accepted_edge_to_a_secret_node_is_an_ordinary_edge_known_by_exactly_the_chosen_nodes() {
    let w = world();
    for (source, target) in [(w.duke, w.guard), (w.guard, w.duke)] {
        // Not the Secret Node's own list: the DM changed it, and named one Node twice.
        let chosen = [w.ysra, w.mill, w.ysra];
        let edge = accept_session_edge_known_by(&w.path, source, target, " funds ", &chosen, false)
            .unwrap();

        assert_eq!((edge.source, edge.target), (source, target));
        assert_eq!(edge.predicate, "funds");
        assert!(!edge.secret, "never a secret link");
        assert!(!edge.containment);
        assert_eq!(edge.time_state, TimeState::Current);
        assert_eq!(edge.certainty, Certainty::Canon);
        assert_eq!(listed(&w.path, edge.id), Some(vec![w.ysra, w.mill]));
    }
    assert_eq!(stored_node_knowers(&w.path, w.guard), [w.silas]);
}

#[test]
fn everyone_makes_the_edge_public_only_when_no_node_is_chosen() {
    let w = world();
    let accept = |predicate: &str, ids: &[i64]| {
        accept_session_edge_known_by(&w.path, w.duke, w.guard, predicate, ids, true)
            .unwrap()
            .id
    };
    assert_eq!(listed(&w.path, accept("funds", &[])), None);
    // Both at once is a mistake of the caller. The narrower answer is the safe one.
    let named = accept("fears", &[w.ysra]);
    assert_eq!(listed(&w.path, named), Some(vec![w.ysra]));
}

#[test]
fn an_edge_that_touches_a_node_not_everyone_knows_is_refused_with_nobody_chosen() {
    let w = world();
    for sent in [only(&[w.silas]), hidden_by(&[w.silas]), nobody()] {
        for node in [w.guard, w.mill] {
            set_node_known_by(&w.path, node, sent.clone()).unwrap();
        }
        clear_undo_history(&w.path);
        let before = content(&w.path);

        // The refusal carries that end, and the source when it is so of both.
        for (source, target, named) in [
            (w.duke, w.guard, w.guard),
            (w.guard, w.duke, w.guard),
            (w.mill, w.guard, w.mill),
        ] {
            let refused =
                accept_session_edge_known_by(&w.path, source, target, "funds", &[], false)
                    .expect_err("the Edge would be public by accident");
            assert!(
                matches!(refused, EngineError::AudienceNeeded(id) if id == named),
                "{refused:?}"
            );
            assert_eq!(
                refused.to_string(),
                format!("Node {named} is not known to everyone, so this Edge would be public by accident. Pick who knows it, or tick Known by everyone. Nothing was saved.")
            );
        }
        assert_eq!(content(&w.path), before);
        assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
    }
}

#[test]
fn between_public_nodes_nobody_chosen_is_a_plain_edge() {
    let w = world();
    // Hidden until now: only who knows it today counts, and a Label named Secret says nothing.
    set_node_known_by(&w.path, w.guard, everyone()).unwrap();
    create_label(&w.path, "Secret").unwrap();
    set_labels(&w, w.guard, &["Secret"]);
    for target in [w.mill, w.guard] {
        let edge =
            accept_session_edge_known_by(&w.path, w.duke, target, "funds", &[], false).unwrap();
        assert_eq!(listed(&w.path, edge.id), None);
    }
}

#[test]
fn an_edge_that_cannot_be_made_is_refused_as_before_and_nothing_is_saved() {
    let w = world();
    let before = content(&w.path);
    let refused = |source: i64, target: i64, predicate: &str, ids: &[i64]| {
        accept_session_edge_known_by(&w.path, source, target, predicate, ids, false)
            .unwrap_err()
            .kind()
    };
    assert_eq!(
        refused(w.duke, w.guard, "funds", &[w.silas, 9999]),
        "NodeNotFound"
    );
    assert_eq!(refused(w.duke, 9999, "funds", &[w.silas]), "NodeNotFound");
    assert_eq!(
        refused(w.duke, w.guard, "  ", &[w.silas]),
        "InvalidPredicate"
    );
    assert_eq!(refused(w.guard, w.guard, "funds", &[w.silas]), "SelfLoop");
    assert_eq!(content(&w.path), before);
}

#[test]
fn an_accepted_edge_and_its_audiences_are_one_undo_step() {
    let w = world();
    let before = content(&w.path);
    let chosen = [w.silas, w.ysra];
    accept_session_edge_known_by(&w.path, w.duke, w.guard, "funds", &chosen, false).unwrap();
    assert_one_step(&w, &before, "Create Edge funds");
}

// ---- the conversion ----------------------------------------------------------------------------

/// A Session Log with this Known by. Its hook names the Old Mill, its one bullet the Duke and the Boar Guard, and it holds
/// a secret.
fn log(w: &Cards, known_by: KnownByContent) -> i64 {
    let log = create_node(&w.path, "The Night of Ash").unwrap().id;
    set_labels(w, log, &[SESSION_LOG_LABEL]);
    let card = NodeContent {
        title: "The Night of Ash".into(),
        hook: format!("{} burned.", w.at(w.mill)),
        traits: vec![format!("{} paid {}.", w.at(w.duke), w.at(w.guard))],
        secrets: vec![secret("The Duke lit the fire.", &[w.ysra])],
    };
    update_node(&w.path, log, card, None).unwrap();
    set_node_known_by(&w.path, log, known_by).unwrap();
    clear_undo_history(&w.path);
    log
}

#[test]
fn an_event_gets_the_known_by_of_its_log_at_every_level() {
    let w = world();
    let both = [w.silas, w.ysra];
    for known in [only(&both), hidden_by(&both), nobody(), everyone()] {
        let log = log(&w, known.clone());

        let made = create_historical_event(&w.path, log, None, true).unwrap();

        let event = &made.node;
        let labels: Vec<&str> = event.labels.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(labels, [HISTORICAL_EVENT_LABEL]);
        assert_eq!(sent_back(event.known_by.as_ref().unwrap()), known);
        assert_eq!(event, &get_node(&w.path, event.id).unwrap());
        assert_eq!(event.secrets, [], "the log keeps its own secrets");
        assert_eq!(sent_back(&node_known_by(&w.path, log)), known);
        assert_eq!(
            stored_node_known_by(&w.path, event.id),
            stored_node_known_by(&w.path, log)
        );
    }
}

#[test]
fn the_edges_of_an_event_that_kept_its_known_by_are_ordinary_edges() {
    let w = world();
    let log = log(&w, hidden_by(&[w.silas]));

    let made = create_historical_event(&w.path, log, None, true).unwrap();

    let event = made.node.id;
    let mut ends: Vec<_> = made
        .edges
        .iter()
        .map(|e| (e.predicate.as_str(), e.source, e.target))
        .collect();
    ends.sort();
    let mut expected = vec![
        ("is mentioned", event, w.mill),
        ("involved in", w.duke, event),
        ("involved in", w.guard, event),
        ("recorded in", event, log),
    ];
    expected.sort();
    assert_eq!(ends, expected);
    for edge in &made.edges {
        assert!(!edge.secret, "{edge:?}");
        assert_eq!(listed(&w.path, edge.id), None, "{edge:?}");
    }
}

#[test]
fn an_event_is_public_when_the_dm_turns_the_switch_off() {
    let w = world();
    for known in [only(&[w.silas]), hidden_by(&[w.silas]), nobody()] {
        let log = log(&w, known);

        let event = create_historical_event(&w.path, log, None, false)
            .unwrap()
            .node;

        assert_eq!(sent_back(event.known_by.as_ref().unwrap()), everyone());
        assert!(stored_node_knowers(&w.path, event.id).is_empty());
    }
}

#[test]
fn a_conversion_that_keeps_the_known_by_is_one_undo_step() {
    let w = world();
    let log = log(&w, hidden_by(&[w.silas, w.ysra]));
    let before = content(&w.path);

    create_historical_event(&w.path, log, None, true).unwrap();

    assert_one_step(&w, &before, "Convert session to Historical Event");
}
