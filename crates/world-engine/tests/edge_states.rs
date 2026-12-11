//! Edge Time State and Certainty (ADR 0004): independent fields, one undo step per command, unknown ids change nothing.

use std::path::PathBuf;

use tempfile::{tempdir, TempDir};
use world_engine::{
    create_edge, create_node, create_world, edges_of_node, get_edge, history_labels, redo,
    set_edge_certainty, set_edge_time_state, set_edges_certainty, set_edges_time_state, undo,
    world_revision, Certainty, EngineError, TimeState,
};

struct World {
    _dir: TempDir,
    path: PathBuf,
    a: i64,
    b: i64,
    c: i64,
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("states.world");
    create_world(&path, "States").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let c = create_node(&path, "Thornwall").unwrap().id;
    World {
        _dir: dir,
        path,
        a,
        b,
        c,
    }
}

fn undo_label(path: &std::path::Path) -> Option<String> {
    history_labels(path).unwrap().undo_label
}

#[test]
fn time_state_and_certainty_change_independently() {
    let w = world();
    let edge = create_edge(&w.path, w.a, w.b, "ruled", false).unwrap();
    assert_eq!(
        (edge.time_state, edge.certainty),
        (TimeState::Current, Certainty::Canon)
    );

    let past = set_edge_time_state(&w.path, edge.id, TimeState::Past).unwrap();
    assert_eq!(
        (past.time_state, past.certainty),
        (TimeState::Past, Certainty::Canon)
    );

    let rumored = set_edge_certainty(&w.path, edge.id, Certainty::Rumor).unwrap();
    assert_eq!(
        (rumored.time_state, rumored.certainty),
        (TimeState::Past, Certainty::Rumor)
    );

    let current = set_edge_time_state(&w.path, edge.id, TimeState::Current).unwrap();
    assert_eq!(
        (current.time_state, current.certainty),
        (TimeState::Current, Certainty::Rumor)
    );
    assert_eq!(
        get_edge(&w.path, edge.id).unwrap(),
        current,
        "the saved Edge is what the next read returns"
    );

    let canon = set_edge_certainty(&w.path, edge.id, Certainty::Canon).unwrap();
    assert_eq!(
        (canon.time_state, canon.certainty),
        (TimeState::Current, Certainty::Canon)
    );
}

#[test]
fn a_list_of_edges_changes_state_in_one_step_and_one_revision() {
    let w = world();
    let e1 = create_edge(&w.path, w.a, w.b, "ruled", false).unwrap().id;
    let e2 = create_edge(&w.path, w.a, w.c, "allied with", false)
        .unwrap()
        .id;
    let e3 = create_edge(&w.path, w.b, w.c, "borders", false).unwrap().id;
    let before = world_revision(&w.path).unwrap();

    let edges = set_edges_time_state(&w.path, &[e1, e2, e3], TimeState::Past).unwrap();

    assert_eq!(
        world_revision(&w.path).unwrap(),
        before + 1,
        "a list is one revision"
    );
    assert_eq!(
        edges.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![e1, e2, e3]
    );
    assert!(edges.iter().all(|e| e.time_state == TimeState::Past));
    assert_eq!(undo_label(&w.path).as_deref(), Some("Mark 3 Edges past"));

    undo(&w.path).unwrap();
    for id in [e1, e2, e3] {
        assert_eq!(
            get_edge(&w.path, id).unwrap().time_state,
            TimeState::Current
        );
    }
    assert_eq!(
        undo_label(&w.path).as_deref(),
        Some("Create Edge borders"),
        "the list was a single step"
    );

    redo(&w.path).unwrap();
    assert!(set_edges_certainty(&w.path, &[e1, e3], Certainty::Rumor).is_ok());
    assert_eq!(undo_label(&w.path).as_deref(), Some("Mark 2 Edges rumor"));
}

#[test]
fn an_unknown_id_fails_the_whole_call_and_changes_nothing() {
    let w = world();
    let e1 = create_edge(&w.path, w.a, w.b, "ruled", false).unwrap().id;
    let before = world_revision(&w.path).unwrap();

    let err = set_edges_time_state(&w.path, &[e1, 999], TimeState::Past).unwrap_err();
    assert!(matches!(err, EngineError::EdgeNotFound(999)), "got {err:?}");
    let err = set_edges_certainty(&w.path, &[999, e1], Certainty::Rumor).unwrap_err();
    assert!(matches!(err, EngineError::EdgeNotFound(999)), "got {err:?}");
    let err = set_edge_time_state(&w.path, 999, TimeState::Past).unwrap_err();
    assert!(matches!(err, EngineError::EdgeNotFound(999)), "got {err:?}");
    let err = set_edge_certainty(&w.path, 999, Certainty::Rumor).unwrap_err();
    assert!(matches!(err, EngineError::EdgeNotFound(999)), "got {err:?}");

    let edge = get_edge(&w.path, e1).unwrap();
    assert_eq!(
        (edge.time_state, edge.certainty),
        (TimeState::Current, Certainty::Canon)
    );
    assert_eq!(
        world_revision(&w.path).unwrap(),
        before,
        "a refused call does not move the revision"
    );
    assert_eq!(undo_label(&w.path).as_deref(), Some("Create Edge ruled"));
}

#[test]
fn setting_the_state_an_edge_already_has_is_not_a_step() {
    let w = world();
    let e1 = create_edge(&w.path, w.a, w.b, "ruled", false).unwrap().id;
    let before = world_revision(&w.path).unwrap();

    set_edge_time_state(&w.path, e1, TimeState::Current).unwrap();
    set_edge_certainty(&w.path, e1, Certainty::Canon).unwrap();
    set_edges_time_state(&w.path, &[e1], TimeState::Current).unwrap();

    assert_eq!(
        world_revision(&w.path).unwrap(),
        before,
        "no-op commands leave the revision alone"
    );
    assert_eq!(undo_label(&w.path).as_deref(), Some("Create Edge ruled"));
}

#[test]
fn a_list_step_changes_only_the_edges_that_differ() {
    let w = world();
    let e1 = create_edge(&w.path, w.a, w.b, "ruled", false).unwrap().id;
    let e2 = create_edge(&w.path, w.a, w.c, "allied with", false)
        .unwrap()
        .id;
    set_edge_time_state(&w.path, e2, TimeState::Past).unwrap();
    let before = world_revision(&w.path).unwrap();

    let edges = set_edges_time_state(&w.path, &[e1, e2], TimeState::Past).unwrap();

    assert!(edges.iter().all(|e| e.time_state == TimeState::Past));
    assert_eq!(world_revision(&w.path).unwrap(), before + 1);
    assert_eq!(
        undo_label(&w.path).as_deref(),
        Some("Mark Edge past"),
        "only one Edge changed"
    );
}

#[test]
fn an_empty_list_is_a_no_op() {
    let w = world();
    create_edge(&w.path, w.a, w.b, "ruled", false).unwrap();
    let before = world_revision(&w.path).unwrap();

    assert!(set_edges_time_state(&w.path, &[], TimeState::Past)
        .unwrap()
        .is_empty());
    assert_eq!(world_revision(&w.path).unwrap(), before);
}

#[test]
fn a_nodes_edge_list_shows_past_and_rumored_edges_whatever_the_canvas_filter() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    let funds = create_edge(&path, king, hand, "funds", false).unwrap().id;
    set_edge_time_state(&path, funds, TimeState::Past).unwrap();
    set_edge_certainty(&path, funds, Certainty::Rumor).unwrap();

    let listed = edges_of_node(&path, king).unwrap();

    assert_eq!(
        listed.len(),
        1,
        "the Node's Edge list is not filtered by the canvas"
    );
    assert_eq!(listed[0].edge.time_state, TimeState::Past);
    assert_eq!(listed[0].edge.certainty, Certainty::Rumor);
}

#[test]
fn the_two_time_state_words_parse_to_their_states() {
    use world_engine::TimeState;
    assert_eq!(TimeState::from_word("current").unwrap(), TimeState::Current);
    assert_eq!(TimeState::from_word("past").unwrap(), TimeState::Past);
}

#[test]
fn the_two_certainty_words_parse_to_their_states() {
    use world_engine::Certainty;
    assert_eq!(Certainty::from_word("canon").unwrap(), Certainty::Canon);
    assert_eq!(Certainty::from_word("rumor").unwrap(), Certainty::Rumor);
}

#[test]
fn an_unknown_time_state_word_is_refused_with_the_message_the_ui_shows() {
    use world_engine::TimeState;
    let refused = TimeState::from_word("future").unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Unknown Time State future: use current or past."
    );
}

#[test]
fn an_unknown_certainty_word_is_refused_with_the_message_the_ui_shows() {
    use world_engine::Certainty;
    let refused = Certainty::from_word("maybe").unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Unknown Certainty maybe: use canon or rumor."
    );
}
