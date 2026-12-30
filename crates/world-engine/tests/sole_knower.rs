//! Deleting the only Node that knows something (ADR 0034, amendment of 2026-12-30, known-by ticket 08). The fact becomes
//! known to Nobody in the same write, for an Edge, a secret and a Node alike: the delete is not refused, and nothing
//! becomes known to everyone. The confirmation asks how many facts that is. Tests call the public engine API on real
//! temporary World files.
mod support;

use std::path::Path;

use rusqlite::params;
use support::links::{
    assert_known, assert_public, cards, entries, everyone, hidden_by, known_by, new_entry, nobody,
    node_known_by, only, sent_back, Cards,
};
use support::{assert_sound, content, open, stored_node_known_by};
use world_engine::{
    clear_undo_history, create_edge, delete_node, facts_left_to_nobody, get_edge, get_node,
    history_labels, redo, set_edge_known_by, set_node_known_by, undo, EngineError, KnownByContent,
    KnownByLevel,
};

const LIE: &str = "He is a changeling.";
const DELETED: &str = "Delete Node Silas Quint";

/// How a fact is stored: the scope, the being-hidden flag, and the knowers, lowest id first.
type Stored = (String, i64, Vec<i64>);

/// A Known by for these knowers: `only` or `hidden_by`.
type Sent = fn(&[i64]) -> KnownByContent;

fn stored(scope: &str, being_hidden: i64, knowers: &[i64]) -> Stored {
    (scope.into(), being_hidden, knowers.to_vec())
}

fn stored_in(path: &Path, table: &str, knowers: &str, key: &str, id: i64) -> Stored {
    let conn = open(path);
    let (scope, hidden) = conn
        .query_row(
            &format!("SELECT known_by_scope, being_hidden FROM {table} WHERE id = ?1"),
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let ids = conn
        .prepare(&format!(
            "SELECT node_id FROM {knowers} WHERE {key} = ?1 ORDER BY node_id"
        ))
        .unwrap()
        .query_map(params![id], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    (scope, hidden, ids)
}

fn stored_edge(path: &Path, edge: i64) -> Stored {
    stored_in(path, "edges", "edge_audiences", "edge_id", edge)
}

fn stored_secret(path: &Path, secret: i64) -> Stored {
    stored_in(path, "secrets", "secret_knowers", "secret_id", secret)
}

/// One fact of each kind: the Duke rules the Boar Guard, he has a secret, and there is the Old Mill.
struct Facts {
    w: Cards,
    edge: i64,
    secret: i64,
}

/// The three facts, each with this Known by. The Undo history is empty.
fn facts(sent: impl Fn(&Cards) -> KnownByContent) -> Facts {
    let w = cards();
    let known = sent(&w);
    let edge = create_edge(&w.path, w.duke, w.guard, "rules", false)
        .unwrap()
        .id;
    set_edge_known_by(&w.path, edge, known.clone()).unwrap();
    w.save(vec![new_entry(LIE, known.clone())]);
    set_node_known_by(&w.path, w.mill, known).unwrap();
    let secret = get_node(&w.path, w.duke).unwrap().secrets[0].id;
    clear_undo_history(&w.path);
    Facts { w, edge, secret }
}

impl Facts {
    /// All three facts have this Known by, as the DM reads it and as the file holds it.
    #[track_caller]
    fn assert_all(&self, expected: &KnownByContent, as_stored: &Stored) {
        let path = &self.w.path;
        assert_known(path, self.edge, expected);
        assert_eq!(&entries(path, self.w.duke)[0].known_by, expected, "secret");
        let node = node_known_by(path, self.w.mill);
        assert_eq!(&sent_back(&node), expected, "Node");

        assert_eq!(&stored_edge(path, self.edge), as_stored, "Edge");
        assert_eq!(&stored_secret(path, self.secret), as_stored, "secret");
        assert_eq!(&stored_node_known_by(path, self.w.mill), as_stored, "Node");
    }

    /// Chooses this Known by for one of the facts, by its kind, as the DM does.
    fn choose(&self, kind: &str, sent: KnownByContent) {
        let w = &self.w;
        match kind {
            "Edge" => {
                set_edge_known_by(&w.path, self.edge, sent).unwrap();
            }
            "secret" => {
                let mut list = entries(&w.path, w.duke);
                list[0].known_by = sent;
                w.save(list);
            }
            "Node" => {
                set_node_known_by(&w.path, w.mill, sent).unwrap();
            }
            other => panic!("no fact of kind {other}"),
        }
    }
}

fn left_to_nobody(w: &Cards, node: i64) -> usize {
    facts_left_to_nobody(&w.path, node).unwrap()
}

#[track_caller]
fn assert_steps(w: &Cards, undo_label: Option<&str>, redo_label: Option<&str>) {
    let labels = history_labels(&w.path).unwrap();
    assert_eq!(labels.undo_label.as_deref(), undo_label, "undo");
    assert_eq!(labels.redo_label.as_deref(), redo_label, "redo");
}

// ---- the last knower ---------------------------------------------------------------------------

#[test]
fn an_edge_a_secret_and_a_node_whose_only_knower_is_deleted_become_known_to_nobody() {
    for (sent, hidden) in [(only as Sent, 0), (hidden_by as Sent, 1)] {
        let f = facts(|w| sent(&[w.silas]));
        f.assert_all(&sent(&[f.w.silas]), &stored("some", hidden, &[f.w.silas]));
        assert_eq!(left_to_nobody(&f.w, f.w.silas), 3);

        let removed = delete_node(&f.w.path, f.w.silas).expect("the delete is not refused");

        assert_eq!(removed, 0, "no Edge went with him");
        // Nobody, no longer being hidden, and never everyone.
        f.assert_all(&nobody(), &stored("nobody", 0, &[]));
        assert_eq!(
            node_known_by(&f.w.path, f.w.mill).level,
            KnownByLevel::Unknown
        );
        assert_sound(&f.w.path);
    }
}

#[test]
fn every_fact_of_a_kind_is_counted_and_falls() {
    let f = facts(|w| only(&[w.silas]));
    let w = &f.w;
    let second = create_edge(&w.path, w.guard, w.ysra, "fears", false)
        .unwrap()
        .id;
    set_edge_known_by(&w.path, second, hidden_by(&[w.silas])).unwrap();
    let mut list = entries(&w.path, w.duke);
    list.push(new_entry("He gambles.", hidden_by(&[w.silas])));
    w.save(list);
    assert_eq!(left_to_nobody(w, w.silas), 5);

    delete_node(&w.path, w.silas).unwrap();

    f.assert_all(&nobody(), &stored("nobody", 0, &[]));
    assert_known(&w.path, second, &nobody());
    let secrets = entries(&w.path, w.duke);
    assert_eq!(secrets.len(), 2);
    assert_eq!(secrets[1].known_by, nobody());
}

#[test]
fn deleting_one_of_several_knowers_leaves_the_others_and_whether_they_hide_it() {
    for (sent, hidden) in [(only as Sent, 0), (hidden_by as Sent, 1)] {
        let f = facts(|w| sent(&[w.silas, w.ysra]));
        assert_eq!(left_to_nobody(&f.w, f.w.silas), 0);

        delete_node(&f.w.path, f.w.silas).unwrap();

        f.assert_all(&sent(&[f.w.ysra]), &stored("some", hidden, &[f.w.ysra]));
        // Now she is the only one left.
        assert_eq!(left_to_nobody(&f.w, f.w.ysra), 3);
        delete_node(&f.w.path, f.w.ysra).unwrap();
        f.assert_all(&nobody(), &stored("nobody", 0, &[]));
    }
}

#[test]
fn facts_that_everyone_or_nobody_knows_are_not_counted_and_do_not_change() {
    for (sent, scope) in [(everyone(), "everyone"), (nobody(), "nobody")] {
        let f = facts(|_| sent.clone());
        assert_eq!(left_to_nobody(&f.w, f.w.silas), 0);

        delete_node(&f.w.path, f.w.silas).unwrap();

        f.assert_all(&sent, &stored(scope, 0, &[]));
    }
}

#[test]
fn the_count_of_a_node_that_does_not_exist_is_refused() {
    let w = cards();
    assert!(matches!(
        facts_left_to_nobody(&w.path, 9_999),
        Err(EngineError::NodeNotFound(9_999))
    ));
}

// ---- what goes with the Node -------------------------------------------------------------------

#[test]
fn what_is_deleted_with_the_node_is_not_counted() {
    let w = cards();
    let own = hidden_by(&[w.duke]);
    // Only the Duke knows himself, his secret, and an Edge at each end of him.
    set_node_known_by(&w.path, w.duke, own.clone()).unwrap();
    w.save(vec![new_entry(LIE, own.clone())]);
    let mut ends = Vec::new();
    for (source, target) in [(w.duke, w.guard), (w.mill, w.duke)] {
        let edge = create_edge(&w.path, source, target, "owes", false)
            .unwrap()
            .id;
        set_edge_known_by(&w.path, edge, own.clone()).unwrap();
        ends.push(edge);
    }
    assert_eq!(left_to_nobody(&w, w.duke), 0);

    // One fact that stays is counted, and only that one.
    let stays = create_edge(&w.path, w.guard, w.mill, "guards", false)
        .unwrap()
        .id;
    set_edge_known_by(&w.path, stays, own).unwrap();
    assert_eq!(left_to_nobody(&w, w.duke), 1);
    clear_undo_history(&w.path);
    let before = content(&w.path);

    assert_eq!(delete_node(&w.path, w.duke).unwrap(), 2, "his two Edges");

    assert_known(&w.path, stays, &nobody());
    for edge in ends {
        assert!(matches!(
            get_edge(&w.path, edge),
            Err(EngineError::EdgeNotFound(_))
        ));
    }
    undo(&w.path).unwrap();
    assert_eq!(content(&w.path), before);
    assert_sound(&w.path);
}

// ---- secret links ------------------------------------------------------------------------------

/// The Duke with one secret for each Known by, each naming the Boar Guard, and the link they all make.
fn linked(known_by: impl Fn(&Cards) -> Vec<KnownByContent>) -> (Cards, i64) {
    let w = cards();
    let list = known_by(&w).into_iter().enumerate().map(|(i, known)| {
        let text = format!("Reason {i} to fear {}.", w.at(w.guard));
        new_entry(text, known)
    });
    w.save(list.collect());
    let link = w.link(w.duke, w.guard);
    clear_undo_history(&w.path);
    (w, link)
}

#[test]
fn a_secret_link_follows_its_secret_and_is_not_counted_on_its_own() {
    let (w, link) = linked(|w| vec![hidden_by(&[w.silas])]);
    assert_known(&w.path, link, &hidden_by(&[w.silas]));
    let as_stored = stored_edge(&w.path, link);
    assert_eq!(left_to_nobody(&w, w.silas), 1, "the secret alone");

    delete_node(&w.path, w.silas).unwrap();

    assert_known(&w.path, link, &nobody());
    assert_eq!(
        stored_edge(&w.path, link),
        as_stored,
        "a link stores no Known by of its own"
    );
    undo(&w.path).unwrap();
    assert_known(&w.path, link, &hidden_by(&[w.silas]));
}

#[test]
fn a_link_of_several_secrets_is_known_to_whoever_still_knows_one() {
    // The secret of Silas falls to Nobody, so it has no say left in who knows the link or whether it is hidden.
    let (w, link) = linked(|w| vec![only(&[w.silas]), hidden_by(&[w.ysra])]);
    assert_known(&w.path, link, &only(&[w.silas, w.ysra]));
    assert_eq!(left_to_nobody(&w, w.silas), 1);

    delete_node(&w.path, w.silas).unwrap();

    assert_known(&w.path, link, &hidden_by(&[w.ysra]));

    let (w, link) = linked(|w| vec![everyone(), hidden_by(&[w.silas])]);
    assert_eq!(left_to_nobody(&w, w.silas), 1);
    delete_node(&w.path, w.silas).unwrap();
    assert_public(&w.path, link);
}

#[test]
fn a_secret_that_names_its_only_knower_stays_and_its_link_goes() {
    let w = cards();
    let text = format!("He pays {}.", w.at(w.silas));
    w.save(vec![new_entry(text, hidden_by(&[w.silas]))]);
    let link = w.link(w.duke, w.silas);
    assert_eq!(left_to_nobody(&w, w.silas), 1);

    assert_eq!(delete_node(&w.path, w.silas).unwrap(), 1, "the link");

    assert!(matches!(
        get_edge(&w.path, link),
        Err(EngineError::EdgeNotFound(_))
    ));
    let left = entries(&w.path, w.duke);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].text, "He pays Silas Quint.");
    assert_eq!(left[0].known_by, nobody());
}

// ---- undo and redo -----------------------------------------------------------------------------

#[test]
fn one_undo_brings_back_the_node_and_every_known_by_it_was_in() {
    let f = facts(|w| hidden_by(&[w.silas]));
    let w = &f.w;
    let shared = create_edge(&w.path, w.guard, w.mill, "guards", false)
        .unwrap()
        .id;
    set_edge_known_by(&w.path, shared, only(&[w.silas, w.ysra])).unwrap();
    clear_undo_history(&w.path);
    let before = content(&w.path);

    delete_node(&w.path, w.silas).unwrap();
    let after = content(&w.path);
    assert_steps(w, Some(DELETED), None);

    undo(&w.path).unwrap();
    assert_eq!(content(&w.path), before);
    assert_steps(w, None, Some(DELETED));
    f.assert_all(&hidden_by(&[w.silas]), &stored("some", 1, &[w.silas]));
    assert_eq!(
        sent_back(&known_by(&w.path, shared)),
        only(&[w.silas, w.ysra])
    );
    assert_eq!(left_to_nobody(w, w.silas), 3);
    assert_sound(&w.path);

    redo(&w.path).unwrap();
    assert_eq!(content(&w.path), after);
    assert_steps(w, Some(DELETED), None);
    f.assert_all(&nobody(), &stored("nobody", 0, &[]));
    assert_sound(&w.path);
}

#[test]
fn choosing_nobody_after_the_delete_changes_nothing_for_any_kind() {
    // The fact is known to Nobody already. So there is no step, and the next undo takes back the delete itself.
    for kind in ["Edge", "secret", "Node"] {
        let f = facts(|w| hidden_by(&[w.silas]));
        let before = content(&f.w.path);
        delete_node(&f.w.path, f.w.silas).unwrap();
        let after = content(&f.w.path);

        f.choose(kind, nobody());

        assert_eq!(content(&f.w.path), after, "{kind}");
        assert_steps(&f.w, Some(DELETED), None);
        undo(&f.w.path).unwrap();
        assert_eq!(content(&f.w.path), before, "{kind}");
        // The same choice keeps the redo too, once the delete is done again and there is a later step to redo.
        redo(&f.w.path).unwrap();
        f.choose(kind, everyone());
        undo(&f.w.path).unwrap();
        let redo_label = history_labels(&f.w.path).unwrap().redo_label;
        assert!(redo_label.is_some(), "{kind}");
        f.choose(kind, nobody());
        assert_steps(&f.w, Some(DELETED), redo_label.as_deref());
    }
}

#[test]
fn another_choice_after_the_delete_is_a_step_of_its_own_for_every_kind() {
    for kind in ["Edge", "secret", "Node"] {
        for ysra_knows in [true, false] {
            let f = facts(|w| hidden_by(&[w.silas]));
            let before = content(&f.w.path);
            delete_node(&f.w.path, f.w.silas).unwrap();
            let after = content(&f.w.path);

            let sent = if ysra_knows {
                only(&[f.w.ysra])
            } else {
                everyone()
            };
            f.choose(kind, sent);
            assert_ne!(content(&f.w.path), after, "{kind}");

            undo(&f.w.path).unwrap();
            assert_eq!(content(&f.w.path), after, "{kind}: back to Nobody");
            f.assert_all(&nobody(), &stored("nobody", 0, &[]));
            undo(&f.w.path).unwrap();
            assert_eq!(content(&f.w.path), before, "{kind}: he is back");
            assert_sound(&f.w.path);
        }
    }
}
