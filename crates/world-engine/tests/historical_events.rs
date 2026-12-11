//! Session Log conversion to a Historical Event and dismissed proposals: one undo step, and dismissals survive reopening.

use std::path::{Path, PathBuf};

use tempfile::{tempdir, TempDir};
use world_engine::{
    create_historical_event, create_node, create_world, dismiss_proposal, edges_of_node, get_node,
    history_labels, list_labels, list_nodes, open_world, redo, session_proposals, set_node_labels,
    set_node_text, undo, world_revision, EdgeDirection, EngineError, TextField,
    HISTORICAL_EVENT_LABEL,
};

struct World {
    _dir: TempDir,
    path: PathBuf,
    a: i64,
    b: i64,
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

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    let session = create_node(&path, "The Night of Ash").unwrap().id;
    set_node_labels(&path, session, &[label_id(&path, "Session Log")]).unwrap();
    set_node_text(
        &path,
        session,
        TextField::Hook,
        "The party fled the burning gate.",
        None,
    )
    .unwrap();
    set_node_text(
        &path,
        session,
        TextField::Trait(0),
        &format!(
            "{} and {}",
            mention(a, "Harasia"),
            mention(b, "The Sapphire Empire")
        ),
        None,
    )
    .unwrap();
    World {
        _dir: dir,
        path,
        a,
        b,
        session,
    }
}

fn convert_offered(w: &World) -> bool {
    session_proposals(&w.path, w.session)
        .unwrap()
        .convert
        .is_some()
}

fn dismissed_pair(w: &World) -> String {
    session_proposals(&w.path, w.session).unwrap().bullets[0].new_edges[0]
        .fingerprint
        .clone()
}

#[test]
fn converting_a_session_makes_a_historical_event_with_its_title_hook_and_edges() {
    let w = world();

    let made = create_historical_event(&w.path, w.session, None).unwrap();

    assert_eq!(made.node.title, "The Night of Ash");
    assert_eq!(made.node.hook, "The party fled the burning gate.");
    let labels: Vec<&str> = made.node.labels.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(labels, vec![HISTORICAL_EVENT_LABEL]);
    let event = made.node.id;
    let involved: Vec<(i64, i64, &str)> = made
        .edges
        .iter()
        .filter(|e| e.predicate == "involved in")
        .map(|e| (e.source, e.target, "involved"))
        .collect();
    assert!(
        involved.contains(&(w.a, event, "involved"))
            && involved.contains(&(w.b, event, "involved")),
        "{involved:?}"
    );
    assert_eq!(involved.len(), 2, "one involved-in Edge per mentioned Node");
    let recorded = made
        .edges
        .iter()
        .find(|e| e.predicate == "recorded in")
        .expect("a link back to the log");
    assert_eq!((recorded.source, recorded.target), (event, w.session));
    for e in &made.edges {
        assert!(!e.containment && e.time_state == world_engine::TimeState::Current);
        assert_eq!(e.certainty, world_engine::Certainty::Canon);
    }
    let on_a = edges_of_node(&w.path, w.a).unwrap();
    assert!(on_a.iter().any(|n| n.other_id == event
        && n.direction == EdgeDirection::Outgoing
        && n.edge.predicate == "involved in"));
}

#[test]
fn a_custom_title_replaces_the_session_title() {
    let w = world();

    let made = create_historical_event(&w.path, w.session, Some("The Fall of Harasia")).unwrap();

    assert_eq!(made.node.title, "The Fall of Harasia");
}

#[test]
fn converting_is_one_undo_step_and_undo_and_redo_bring_the_event_and_its_edges_back() {
    let w = world();
    let before_nodes = list_nodes(&w.path).unwrap().len();
    let made = create_historical_event(&w.path, w.session, None).unwrap();
    let event = made.node.id;
    let edge_count = made.edges.len();
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label.as_deref(),
        Some("Convert session to Historical Event")
    );

    undo(&w.path).unwrap();

    assert_eq!(
        list_nodes(&w.path).unwrap().len(),
        before_nodes,
        "the event is gone"
    );
    assert!(matches!(
        get_node(&w.path, event),
        Err(EngineError::NodeNotFound(_))
    ));
    assert!(edges_of_node(&w.path, w.a)
        .unwrap()
        .iter()
        .all(|n| n.other_id != event));

    redo(&w.path).unwrap();

    let back = get_node(&w.path, event).expect("redo brings the event back under the same id");
    assert_eq!(back.title, "The Night of Ash");
    let restored = edges_of_node(&w.path, w.a)
        .unwrap()
        .into_iter()
        .filter(|n| n.other_id == event)
        .count();
    assert_eq!(restored, 1);
    assert_eq!(edge_count, 3);
}

#[test]
fn the_convert_proposal_disappears_once_the_event_exists_and_returns_when_undone() {
    let w = world();
    assert!(convert_offered(&w));

    create_historical_event(&w.path, w.session, None).unwrap();
    assert!(
        !convert_offered(&w),
        "the log already has its Historical Event"
    );

    undo(&w.path).unwrap();
    assert!(convert_offered(&w));
}

#[test]
fn a_session_log_converts_once_and_only_session_logs_convert() {
    let w = world();
    create_historical_event(&w.path, w.session, None).unwrap();

    let again = create_historical_event(&w.path, w.session, None).unwrap_err();
    assert!(
        matches!(again, EngineError::AlreadyConverted(id) if id == w.session),
        "got {again:?}"
    );
    let not_log = create_historical_event(&w.path, w.a, None).unwrap_err();
    assert!(
        matches!(not_log, EngineError::NotSessionLog(id) if id == w.a),
        "got {not_log:?}"
    );
}

#[test]
fn a_dismissed_proposal_stays_dismissed_after_the_world_is_reopened() {
    let w = world();
    let fingerprint = dismissed_pair(&w);

    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();
    open_world(&w.path).unwrap();

    let p = session_proposals(&w.path, w.session).unwrap();
    assert!(p
        .bullets
        .iter()
        .all(|g| g.new_edges.iter().all(|e| e.fingerprint != fingerprint)));
}

#[test]
fn dismissing_is_undoable_and_dismissing_twice_changes_nothing() {
    let w = world();
    let fingerprint = dismissed_pair(&w);
    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();
    let after_first = world_revision(&w.path).unwrap();
    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();
    assert_eq!(
        world_revision(&w.path).unwrap(),
        after_first,
        "a repeated dismissal is not a change"
    );
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label.as_deref(),
        Some("Dismiss proposal")
    );

    undo(&w.path).unwrap();
    assert_eq!(
        dismissed_pair(&w),
        fingerprint,
        "undo brings the proposal back"
    );

    redo(&w.path).unwrap();
    assert!(session_proposals(&w.path, w.session)
        .unwrap()
        .bullets
        .iter()
        .all(|g| g.new_edges.is_empty()));
}

#[test]
fn a_blank_fingerprint_is_refused() {
    let w = world();
    let err = dismiss_proposal(&w.path, w.session, "   ").unwrap_err();
    assert!(
        matches!(err, EngineError::InvalidFingerprint),
        "got {err:?}"
    );
}

#[test]
fn a_convert_dismissal_hides_the_conversion_until_undone() {
    let w = world();
    let fingerprint = session_proposals(&w.path, w.session)
        .unwrap()
        .convert
        .unwrap()
        .fingerprint;

    dismiss_proposal(&w.path, w.session, &fingerprint).unwrap();

    assert!(!convert_offered(&w));

    undo(&w.path).unwrap();

    assert!(
        convert_offered(&w),
        "undoing the dismissal brings the conversion back"
    );
}

// --- H03: "recorded in" is matched ignoring case ---

fn set_recorded_in_predicate(w: &World, predicate: &str) {
    let event = list_nodes(&w.path)
        .unwrap()
        .into_iter()
        .find(|n| n.title == "The Night of Ash" && n.id != w.session)
        .unwrap();
    let edge = edges_of_node(&w.path, event.id)
        .unwrap()
        .into_iter()
        .find(|e| e.other_id == w.session)
        .unwrap();
    world_engine::rename_edge(&w.path, edge.edge.id, predicate).unwrap();
}

#[test]
fn a_recorded_in_edge_in_other_case_still_hides_convert_and_blocks_a_second_conversion() {
    let w = world();
    create_historical_event(&w.path, w.session, None).unwrap();
    set_recorded_in_predicate(&w, "Recorded In");

    assert!(!convert_offered(&w), "Convert stays hidden");
    assert!(matches!(
        create_historical_event(&w.path, w.session, None),
        Err(EngineError::AlreadyConverted(_))
    ));
}

#[test]
fn a_hand_made_recorded_in_edge_from_a_node_without_the_event_label_does_not_hide_convert() {
    let w = world();
    let plain = create_node(&w.path, "Plain Node").unwrap().id;
    world_engine::create_edge(&w.path, plain, w.session, "recorded in", false).unwrap();

    assert!(convert_offered(&w));
    assert!(create_historical_event(&w.path, w.session, None).is_ok());
}
