//! Session Log suggestions with something secret in them (ADR 0034, secrets-and-knowers ticket 07). A suggested Edge that
//! touches a Secret Node is never made public by accident, and a Secret log's Historical Event is secret when the DM says
//! so. What the model is sent is in `secret_leaks.rs`; accepting an Audience by its title is in `session_ai.rs`.
mod support;

use support::links::{cards, listed, secret, Cards};
use support::{assert_sound, content, stored_node_knowers};
use world_engine::{
    accept_session_edge_known_by, clear_undo_history, create_historical_event, create_node,
    get_node, history_labels, list_labels, redo, set_node_knowers, set_node_labels, undo,
    update_node, Certainty, EngineError, NodeContent, TimeState, HISTORICAL_EVENT_LABEL,
    SECRET_LABEL, SESSION_LOG_LABEL,
};

fn set_labels(w: &Cards, node: i64, names: &[&str]) {
    let labels = list_labels(&w.path).unwrap();
    let ids: Vec<i64> = names
        .iter()
        .map(|name| labels.iter().find(|l| l.name == *name).unwrap().id)
        .collect();
    set_node_labels(&w.path, node, &ids).unwrap();
}

/// The Boar Guard is a Secret Node that Silas knows. The other Nodes are public, and the Undo history is empty.
fn world() -> Cards {
    let w = cards();
    set_labels(&w, w.guard, &[SECRET_LABEL]);
    set_node_knowers(&w.path, w.guard, &[w.silas]).unwrap();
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
fn an_edge_that_touches_a_secret_node_with_nobody_chosen_is_refused_and_nothing_is_saved() {
    let w = world();
    set_labels(&w, w.mill, &[SECRET_LABEL]);
    clear_undo_history(&w.path);
    let before = content(&w.path);

    // The refusal carries the secret end, and the source when both ends are secret.
    for (source, target, named) in [
        (w.duke, w.guard, w.guard),
        (w.guard, w.duke, w.guard),
        (w.mill, w.guard, w.mill),
    ] {
        let refused = accept_session_edge_known_by(&w.path, source, target, "funds", &[], false)
            .expect_err("the Edge would be public by accident");
        assert!(
            matches!(refused, EngineError::AudienceNeeded(id) if id == named),
            "{refused:?}"
        );
        assert!(refused.to_string().contains("public"), "{refused}");
    }
    assert_eq!(content(&w.path), before);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

#[test]
fn between_public_nodes_nobody_chosen_is_a_plain_edge() {
    let w = world();
    // Secret until now: only the Labels of today count.
    set_labels(&w, w.guard, &["Faction"]);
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

/// A Session Log with these Labels beside its own. Its hook names the Old Mill, its one bullet the Duke and the Boar
/// Guard, and it holds a secret.
fn log(w: &Cards, labels: &[&str]) -> i64 {
    let log = create_node(&w.path, "The Night of Ash").unwrap().id;
    set_labels(w, log, &[&[SESSION_LOG_LABEL], labels].concat());
    let card = NodeContent {
        title: "The Night of Ash".into(),
        hook: format!("{} burned.", w.at(w.mill)),
        traits: vec![format!("{} paid {}.", w.at(w.duke), w.at(w.guard))],
        secrets: vec![secret("The Duke lit the fire.", &[w.ysra])],
    };
    update_node(&w.path, log, card, None).unwrap();
    clear_undo_history(&w.path);
    log
}

#[test]
fn a_secret_log_makes_a_secret_event_known_by_those_who_know_the_log() {
    let w = world();
    // An empty list is copied too: nobody, not everybody.
    for knowers in [vec![w.silas, w.ysra], vec![]] {
        let log = log(&w, &[SECRET_LABEL]);
        set_node_knowers(&w.path, log, &knowers).unwrap();

        let made = create_historical_event(&w.path, log, None, true).unwrap();

        let event = &made.node;
        let labels: Vec<&str> = event.labels.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(labels, [HISTORICAL_EVENT_LABEL, SECRET_LABEL]);
        assert!(event.secret);
        let known: Vec<i64> = event.knowers.iter().map(|k| k.id).collect();
        assert_eq!(known, knowers);
        assert_eq!(event, &get_node(&w.path, event.id).unwrap());
        assert_eq!(event.secrets, [], "the log keeps its own secrets");
        assert_eq!(stored_node_knowers(&w.path, log), knowers);
    }
}

#[test]
fn the_edges_of_a_secret_event_are_ordinary_edges() {
    let w = world();
    let log = log(&w, &[SECRET_LABEL]);
    set_node_knowers(&w.path, log, &[w.silas]).unwrap();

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
fn a_log_without_the_label_makes_a_public_event_whatever_is_passed() {
    let w = world();
    let log = log(&w, &[]);

    let event = create_historical_event(&w.path, log, None, true)
        .unwrap()
        .node;

    assert!(!event.secret);
    assert_eq!(event.labels.len(), 1);
    assert!(stored_node_knowers(&w.path, event.id).is_empty());
}

#[test]
fn a_secret_conversion_is_one_undo_step() {
    let w = world();
    let log = log(&w, &[SECRET_LABEL]);
    set_node_knowers(&w.path, log, &[w.silas, w.ysra]).unwrap();
    clear_undo_history(&w.path);
    let before = content(&w.path);

    create_historical_event(&w.path, log, None, true).unwrap();

    assert_one_step(&w, &before, "Convert session to Historical Event");
}
