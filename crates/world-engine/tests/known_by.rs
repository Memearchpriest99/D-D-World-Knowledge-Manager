//! Known by on an Edge (ADR 0034, amendment of 2026-12-30, known-by ticket 01): one value that says who knows a fact
//! (Everyone, Only these, or Nobody), whether they are hiding it, and the level the engine derives from the two. The
//! scope is stored, so an empty list of knowers never has a meaning of its own. Tests call the public engine API on real
//! temporary World files.
mod support;

use std::path::Path;

use support::links::{
    assert_known, assert_known_by, assert_public, cards, choice, entries, everyone, hidden_by,
    known_by, nobody, only, secret, viewers, Cards,
};
use support::{as_list, assert_sound, content, open};
use world_engine::{
    accept_session_edge, clear_undo_history, create_edge, create_node, delete_node,
    edge_audiences_of_node, edge_known_by_of_node, edges_of_node, get_edge, hidden_in_view,
    history_labels, list_unplaced, neighbourhood_page, redo, rename_edge, reverse_edge,
    set_edge_audiences, set_edge_known_by, tree_view, undo, AudienceNode, Edge, EdgeFilter,
    EngineError, HopLimit, KnownBy, KnownByContent, KnownByLevel, KnownByScope,
};

fn ids(known: &KnownBy) -> Vec<i64> {
    known.knowers.iter().map(|k| k.id).collect()
}

/// The Duke rules the Boar Guard: an ordinary Edge. The Undo history is empty.
fn rules() -> (Cards, i64) {
    let w = cards();
    let edge = create_edge(&w.path, w.duke, w.guard, "rules", false)
        .unwrap()
        .id;
    clear_undo_history(&w.path);
    (w, edge)
}

fn as_known_to(audience: i64) -> EdgeFilter {
    EdgeFilter {
        audience: Some(audience),
        ..EdgeFilter::default()
    }
}

/// The Edges the graph canvas gets around the Duke.
fn graph_edges(path: &Path, focus: i64, filter: EdgeFilter) -> Vec<Edge> {
    neighbourhood_page(path, focus, HopLimit::All, 0, filter)
        .unwrap()
        .edges
}

/// The Edges the Tree canvas gets, plain links included.
fn tree_edges(path: &Path, filter: EdgeFilter) -> Vec<Edge> {
    tree_view(path, None, HopLimit::All, 0, true, filter)
        .unwrap()
        .edges
}

// ---- the value and its level -------------------------------------------------------------------

#[test]
fn a_new_edge_is_known_to_everyone() {
    let (w, edge) = rules();

    let known = known_by(&w.path, edge);

    assert_eq!(
        known,
        KnownBy {
            scope: KnownByScope::Everyone,
            being_hidden: false,
            knowers: vec![],
            level: KnownByLevel::Public,
        }
    );
    assert_eq!(viewers(&w.path, edge).len(), 5, "every Node sees it");
}

#[test]
fn each_choice_is_stored_and_has_its_level() {
    let (w, edge) = rules();
    for (sent, scope, being_hidden, knowers, level) in [
        (
            only(&[w.silas]),
            KnownByScope::Some,
            false,
            vec![w.silas],
            KnownByLevel::LittleKnown,
        ),
        (
            hidden_by(&[w.silas, w.ysra]),
            KnownByScope::Some,
            true,
            vec![w.silas, w.ysra],
            KnownByLevel::Secret,
        ),
        (
            nobody(),
            KnownByScope::Nobody,
            false,
            vec![],
            KnownByLevel::Unknown,
        ),
        (
            everyone(),
            KnownByScope::Everyone,
            false,
            vec![],
            KnownByLevel::Public,
        ),
    ] {
        let returned = set_edge_known_by(&w.path, edge, sent).unwrap();

        assert_eq!(returned.scope, scope);
        assert_eq!(returned.being_hidden, being_hidden);
        assert_eq!(ids(&returned), knowers);
        assert_eq!(returned.level, level);
        assert_eq!(known_by(&w.path, edge), returned, "what is read back");
    }
}

#[test]
fn the_knowers_are_named_lowest_id_first_and_each_once() {
    let (w, edge) = rules();

    let known = set_edge_known_by(&w.path, edge, only(&[w.ysra, w.silas, w.ysra])).unwrap();

    let knower = |id, title: &str| AudienceNode {
        id,
        title: title.into(),
    };
    assert_eq!(
        known.knowers,
        [knower(w.silas, "Silas Quint"), knower(w.ysra, "Lady Ysra")]
    );
}

#[test]
fn being_hidden_and_the_knowers_are_kept_only_with_only_these() {
    let (w, edge) = rules();
    for (scope, level) in [
        (KnownByScope::Everyone, KnownByLevel::Public),
        (KnownByScope::Nobody, KnownByLevel::Unknown),
    ] {
        set_edge_known_by(&w.path, edge, hidden_by(&[w.silas])).unwrap();

        let known = set_edge_known_by(&w.path, edge, choice(scope, true, &[w.silas])).unwrap();

        assert_eq!((known.scope, known.level), (scope, level));
        assert!(!known.being_hidden);
        assert_eq!(known.knowers, []);
        assert_eq!(known_by(&w.path, edge), known);

        // Nothing of the old choice comes back with Only these.
        let again = set_edge_known_by(&w.path, edge, only(&[w.ysra])).unwrap();
        assert_eq!(ids(&again), [w.ysra]);
        assert_eq!(again.level, KnownByLevel::LittleKnown);
    }
}

#[test]
fn only_these_with_nobody_picked_is_refused_and_nothing_changes() {
    let (w, edge) = rules();
    set_edge_known_by(&w.path, edge, hidden_by(&[w.silas])).unwrap();
    clear_undo_history(&w.path);
    let before = content(&w.path);

    for sent in [only(&[]), hidden_by(&[])] {
        let refused = set_edge_known_by(&w.path, edge, sent).unwrap_err();
        assert!(matches!(refused, EngineError::NoKnowers), "{refused:?}");
        assert_eq!(refused.kind(), "NoKnowers");
        assert_eq!(
            refused.to_string(),
            "Only these needs at least one Node. Pick who knows it, or choose Nobody. Nothing was saved."
        );
    }

    assert_eq!(content(&w.path), before);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

#[test]
fn a_missing_edge_or_knower_is_refused_and_nothing_changes() {
    let (w, edge) = rules();
    let before = content(&w.path);

    assert!(matches!(
        set_edge_known_by(&w.path, 9_999, nobody()),
        Err(EngineError::EdgeNotFound(9_999))
    ));
    assert!(matches!(
        set_edge_known_by(&w.path, edge, only(&[w.silas, 9_999])),
        Err(EngineError::NodeNotFound(9_999))
    ));
    assert!(matches!(
        edge_known_by_of_node(&w.path, 9_999),
        Err(EngineError::NodeNotFound(9_999))
    ));

    assert_eq!(content(&w.path), before);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

#[test]
fn every_edge_of_a_node_is_listed_with_its_known_by_whatever_the_level() {
    let (w, edge) = rules();
    let open = create_edge(&w.path, w.mill, w.duke, "feeds", false)
        .unwrap()
        .id;
    let lost = create_edge(&w.path, w.duke, w.ysra, "fears", false)
        .unwrap()
        .id;
    create_edge(&w.path, w.silas, w.ysra, "loves", false).unwrap();
    set_edge_known_by(&w.path, edge, only(&[w.silas])).unwrap();
    set_edge_known_by(&w.path, lost, nobody()).unwrap();

    let listed: Vec<(i64, KnownByScope)> = edge_known_by_of_node(&w.path, w.duke)
        .unwrap()
        .into_iter()
        .map(|e| (e.edge_id, e.known_by.scope))
        .collect();

    assert_eq!(
        listed,
        [
            (edge, KnownByScope::Some),
            (open, KnownByScope::Everyone),
            (lost, KnownByScope::Nobody),
        ],
        "lowest Edge id first, and no Edge of another pair"
    );
}

#[test]
fn an_edge_carries_its_level_wherever_the_dm_reads_it() {
    let (w, edge) = rules();
    let inside = create_edge(&w.path, w.guard, w.mill, "camps in", true)
        .unwrap()
        .id;
    for (sent, level) in [
        (only(&[w.silas]), KnownByLevel::LittleKnown),
        (hidden_by(&[w.silas]), KnownByLevel::Secret),
        (nobody(), KnownByLevel::Unknown),
        (everyone(), KnownByLevel::Public),
    ] {
        for id in [edge, inside] {
            set_edge_known_by(&w.path, id, sent.clone()).unwrap();
            assert_eq!(get_edge(&w.path, id).unwrap().level, Some(level));
        }
        let card = edges_of_node(&w.path, w.guard).unwrap();
        assert!(card.iter().all(|e| e.edge.level == Some(level)), "{card:?}");
        for (what, edges) in [
            (
                "the graph",
                graph_edges(&w.path, w.duke, EdgeFilter::default()),
            ),
            ("the Tree", tree_edges(&w.path, EdgeFilter::default())),
        ] {
            let drawn = edges.iter().find(|e| e.id == inside);
            assert_eq!(
                drawn.map(|e| e.level),
                Some(Some(level)),
                "{what} at {level:?}"
            );
        }
    }
}

#[test]
fn renaming_or_reversing_an_edge_keeps_its_known_by() {
    let (w, edge) = rules();
    for sent in [hidden_by(&[w.silas]), nobody()] {
        let known = set_edge_known_by(&w.path, edge, sent).unwrap();
        let renamed = rename_edge(&w.path, edge, "commands").unwrap();
        let reversed = reverse_edge(&w.path, edge).unwrap();
        assert_eq!(renamed.level, Some(known.level));
        assert_eq!(reversed.level, Some(known.level));
        assert_eq!(known_by(&w.path, edge), known);
    }
}

// ---- Undo --------------------------------------------------------------------------------------

#[test]
fn setting_known_by_is_one_undo_step_and_redo_restores_it_exactly() {
    let (w, edge) = rules();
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
        let known_before = known_by(&w.path, edge);
        let known_after = set_edge_known_by(&w.path, edge, sent).unwrap();
        let after = content(&w.path);

        for _ in 0..2 {
            let labels = history_labels(&w.path).unwrap();
            assert_eq!(labels.undo_label.as_deref(), Some("Set who knows rules"));
            undo(&w.path).unwrap();
            assert_eq!(content(&w.path), before);
            assert_eq!(known_by(&w.path, edge), known_before);
            assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
            redo(&w.path).unwrap();
            assert_eq!(content(&w.path), after);
            assert_eq!(known_by(&w.path, edge), known_after);
            assert_sound(&w.path);
        }
    }
}

/// Runs `same`, a write that sets what the Edge already has, with one step to undo and one to redo in the history. It
/// must change nothing, record no step and keep the redo.
#[track_caller]
fn assert_no_step(w: &Cards, edge: i64, same: impl Fn()) {
    clear_undo_history(&w.path);
    create_node(&w.path, "Fenwick").unwrap();
    rename_edge(&w.path, edge, "commands").unwrap();
    undo(&w.path).unwrap();
    let before = content(&w.path);
    let labels = history_labels(&w.path).unwrap();
    assert_eq!(labels.undo_label.as_deref(), Some("Create Node Fenwick"));
    assert_eq!(
        labels.redo_label.as_deref(),
        Some("Rename Edge to commands")
    );

    same();

    assert_eq!(content(&w.path), before);
    assert_eq!(
        history_labels(&w.path).unwrap(),
        labels,
        "no step, and redo is kept"
    );
    redo(&w.path).unwrap();
    assert_eq!(get_edge(&w.path, edge).unwrap().predicate, "commands");
    undo(&w.path).unwrap();
    undo(&w.path).unwrap();
}

#[test]
fn setting_the_known_by_an_edge_already_has_records_no_step_and_keeps_redo() {
    let (w, edge) = rules();
    for (saved, same) in [
        (everyone(), everyone()),
        // What the scope drops is not a difference.
        (everyone(), choice(KnownByScope::Everyone, true, &[w.silas])),
        (nobody(), nobody()),
        (nobody(), choice(KnownByScope::Nobody, true, &[w.silas])),
        (only(&[w.silas]), only(&[w.silas])),
        // Nor are the order of the knowers and a repeat.
        (
            hidden_by(&[w.silas, w.ysra]),
            hidden_by(&[w.ysra, w.silas, w.ysra]),
        ),
    ] {
        let known = set_edge_known_by(&w.path, edge, saved).unwrap();
        assert_no_step(&w, edge, || {
            let returned = set_edge_known_by(&w.path, edge, same.clone()).unwrap();
            assert_eq!(returned, known, "it still answers with the Known by");
        });
    }
}

#[test]
fn setting_the_audiences_an_edge_already_has_records_no_step_and_keeps_redo() {
    let (w, edge) = rules();
    for ids in [vec![], vec![w.silas, w.ysra]] {
        set_edge_audiences(&w.path, edge, &ids).unwrap();
        assert_no_step(&w, edge, || {
            let nodes = set_edge_audiences(&w.path, edge, &ids).unwrap();
            assert_eq!(nodes.iter().map(|n| n.id).collect::<Vec<_>>(), ids);
        });
    }
}

#[test]
fn undoing_the_delete_of_an_edge_brings_its_known_by_back() {
    let (w, edge) = rules();
    for sent in [hidden_by(&[w.silas]), nobody()] {
        let known = set_edge_known_by(&w.path, edge, sent).unwrap();
        world_engine::delete_edge(&w.path, edge).unwrap();
        undo(&w.path).unwrap();
        assert_eq!(known_by(&w.path, edge), known);
    }
}

// ---- View as -----------------------------------------------------------------------------------

#[test]
fn an_edge_known_to_nobody_is_hidden_from_every_audience_and_the_dm_sees_it() {
    let (w, edge) = rules();
    set_edge_known_by(&w.path, edge, nobody()).unwrap();

    assert_eq!(viewers(&w.path, edge), [] as [i64; 0]);
    // Not even its own ends know it.
    for audience in [w.duke, w.guard, w.silas] {
        let filter = as_known_to(audience);
        assert!(graph_edges(&w.path, w.duke, filter).is_empty());
        assert!(tree_edges(&w.path, filter).is_empty());
        let hidden = hidden_in_view(&w.path, filter).unwrap();
        assert_eq!(hidden.edge_ids, [edge]);
        assert_eq!(
            hidden.node_ids,
            [w.guard, w.duke],
            "their only Edge is hidden"
        );
        let unplaced = list_unplaced(&w.path, 0, filter).unwrap();
        assert!(unplaced
            .nodes
            .iter()
            .all(|n| n.id != w.guard && n.id != w.duke));
    }
    let dm = graph_edges(&w.path, w.duke, EdgeFilter::default());
    assert_eq!(dm.iter().map(|e| e.id).collect::<Vec<_>>(), [edge]);
}

#[test]
fn an_edge_for_only_these_with_no_knower_left_in_the_file_is_hidden_from_every_audience() {
    // No command makes such an Edge, but a damaged or edited file can hold one. It must not read as known to everyone.
    for sent in [only, hidden_by] {
        let (w, edge) = rules();
        set_edge_known_by(&w.path, edge, sent(&[w.silas])).unwrap();
        open(&w.path)
            .execute("DELETE FROM edge_audiences", [])
            .unwrap();
        // A write by the engine moves the revision, so no answer comes from a graph read before the change.
        create_node(&w.path, "Fenwick").unwrap();

        assert_eq!(viewers(&w.path, edge), [] as [i64; 0]);
        for audience in [w.duke, w.guard, w.silas] {
            let filter = as_known_to(audience);
            assert!(graph_edges(&w.path, w.duke, filter).is_empty());
            assert!(tree_edges(&w.path, filter).is_empty());
            let hidden = hidden_in_view(&w.path, filter).unwrap();
            assert_eq!(hidden.edge_ids, [edge]);
            assert_eq!(hidden.node_ids, [w.guard, w.duke]);
        }
        let dm = graph_edges(&w.path, w.duke, EdgeFilter::default());
        assert_eq!(dm.iter().map(|e| e.id).collect::<Vec<_>>(), [edge]);
    }
}

#[test]
fn hiding_a_fact_does_not_change_who_sees_it() {
    let (w, edge) = rules();
    for sent in [only(&[w.silas]), hidden_by(&[w.silas])] {
        set_edge_known_by(&w.path, edge, sent).unwrap();
        assert_eq!(viewers(&w.path, edge), [w.silas]);
    }
    set_edge_known_by(&w.path, edge, everyone()).unwrap();
    assert_public(&w.path, edge);
}

#[test]
fn view_as_says_the_level_of_every_edge_it_shows() {
    // Only the DM uses the app, so a level is not hidden from the DM who views as somebody.
    let (w, edge) = rules();
    let inside = create_edge(&w.path, w.guard, w.mill, "camps in", true)
        .unwrap()
        .id;
    let drawn = |filter| {
        [
            ("the graph", graph_edges(&w.path, w.duke, filter)),
            ("the Tree", tree_edges(&w.path, filter)),
        ]
    };
    for (sent, level) in [
        (everyone(), KnownByLevel::Public),
        (only(&[w.silas]), KnownByLevel::LittleKnown),
        (hidden_by(&[w.silas]), KnownByLevel::Secret),
    ] {
        for id in [edge, inside] {
            set_edge_known_by(&w.path, id, sent.clone()).unwrap();
        }
        for (what, edges) in drawn(as_known_to(w.silas)) {
            assert!(edges.iter().any(|e| e.id == inside), "{what} draws it");
            assert!(
                edges.iter().all(|e| e.level == Some(level)),
                "{what}: {edges:?}"
            );
        }
    }
    // Nobody knows an Unknown Edge. It is drawn only when Ghosted asks for the DM's answer, which has its level.
    for id in [edge, inside] {
        set_edge_known_by(&w.path, id, nobody()).unwrap();
    }
    for (what, edges) in drawn(as_known_to(w.silas)) {
        assert_eq!(edges, [], "{what}");
    }
    for (what, edges) in drawn(EdgeFilter::default()) {
        assert!(!edges.is_empty(), "{what}");
        assert!(
            edges.iter().all(|e| e.level == Some(KnownByLevel::Unknown)),
            "{what}: {edges:?}"
        );
    }
}

#[test]
fn view_as_says_the_level_a_secret_link_has_from_its_secret() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    for (sent, level) in [
        (everyone(), KnownByLevel::Public),
        (only(&[w.silas]), KnownByLevel::LittleKnown),
        (hidden_by(&[w.silas]), KnownByLevel::Secret),
    ] {
        let mut list = entries(&w.path, w.duke);
        list[0].known_by = sent;
        w.save(list);

        let edges = graph_edges(&w.path, w.duke, as_known_to(w.silas));
        let seen: Vec<_> = edges.iter().map(|e| (e.id, e.level)).collect();
        assert_eq!(seen, [(link, Some(level))]);
    }
}

// ---- secret links ------------------------------------------------------------------------------

#[test]
fn a_secret_link_takes_its_known_by_from_its_secrets() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);

    let known = known_by(&w.path, link);
    assert_eq!(known.scope, KnownByScope::Some);
    assert_eq!(ids(&known), [w.silas]);
    assert_eq!(known.level, KnownByLevel::Secret);

    let mut list = as_list(&w.path, w.duke);
    list[0].knower_ids = vec![];
    w.write(w.duke, "", list);
    let known = known_by(&w.path, link);
    assert_eq!(known.scope, KnownByScope::Nobody);
    assert_eq!(known.level, KnownByLevel::Unknown);
    assert_eq!(
        get_edge(&w.path, link).unwrap().level,
        Some(KnownByLevel::Unknown)
    );
}

#[test]
fn a_secret_link_refuses_a_known_by_of_its_own_and_nothing_changes() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    clear_undo_history(&w.path);
    let before = content(&w.path);

    for sent in [everyone(), only(&[w.ysra]), hidden_by(&[w.silas]), nobody()] {
        let refused = set_edge_known_by(&w.path, link, sent).unwrap_err();
        assert!(
            matches!(refused, EngineError::SecretEdge { edge_id, .. } if edge_id == link),
            "{refused:?}"
        );
    }

    assert_eq!(content(&w.path), before);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

#[test]
fn an_edge_that_becomes_a_secret_link_and_opens_again_is_known_to_everyone() {
    // The Edge holds no Known by of its own while it is a link, so the old one must not come back.
    let limits: [fn(&[i64]) -> KnownByContent; 3] = [hidden_by, only, |_: &[i64]| nobody()];
    for limited in limits {
        let w = cards();
        let text = format!("Serves {}.", w.at(w.guard));
        w.write(w.duke, &text, vec![]);
        let link = w.link(w.duke, w.guard);
        set_edge_known_by(&w.path, link, limited(&[w.ysra])).unwrap();

        w.write(w.duke, "", vec![secret(&text, &[w.silas])]);
        assert_known_by(&w.path, link, &[w.silas]);

        w.write(w.duke, &text, vec![]);
        assert_public(&w.path, link);
    }
}

// ---- the older ways to say who knows an Edge ---------------------------------------------------

#[test]
fn the_old_operation_says_everyone_with_an_empty_list_and_only_these_with_any_other() {
    let (w, edge) = rules();
    set_edge_known_by(&w.path, edge, hidden_by(&[w.ysra])).unwrap();

    set_edge_audiences(&w.path, edge, &[w.silas]).unwrap();
    let known = known_by(&w.path, edge);
    assert_eq!(known.level, KnownByLevel::LittleKnown, "not hidden");
    assert_eq!(ids(&known), [w.silas]);

    set_edge_known_by(&w.path, edge, nobody()).unwrap();
    set_edge_audiences(&w.path, edge, &[]).unwrap();
    assert_public(&w.path, edge);
}

#[test]
fn the_old_list_keeps_an_edge_nobody_knows_apart_from_one_everyone_knows() {
    let (w, edge) = rules();
    assert_eq!(edge_audiences_of_node(&w.path, w.duke).unwrap(), []);

    set_edge_known_by(&w.path, edge, nobody()).unwrap();

    let listed = edge_audiences_of_node(&w.path, w.duke).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].edge_id, edge);
    assert_eq!(listed[0].audiences, []);
}

#[test]
fn an_edge_accepted_by_the_title_of_its_audience_is_little_known_or_public() {
    let w = cards();
    let accept = |titled: Option<&str>| {
        accept_session_edge(&w.path, w.duke, w.guard, "funds", titled)
            .unwrap()
            .id
    };
    for edge in [accept(Some("silas quint")), accept(Some("SILAS QUINT"))] {
        let known = known_by(&w.path, edge);
        assert_eq!(known.scope, KnownByScope::Some);
        assert_eq!(ids(&known), [w.silas]);
        assert_eq!(known.level, KnownByLevel::LittleKnown);
        assert_eq!(viewers(&w.path, edge), [w.silas]);
    }
    assert_public(&w.path, accept(None));
}

#[test]
fn deleting_one_of_the_knowers_leaves_the_rest_and_deleting_the_last_leaves_nobody() {
    let (w, edge) = rules();
    set_edge_known_by(&w.path, edge, hidden_by(&[w.silas, w.ysra])).unwrap();

    delete_node(&w.path, w.silas).unwrap();

    let known = known_by(&w.path, edge);
    assert_eq!(ids(&known), [w.ysra]);
    assert_eq!(known.level, KnownByLevel::Secret);

    delete_node(&w.path, w.ysra).unwrap();

    assert_known(&w.path, edge, &nobody());
}
