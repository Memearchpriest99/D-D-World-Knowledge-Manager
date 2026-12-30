//! Who knows a whole Node (ADR 0034, amendment of 2026-12-30, known-by ticket 06). A Node has the same Known by as an Edge
//! or a secret: Everyone, Only these (and whether they hide it), or Nobody. It replaces the built-in Secret Label, so a
//! Label no longer says anything about who knows a Node. The upgrade is in `schema_v19.rs` and `secret_label_upgrade.rs`,
//! and View as in `secret_views.rs`.
mod support;

use std::path::Path;

use support::links::{
    assert_public, cards, choice, everyone, hidden_by, nobody, node_known_by, only, sent_back,
    Cards,
};
use support::{
    add_secret, assert_sound, content, open, stored_node_knowers, stored_node_known_by,
    use_temp_checkpoints,
};
use world_engine::{
    accept_session_edge, assign_label_to_tier, checkpoint_on_open, clear_undo_history,
    create_child_node, create_edge, create_historical_event, create_label, create_node,
    delete_label, delete_node, edges_of_node, get_edge, history_labels, list_checkpoints,
    list_labels, list_needs_detail, list_nodes, list_nodes_with_label, list_stubs, list_tiers,
    neighbourhood_page, node_deletion_impact, node_known_by_count, redo, rename_label,
    restore_checkpoint, set_edge_known_by, set_node_known_by, set_node_labels, set_node_text, undo,
    update_node, world_revision, AudienceNode, EdgeFilter, EngineError, HopLimit, KnownBy,
    KnownByContent, KnownByLevel, KnownByScope, Node, NodeContent, RestoreChats, TextField,
};

fn label(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no Label named {name}"))
        .id
}

fn set_labels(w: &Cards, node: i64, names: &[&str]) -> Node {
    let ids: Vec<i64> = names.iter().map(|n| label(&w.path, n)).collect();
    set_node_labels(&w.path, node, &ids).unwrap()
}

fn set(w: &Cards, node: i64, sent: KnownByContent) -> KnownBy {
    set_node_known_by(&w.path, node, sent).unwrap()
}

/// The Boar Guard is known by Silas and Ysra, who hide it. The other Nodes are public. The Undo history is empty.
fn guarded() -> Cards {
    let w = cards();
    set(&w, w.guard, hidden_by(&[w.silas, w.ysra]));
    clear_undo_history(&w.path);
    w
}

#[track_caller]
fn assert_guard_unchanged(w: &Cards, after: &str) {
    let stored = stored_node_known_by(&w.path, w.guard);
    assert_eq!(stored, ("some".into(), 1, vec![w.silas, w.ysra]), "{after}");
}

#[track_caller]
fn assert_public_node(w: &Cards, node: i64) {
    let known = node_known_by(&w.path, node);
    assert_eq!(sent_back(&known), everyone());
    assert_eq!(known.level, KnownByLevel::Public);
    let stored = stored_node_known_by(&w.path, node);
    assert_eq!(stored, ("everyone".into(), 0, vec![]));
}

// ---- the value and its level -------------------------------------------------------------------

#[test]
fn a_node_starts_as_known_to_everyone_however_it_is_made() {
    let w = guarded();
    assert_public_node(&w, w.duke);

    let child = create_child_node(&w.path, w.guard, "The Cellar", "within", true)
        .unwrap()
        .node;
    assert_public_node(&w, child.id);

    accept_session_edge(&w.path, w.guard, w.duke, "threatens", Some("The Watch")).unwrap();
    let nodes = list_nodes(&w.path).unwrap();
    let stub = nodes.iter().find(|n| n.title == "The Watch").unwrap();
    assert_public_node(&w, stub.id);
    assert_guard_unchanged(&w, "Nodes were made from it");
}

#[test]
fn each_choice_is_stored_and_has_its_level_in_every_reader() {
    let w = cards();
    set_labels(&w, w.guard, &["Faction"]);
    for (sent, stored, level) in [
        (only(&[w.silas]), ("some", 0), KnownByLevel::LittleKnown),
        (
            hidden_by(&[w.silas, w.ysra]),
            ("some", 1),
            KnownByLevel::Secret,
        ),
        (nobody(), ("nobody", 0), KnownByLevel::Unknown),
        (everyone(), ("everyone", 0), KnownByLevel::Public),
    ] {
        let known = set(&w, w.guard, sent.clone());

        assert_eq!(sent_back(&known), sent);
        assert_eq!(known.level, level);
        assert_eq!(
            stored_node_known_by(&w.path, w.guard),
            (stored.0.to_string(), stored.1, sent.knower_ids.clone())
        );
        let page = neighbourhood_page(&w.path, w.guard, HopLimit::All, 0, EdgeFilter::default());
        for (reader, nodes) in [
            ("the list", list_nodes(&w.path).unwrap()),
            (
                "a Label's Nodes",
                list_nodes_with_label(&w.path, label(&w.path, "Faction")).unwrap(),
            ),
            (
                "the canvas",
                page.unwrap().nodes.into_iter().map(|n| n.node).collect(),
            ),
        ] {
            let found = nodes.iter().find(|n| n.id == w.guard).unwrap();
            assert_eq!(found.known_by.as_ref(), Some(&known), "{reader}");
        }
        assert_eq!(node_known_by(&w.path, w.guard), known, "the card");
    }
}

#[test]
fn the_knowers_are_named_lowest_id_first_and_each_once_with_the_titles_of_today() {
    let w = cards();
    let known = set(&w, w.guard, only(&[w.ysra, w.silas, w.ysra]));
    let knower = |id, title: &str| AudienceNode {
        id,
        title: title.into(),
    };
    assert_eq!(
        known.knowers,
        [knower(w.silas, "Silas Quint"), knower(w.ysra, "Lady Ysra")]
    );

    let renamed = NodeContent {
        title: "Silas the Grey".into(),
        ..Default::default()
    };
    update_node(&w.path, w.silas, renamed, None).unwrap();
    let known = node_known_by(&w.path, w.guard);
    assert_eq!(known.knowers[0].title, "Silas the Grey");
}

#[test]
fn a_node_may_be_listed_as_knowing_itself() {
    let w = cards();
    set(&w, w.guard, only(&[w.guard]));
    assert_eq!(stored_node_knowers(&w.path, w.guard), [w.guard]);
}

#[test]
fn being_hidden_and_the_knowers_are_kept_only_with_only_these() {
    let w = guarded();
    for scope in [KnownByScope::Everyone, KnownByScope::Nobody] {
        set(&w, w.guard, hidden_by(&[w.silas]));

        let known = set(&w, w.guard, choice(scope, true, &[w.silas]));

        assert_eq!(sent_back(&known), choice(scope, false, &[]));
        assert!(stored_node_knowers(&w.path, w.guard).is_empty());
        // Nothing of the old choice comes back with Only these.
        let again = set(&w, w.guard, only(&[w.ysra]));
        assert_eq!(sent_back(&again), only(&[w.ysra]));
    }
}

#[test]
fn a_refused_choice_changes_nothing() {
    let w = guarded();
    let before = content(&w.path);
    let revision = world_revision(&w.path).unwrap();

    for sent in [only(&[]), hidden_by(&[])] {
        let refused = set_node_known_by(&w.path, w.guard, sent).unwrap_err();
        assert!(matches!(refused, EngineError::NoKnowers), "{refused:?}");
    }
    for (node, sent) in [
        (9_999, nobody()),
        (9_999, only(&[w.silas])),
        (w.guard, only(&[w.duke, 9_999])),
    ] {
        let refused = set_node_known_by(&w.path, node, sent).unwrap_err();
        assert!(
            matches!(refused, EngineError::NodeNotFound(9_999)),
            "{refused:?}"
        );
    }

    assert_eq!(content(&w.path), before);
    assert_eq!(world_revision(&w.path).unwrap(), revision);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

// ---- Undo --------------------------------------------------------------------------------------

#[test]
fn setting_who_knows_a_node_is_one_undo_step_and_redo_restores_it_exactly() {
    let w = cards();
    // Each change starts from the one before it, so every scope is both left and entered.
    for sent in [
        only(&[w.silas]),
        hidden_by(&[w.silas]),
        nobody(),
        hidden_by(&[w.ysra, w.mill]),
        everyone(),
        nobody(),
        everyone(),
    ] {
        clear_undo_history(&w.path);
        let before = content(&w.path);
        let known_before = node_known_by(&w.path, w.guard);
        let known_after = set(&w, w.guard, sent);
        let after = content(&w.path);

        for _ in 0..2 {
            let labels = history_labels(&w.path).unwrap();
            assert_eq!(
                labels.undo_label.as_deref(),
                Some("Set who knows Boar Guard")
            );
            undo(&w.path).unwrap();
            assert_eq!(content(&w.path), before);
            assert_eq!(node_known_by(&w.path, w.guard), known_before);
            assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
            redo(&w.path).unwrap();
            assert_eq!(content(&w.path), after);
            assert_eq!(node_known_by(&w.path, w.guard), known_after);
            assert_sound(&w.path);
        }
    }
}

/// Sets what the Node already means, with one step to undo and one to redo in the history. It must change nothing,
/// record no step and keep the redo.
#[track_caller]
fn assert_no_step(w: &Cards, node: i64, same: KnownByContent) {
    clear_undo_history(&w.path);
    create_node(&w.path, "Fenwick").unwrap();
    set_node_text(&w.path, w.mill, TextField::Hook, "It grinds.", None).unwrap();
    undo(&w.path).unwrap();
    let before = content(&w.path);
    let labels = history_labels(&w.path).unwrap();
    assert!(labels.redo_label.is_some(), "there is a step to redo");

    set(w, node, same.clone());

    assert_eq!(content(&w.path), before, "{same:?}");
    let now = history_labels(&w.path).unwrap();
    assert_eq!(now.undo_label, labels.undo_label, "{same:?}");
    assert_eq!(now.redo_label, labels.redo_label, "{same:?}");
}

#[test]
fn a_choice_that_changes_nothing_records_no_step_and_keeps_the_redo() {
    let w = cards();
    assert_no_step(&w, w.guard, everyone());
    for sent in [only(&[w.silas, w.ysra]), hidden_by(&[w.silas]), nobody()] {
        set(&w, w.guard, sent.clone());
        assert_no_step(&w, w.guard, sent);
    }
    // The order, a repeat, and what the engine drops do not make it another choice.
    assert_no_step(&w, w.guard, choice(KnownByScope::Nobody, true, &[w.silas]));
    set(&w, w.guard, only(&[w.silas, w.ysra]));
    assert_no_step(&w, w.guard, only(&[w.ysra, w.silas, w.ysra]));
}

// ---- the last knower deleted -------------------------------------------------------------------

#[test]
fn a_node_whose_last_knower_is_deleted_is_known_to_nobody_and_never_to_everybody() {
    let w = cards();
    set(&w, w.guard, hidden_by(&[w.silas]));

    delete_node(&w.path, w.silas).expect("the last knower of a Node can be deleted");

    let known = node_known_by(&w.path, w.guard);
    assert_eq!(sent_back(&known), nobody());
    assert_eq!(known.level, KnownByLevel::Unknown);
    let stored = stored_node_known_by(&w.path, w.guard);
    assert_eq!(stored, ("nobody".into(), 0, vec![]));
    // It is Nobody already, so choosing that changes nothing.
    assert_no_step(&w, w.guard, nobody());
    assert_sound(&w.path);
}

#[test]
fn undoing_a_delete_brings_back_who_knew_a_node_on_both_sides() {
    for gone in ["Silas Quint", "Boar Guard"] {
        let w = guarded();
        let before = content(&w.path);
        let id = if gone == "Boar Guard" {
            w.guard
        } else {
            w.silas
        };

        delete_node(&w.path, id).unwrap();
        assert!(!stored_node_knowers(&w.path, w.guard).contains(&w.silas));
        undo(&w.path).unwrap();

        assert_eq!(content(&w.path), before, "{gone}");
        assert_guard_unchanged(&w, gone);
        assert_sound(&w.path);
    }
}

#[test]
fn the_known_by_count_adds_the_nodes_and_the_secrets_that_name_a_node() {
    let w = guarded();
    let count = |id| node_known_by_count(&w.path, id).unwrap();
    assert_eq!(count(w.silas), 1, "one Node");
    assert_eq!(count(w.guard), 0, "who knows it does not count for it");

    add_secret(&w.path, w.duke, 0, "He is a changeling.", &[w.silas]);
    let both = [w.silas, w.guard];
    add_secret(&w.path, w.guard, 0, "They serve the Duke.", &both);
    assert_eq!(count(w.silas), 3, "one Node and two secrets");
    set(&w, w.guard, only(&both));
    assert_eq!(count(w.guard), 2, "itself, and its own secret");
    assert_eq!(count(w.ysra), 0);

    // The knowers of an Edge are not counted.
    let edge = create_edge(&w.path, w.duke, w.guard, "funds", false).unwrap();
    set_edge_known_by(&w.path, edge.id, only(&[w.silas, w.ysra])).unwrap();
    assert_eq!(count(w.silas), 3);
    assert_eq!(node_deletion_impact(&w.path, w.silas).unwrap(), 0);
}

// ---- what a Node's level leaves alone ----------------------------------------------------------

#[test]
fn the_level_of_a_node_does_not_change_the_level_of_its_edges() {
    let w = cards();
    let open_to_all = create_edge(&w.path, w.duke, w.guard, "funds", false)
        .unwrap()
        .id;
    let limited = create_edge(&w.path, w.guard, w.mill, "guards", false)
        .unwrap()
        .id;
    set_edge_known_by(&w.path, limited, only(&[w.ysra])).unwrap();

    for sent in [nobody(), hidden_by(&[w.silas]), only(&[w.silas])] {
        set(&w, w.guard, sent);
        let level = |id| get_edge(&w.path, id).unwrap().level;
        assert_eq!(level(open_to_all), Some(KnownByLevel::Public));
        assert_eq!(level(limited), Some(KnownByLevel::LittleKnown));
    }

    set(&w, w.guard, everyone());
    assert_public(&w.path, open_to_all);
    assert_eq!(edges_of_node(&w.path, w.guard).unwrap().len(), 2);
}

#[test]
fn saving_the_card_keeps_who_knows_the_node() {
    let w = guarded();
    let saved = NodeContent {
        title: "The Boars".into(),
        hook: "They meet below the mill.".into(),
        ..Default::default()
    };
    update_node(&w.path, w.guard, saved, None).unwrap();
    assert_guard_unchanged(&w, "the card was saved");
    set_node_text(&w.path, w.guard, TextField::Hook, "Seven of them.", None).unwrap();
    assert_guard_unchanged(&w, "one field was saved");
}

#[test]
fn a_node_that_not_everyone_knows_is_still_in_every_list_of_the_dm() {
    let w = guarded();
    set_labels(&w, w.guard, &["Needs detail"]);
    let has = |nodes: Vec<Node>| nodes.iter().any(|n| n.id == w.guard);
    assert!(has(list_nodes(&w.path).unwrap()));
    // Who knows a Node is not detail about it, so a bare one is still a Stub.
    assert!(has(list_stubs(&w.path).unwrap()));
    assert!(has(list_needs_detail(&w.path).unwrap()));
}

#[test]
fn an_event_made_with_the_switch_off_is_public_and_the_log_keeps_its_known_by() {
    let w = guarded();
    set_labels(&w, w.guard, &["Session Log"]);
    let event = create_historical_event(&w.path, w.guard, None, false)
        .unwrap()
        .node;
    assert_public_node(&w, event.id);
    assert_guard_unchanged(&w, "the log was converted");
}

#[test]
fn a_checkpoint_restore_brings_back_who_knew_each_node() {
    use_temp_checkpoints();
    let w = guarded();
    checkpoint_on_open(&w.path);
    let checkpoint = list_checkpoints(&w.path).unwrap()[0].id.clone();
    set(&w, w.guard, everyone());
    set(&w, w.duke, only(&[w.silas]));

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    assert_guard_unchanged(&w, "the restore");
    assert_public_node(&w, w.duke);
}

// ---- the Secret Label is gone ------------------------------------------------------------------

#[test]
fn a_new_world_has_no_secret_label() {
    let w = cards();
    let labels = list_labels(&w.path).unwrap();
    assert!(labels
        .iter()
        .all(|l| !l.name.eq_ignore_ascii_case("secret")));
}

#[test]
fn a_label_the_dm_names_secret_is_an_ordinary_one() {
    let w = guarded();
    let made = create_label(&w.path, "Secret").unwrap();
    assert!(!made.builtin);

    // On a public Node, on one that is not, and off again: who knows the Node stays as it was.
    set_labels(&w, w.duke, &["Person", "Secret"]);
    assert_public_node(&w, w.duke);
    set_labels(&w, w.guard, &["Secret"]);
    assert_guard_unchanged(&w, "the Label was put on");
    set_labels(&w, w.guard, &["Faction"]);
    assert_guard_unchanged(&w, "the Label was taken off");

    let tier = list_tiers(&w.path).unwrap()[0].id;
    assign_label_to_tier(&w.path, made.id, tier).unwrap();
    set_labels(&w, w.duke, &["Secret"]);
    let renamed = rename_label(&w.path, made.id, "Hush").unwrap();
    assert_eq!(renamed.name, "Hush");
    set_labels(&w, w.duke, &["Person"]);
    delete_label(&w.path, made.id).unwrap();
    assert_public_node(&w, w.duke);
    assert_sound(&w.path);
}

#[test]
fn opening_the_world_again_keeps_a_label_the_dm_named_secret() {
    let w = guarded();
    create_label(&w.path, "Secret").unwrap();
    set_labels(&w, w.duke, &["Secret"]);
    let before = content(&w.path);

    world_engine::open_world(&w.path).unwrap();

    assert_eq!(content(&w.path), before);
    let builtin: i64 = open(&w.path)
        .query_row(
            "SELECT builtin FROM labels WHERE name = 'Secret'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(builtin, 0);
}
