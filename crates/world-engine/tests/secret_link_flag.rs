//! The secret flag of an Edge and its refusal of an Audience (ADR 0034, secrets-and-knowers ticket 06). Every read and
//! write that returns an Edge says whether it is secret, and the DM cannot limit or open a secret one by hand.
mod support;

use support::links::{assert_known_by, assert_public, cards, secret};
use support::{as_list, content};
use world_engine::{
    accept_session_edge, clear_undo_history, create_child_node, create_edge, edges_of_node,
    get_edge, history_labels, neighbourhood, rename_edge, reverse_edge, set_edge_audiences,
    set_edge_certainty, set_edge_containment, set_edge_time_state, set_node_text, tree_view,
    Certainty, EdgeFilter, EngineError, HopLimit, TextField, TimeState,
};

#[test]
fn every_read_of_an_edge_says_whether_it_is_secret() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    let within = create_edge(&w.path, w.duke, w.mill, "within", true)
        .unwrap()
        .id;
    create_edge(&w.path, w.guard, w.mill, "within", true).unwrap();
    let flags = |link_is_secret: bool| {
        let expected = [(link, link_is_secret), (within, false)];
        for (id, flag) in expected {
            assert_eq!(get_edge(&w.path, id).unwrap().secret, flag, "get_edge");
        }
        let hood = neighbourhood(&w.path, w.duke, 1).unwrap().edges;
        let filter = EdgeFilter::default();
        let tree = tree_view(&w.path, None, HopLimit::All, 0, true, filter)
            .unwrap()
            .edges;
        let of = |node| -> Vec<_> {
            let edges = edges_of_node(&w.path, node).unwrap();
            edges.into_iter().map(|e| e.edge).collect()
        };
        for (what, edges) in [
            ("neighbourhood", hood),
            ("tree_view", tree),
            ("edges_of_node, its source", of(w.duke)),
            ("edges_of_node, its target", of(w.guard)),
        ] {
            for edge in &edges {
                assert_eq!(edge.secret, link_is_secret && edge.id == link, "{what}");
            }
            assert!(edges.iter().any(|e| e.id == link), "{what} has the link");
        }
    };
    flags(true);

    let hook = format!("Seen with {}.", w.at(w.guard));
    set_node_text(&w.path, w.duke, TextField::Hook, &hook, None).unwrap();
    flags(false);
}

#[test]
fn a_text_change_returns_its_edges_with_the_flag_they_have_after_it() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    let hook = |text: &str| {
        let saved = set_node_text(&w.path, w.duke, TextField::Hook, text, None).unwrap();
        let flags = |edges: &[world_engine::Edge]| -> Vec<(i64, bool)> {
            edges.iter().map(|e| (e.target, e.secret)).collect()
        };
        assert!(saved.removed.iter().all(|&id| id != link));
        (flags(&saved.created), flags(&saved.mention_edges))
    };

    let owns = format!("Owns {}.", w.at(w.mill));
    assert_eq!(
        hook(&owns),
        (
            vec![(w.mill, false)],
            vec![(w.guard, true), (w.mill, false)]
        )
    );
    let seen = format!("Seen with {}.", w.at(w.guard));
    assert_eq!(hook(&seen), (vec![], vec![(w.guard, false)]));
    assert_eq!(hook(""), (vec![], vec![(w.guard, true)]));
}

#[test]
fn every_change_of_a_link_returns_it_still_secret() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    let p = &w.path;
    for changed in [
        set_edge_time_state(p, link, TimeState::Past).unwrap(),
        set_edge_certainty(p, link, Certainty::Rumor).unwrap(),
        set_edge_containment(p, link, true).unwrap(),
        rename_edge(p, link, "secretly serves").unwrap(),
        reverse_edge(p, link).unwrap(),
    ] {
        assert!(changed.secret, "{changed:?}");
        assert_eq!(changed.id, link);
    }
}

#[test]
fn a_renamed_link_with_no_secret_left_still_says_that_it_is_secret() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    rename_edge(&w.path, link, "secretly serves").unwrap();
    w.write(w.duke, "", vec![]);
    // Without the flag its empty list would read as "known to everyone".
    assert!(get_edge(&w.path, link).unwrap().secret);
}

#[test]
fn an_edge_made_by_hand_or_from_a_session_proposal_is_never_secret() {
    let w = cards();
    let text = format!("{} hides at {}.", w.at(w.guard), w.at(w.mill));
    let own = create_edge(&w.path, w.duke, w.guard, "is mentioned", false).unwrap();
    let accepted =
        accept_session_edge(&w.path, w.duke, w.mill, "owns", Some("Silas Quint")).unwrap();
    let child = create_child_node(&w.path, w.duke, "Duke's Hound", "belongs to", false).unwrap();

    w.write(w.duke, "", vec![secret(text, &[w.ysra])]);

    for made in [own, accepted, child.edge] {
        assert!(!made.secret);
        assert!(!get_edge(&w.path, made.id).unwrap().secret, "{made:?}");
    }
}

#[test]
fn an_edge_by_hand_beside_a_link_is_public_and_the_link_stays_secret() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    let own = create_edge(&w.path, w.duke, w.guard, "commands", false).unwrap();
    w.write(w.duke, "Of the marches.", as_list(&w.path, w.duke));
    assert_public(&w.path, own.id);
    assert_known_by(&w.path, link, &[w.silas]);
}

#[test]
fn a_secret_link_refuses_an_audience_of_its_own_and_nothing_changes() {
    for renamed_and_left in [false, true] {
        let w = cards();
        let link = w.duke_reports(&[w.silas]);
        if renamed_and_left {
            rename_edge(&w.path, link, "secretly serves").unwrap();
            w.write(w.duke, "", vec![]);
        }
        clear_undo_history(&w.path);
        let before = content(&w.path);

        // Neither someone, nor everyone (an empty list on an ordinary Edge).
        for audience in [vec![w.ysra], vec![w.silas], vec![]] {
            let refused = set_edge_audiences(&w.path, link, &audience).unwrap_err();
            assert!(
                matches!(refused, EngineError::SecretEdge { edge_id, .. } if edge_id == link),
                "{refused:?}"
            );
            assert_eq!(refused.kind(), "SecretEdge");
            assert!(
                refused.to_string().contains("follows its secret"),
                "{refused}"
            );
        }
        assert_eq!(content(&w.path), before);
        assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
    }
}

#[test]
fn a_link_that_became_public_takes_an_audience_as_any_edge_does() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    let hook = format!("Seen with {}.", w.at(w.guard));
    set_node_text(&w.path, w.duke, TextField::Hook, &hook, None).unwrap();

    let known = set_edge_audiences(&w.path, link, &[w.ysra]).unwrap();

    assert_eq!(known.iter().map(|n| n.id).collect::<Vec<_>>(), [w.ysra]);
}
