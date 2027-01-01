//! Session Log suggestions and Nodes that not everyone knows (ADR 0034, secrets-and-knowers ticket 07, known-by tickets 06 and 09).
//! A suggested Edge is accepted with the Known by the review showed, and the Historical Event of such a log gets the
//! log's Known by when the DM says so. What the model is sent is in `secret_leaks.rs`; accepting an Audience by its title is in `session_ai.rs`.
mod support;

use support::links::{
    assert_known, cards, choice, everyone, hidden_by, known_by, nobody, node_known_by, only,
    secret, sent_back, Cards,
};
use support::{assert_sound, content, stored_node_knowers, stored_node_known_by};
use world_engine::{
    accept_session_edge_known_by, clear_undo_history, create_historical_event, create_node,
    delete_node, get_edge, get_node, history_labels, list_labels, list_nodes, list_stubs, redo,
    save_card, set_node_known_by, set_node_labels, undo, CardContent, Certainty, EngineError,
    KnownByContent, KnownByScope, TimeState, HISTORICAL_EVENT_LABEL, SESSION_LOG_LABEL,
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
// Who it starts as known by is in `suggested_known_by.rs`. Here the DM accepts what the review showed.

#[test]
fn an_accepted_edge_is_an_ordinary_edge_known_by_exactly_what_was_shown() {
    let w = world();
    // The Boar Guard is a secret to Silas. The DM may keep that, narrow it or widen it, everyone included.
    for shown in [
        hidden_by(&[w.silas]),
        only(&[w.silas]),
        only(&[w.silas, w.ysra]),
        hidden_by(&[w.ysra, w.mill]),
        nobody(),
        everyone(),
    ] {
        for (source, target) in [(w.duke, w.guard), (w.guard, w.duke), (w.duke, w.mill)] {
            let edge = accept_session_edge_known_by(
                &w.path,
                source,
                target,
                " funds ",
                shown.clone(),
                None,
            )
            .unwrap();

            assert_eq!((edge.source, edge.target), (source, target));
            assert_eq!(edge.predicate, "funds");
            assert!(!edge.secret, "never a secret link");
            assert!(!edge.containment);
            assert_eq!(edge.time_state, TimeState::Current);
            assert_eq!(edge.certainty, Certainty::Canon);
            assert_eq!(edge, get_edge(&w.path, edge.id).unwrap());
            let known = known_by(&w.path, edge.id);
            assert_eq!(sent_back(&known), shown);
        }
    }
    assert_eq!(stored_node_knowers(&w.path, w.guard), [w.silas]);
}

#[test]
fn an_edge_between_public_nodes_is_seen_by_exactly_those_who_were_shown() {
    let w = world();
    for shown in [
        everyone(),
        only(&[w.silas]),
        hidden_by(&[w.silas, w.ysra]),
        nobody(),
    ] {
        let edge =
            accept_session_edge_known_by(&w.path, w.duke, w.mill, "funds", shown.clone(), None)
                .unwrap();
        assert_known(&w.path, edge.id, &shown);
    }
}

#[test]
fn knowers_are_stored_once_and_only_with_only_these() {
    let w = world();
    let accept = |shown: KnownByContent, new_knower: Option<&str>| {
        accept_session_edge_known_by(&w.path, w.duke, w.guard, "funds", shown, new_knower)
            .unwrap()
            .id
    };
    let twice = accept(hidden_by(&[w.ysra, w.silas, w.ysra]), Some("  "));
    assert_eq!(
        sent_back(&known_by(&w.path, twice)),
        hidden_by(&[w.silas, w.ysra])
    );

    // Knowers, hiding and a new knower mean nothing with the other two scopes: dropped, not refused, and no Stub is made.
    let nodes = list_nodes(&w.path).unwrap().len();
    for (scope, expected) in [
        (KnownByScope::Everyone, everyone()),
        (KnownByScope::Nobody, nobody()),
    ] {
        let edge = accept(choice(scope, true, &[w.ysra, 9999]), Some("Ashen Cult"));
        assert_eq!(sent_back(&known_by(&w.path, edge)), expected);
    }
    assert_eq!(list_nodes(&w.path).unwrap().len(), nodes);
}

#[test]
fn a_level_changed_after_the_review_was_shown_does_not_change_what_is_accepted() {
    let w = world();
    let shown = hidden_by(&[w.silas]);
    for now in [everyone(), only(&[w.ysra]), nobody()] {
        set_node_known_by(&w.path, w.guard, now.clone()).unwrap();
        let edge =
            accept_session_edge_known_by(&w.path, w.duke, w.guard, "funds", shown.clone(), None)
                .unwrap();
        assert_eq!(sent_back(&known_by(&w.path, edge.id)), shown);
        assert_eq!(sent_back(&node_known_by(&w.path, w.guard)), now);
    }
}

#[test]
fn an_edge_that_cannot_be_made_as_shown_is_refused_and_nothing_is_saved() {
    let w = world();
    // Lady Ysra was shown as a knower, and is deleted before the DM accepts.
    delete_node(&w.path, w.ysra).unwrap();
    clear_undo_history(&w.path);
    let before = content(&w.path);
    let refused = |source: i64, target: i64, predicate: &str, shown: KnownByContent| {
        accept_session_edge_known_by(&w.path, source, target, predicate, shown, None)
            .unwrap_err()
            .kind()
    };
    let silas = || hidden_by(&[w.silas]);
    let both = only(&[w.silas, w.ysra]);
    assert_eq!(refused(w.duke, w.guard, "funds", both), "NodeNotFound");
    assert_eq!(refused(w.duke, 9999, "funds", silas()), "NodeNotFound");
    assert_eq!(refused(9999, w.duke, "funds", everyone()), "NodeNotFound");
    assert_eq!(refused(w.duke, w.guard, "funds", only(&[])), "NoKnowers");
    assert_eq!(refused(w.duke, w.guard, "  ", silas()), "InvalidPredicate");
    assert_eq!(refused(w.guard, w.guard, "funds", silas()), "SelfLoop");
    assert_eq!(content(&w.path), before);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

#[test]
fn an_accepted_edge_and_who_knows_it_are_one_undo_step() {
    for shown in [
        |w: &Cards| hidden_by(&[w.silas, w.ysra]),
        |_: &Cards| nobody(),
        |_: &Cards| everyone(),
    ] {
        let w = world();
        let before = content(&w.path);
        accept_session_edge_known_by(&w.path, w.duke, w.guard, "funds", shown(&w), None).unwrap();
        assert_one_step(&w, &before, "Create Edge funds");
    }
}

// ---- a knower no Node has yet ------------------------------------------------------------------

#[test]
fn a_new_knower_is_made_as_a_public_stub_in_the_same_undo_step() {
    // Alone, and with Silas ticked beside it and the switch on.
    for hidden_with_silas in [false, true] {
        let w = world();
        let shown = if hidden_with_silas {
            hidden_by(&[w.silas])
        } else {
            only(&[])
        };
        let before = content(&w.path);

        let edge = accept_session_edge_known_by(
            &w.path,
            w.duke,
            w.guard,
            "funds",
            shown.clone(),
            Some(" Ashen Cult "),
        )
        .unwrap();

        let stubs = list_stubs(&w.path).unwrap();
        let cult = stubs.iter().find(|n| n.title == "Ashen Cult").unwrap();
        assert_eq!(sent_back(&node_known_by(&w.path, cult.id)), everyone());
        let mut expected = shown;
        expected.knower_ids.push(cult.id);
        assert_eq!(sent_back(&known_by(&w.path, edge.id)), expected);
        assert_one_step(&w, &before, "Create Edge funds");
    }
}

#[test]
fn a_new_knower_whose_title_a_node_has_by_now_is_that_node() {
    let w = world();
    let nodes = list_nodes(&w.path).unwrap().len();
    // Named beside its own id as well, it is stored once. An end of the Edge may be the one who knows it.
    for (shown, title, knowers) in [
        (only(&[]), "lady ysra", vec![w.ysra]),
        (only(&[w.ysra]), "Lady Ysra", vec![w.ysra]),
        (only(&[]), "Duke Perrin", vec![w.duke]),
    ] {
        let edge =
            accept_session_edge_known_by(&w.path, w.duke, w.guard, "funds", shown, Some(title))
                .unwrap();
        assert_eq!(sent_back(&known_by(&w.path, edge.id)), only(&knowers));
    }
    assert_eq!(list_nodes(&w.path).unwrap().len(), nodes);
}

#[test]
fn a_new_knower_whose_title_two_nodes_have_by_now_is_refused_and_not_guessed() {
    let w = world();
    let twin = create_node(&w.path, "LADY YSRA").unwrap().id;
    let before = content(&w.path);

    let refused = accept_session_edge_known_by(
        &w.path,
        w.duke,
        w.guard,
        "funds",
        only(&[w.silas]),
        Some("Lady Ysra"),
    )
    .unwrap_err();

    assert!(
        matches!(&refused, EngineError::AmbiguousAudience { node_ids, .. } if *node_ids == [w.ysra, twin]),
        "{refused:?}"
    );
    let message = refused.to_string();
    for id in [w.ysra, twin] {
        assert!(message.contains(&format!("Node {id}")), "{message}");
    }
    assert_eq!(content(&w.path), before);
}

// ---- the conversion ----------------------------------------------------------------------------

/// A Session Log with this Known by. Its hook names the Old Mill, its one bullet the Duke and the Boar Guard, and it holds
/// a secret.
fn log(w: &Cards, known_by: KnownByContent) -> i64 {
    let log = create_node(&w.path, "The Night of Ash").unwrap().id;
    set_labels(w, log, &[SESSION_LOG_LABEL]);
    let card = CardContent {
        title: "The Night of Ash".into(),
        hook: format!("{} burned.", w.at(w.mill)),
        traits: vec![format!("{} paid {}.", w.at(w.duke), w.at(w.guard))],
        secrets: vec![secret("The Duke lit the fire.", &[w.ysra])],
    };
    save_card(&w.path, log, card, None).unwrap();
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
        let known = known_by(&w.path, edge.id);
        assert_eq!(sent_back(&known), everyone(), "{edge:?}");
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
