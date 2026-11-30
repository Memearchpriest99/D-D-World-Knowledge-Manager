//! Containment Edges (ADR 0015, 0016): loops are refused, shortcuts allowed, and the flag can be set and cleared.
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use world_engine::{
    create_edge, create_node, create_world, edges_of_node, get_edge, open_world,
    set_edge_containment, EngineError,
};

fn new_world(dir: &Path) -> PathBuf {
    let path = dir.join("campaign.world");
    create_world(&path, "Eldermarch").expect("world should be created");
    path
}

#[test]
fn a_containment_edge_that_would_close_a_direct_loop_is_refused_and_nothing_is_saved() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let sapphire = create_node(&path, "The Sapphire Empire").unwrap().id;
    let harasia = create_node(&path, "Harasia").unwrap().id;
    // Harasia is located in the Empire (child to container).
    create_edge(&path, harasia, sapphire, "located in", true).unwrap();

    let err = create_edge(&path, sapphire, harasia, "located in", true).unwrap_err();

    assert!(
        matches!(err, EngineError::ContainmentLoop { .. }),
        "got {err:?}"
    );
    assert_eq!(edges_of_node(&path, sapphire).unwrap().len(), 1);
}

#[test]
fn a_containment_edge_that_would_close_a_chained_loop_is_refused() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let eldermarch = create_node(&path, "Eldermarch").unwrap().id;
    let harasia = create_node(&path, "Harasia").unwrap().id;
    let keep = create_node(&path, "Harasian Keep").unwrap().id;
    create_edge(&path, harasia, eldermarch, "located in", true).unwrap();
    create_edge(&path, keep, harasia, "located in", true).unwrap();

    let err = create_edge(&path, eldermarch, keep, "located in", true).unwrap_err();

    assert!(
        matches!(err, EngineError::ContainmentLoop { .. }),
        "got {err:?}"
    );
    assert_eq!(edges_of_node(&path, eldermarch).unwrap().len(), 1);
}

#[test]
fn a_node_cannot_be_contained_by_itself() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let inn = create_node(&path, "The Old Inn").unwrap().id;

    let err = create_edge(&path, inn, inn, "located in", true).unwrap_err();

    assert!(
        matches!(err, EngineError::ContainmentLoop { .. }),
        "got {err:?}"
    );
    assert!(edges_of_node(&path, inn).unwrap().is_empty());
}

#[test]
fn a_shortcut_containment_is_allowed_but_the_contained_node_cannot_contain_its_containers() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let a = create_node(&path, "Eldermarch").unwrap().id;
    let b = create_node(&path, "Harasia").unwrap().id;
    let c = create_node(&path, "Harasian Keep").unwrap().id;
    create_edge(&path, b, a, "located in", true).unwrap();
    create_edge(&path, c, b, "located in", true).unwrap();

    // A contains C directly as well as through B: a shortcut, not a loop.
    create_edge(&path, c, a, "located in", true).expect("a shortcut containment is allowed");

    assert!(matches!(
        create_edge(&path, a, c, "contains", true).unwrap_err(),
        EngineError::ContainmentLoop { .. }
    ));
    assert!(matches!(
        create_edge(&path, b, c, "contains", true).unwrap_err(),
        EngineError::ContainmentLoop { .. }
    ));
}

#[test]
fn plain_links_may_point_both_ways_because_only_containment_is_acyclic() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let king = create_node(&path, "King Aldric").unwrap().id;
    let hand = create_node(&path, "The Red Hand").unwrap().id;
    create_edge(&path, king, hand, "secretly funds", false).unwrap();

    create_edge(&path, hand, king, "opposes", false).expect("a plain link may close a cycle");
}

#[test]
fn a_plain_link_can_be_turned_into_containment_and_back_and_the_flag_persists() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let keep = create_node(&path, "Harasian Keep").unwrap().id;
    let harasia = create_node(&path, "Harasia").unwrap().id;
    let id = create_edge(&path, keep, harasia, "is seat of", false)
        .unwrap()
        .id;

    let on = set_edge_containment(&path, id, true).expect("flipping to containment should succeed");
    assert!(on.containment);
    open_world(&path).unwrap();
    assert!(
        get_edge(&path, id).unwrap().containment,
        "the flag survives reopening"
    );

    let off = set_edge_containment(&path, id, false).unwrap();
    assert!(!off.containment);
    assert!(!get_edge(&path, id).unwrap().containment);
    assert_eq!(off.source, keep, "flipping never reverses the Edge");
    assert_eq!(off.target, harasia);
}

#[test]
fn flipping_a_plain_link_to_containment_is_refused_when_it_would_close_a_loop() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let eldermarch = create_node(&path, "Eldermarch").unwrap().id;
    let harasia = create_node(&path, "Harasia").unwrap().id;
    create_edge(&path, harasia, eldermarch, "located in", true).unwrap();
    let id = create_edge(&path, eldermarch, harasia, "borders", false)
        .unwrap()
        .id;

    let err = set_edge_containment(&path, id, true).unwrap_err();

    assert!(
        matches!(err, EngineError::ContainmentLoop { .. }),
        "got {err:?}"
    );
    assert!(
        !get_edge(&path, id).unwrap().containment,
        "the flag is unchanged"
    );
}

#[test]
fn setting_a_missing_edge_says_so() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());

    assert!(matches!(
        set_edge_containment(&path, 42, true).unwrap_err(),
        EngineError::EdgeNotFound(42)
    ));
}

#[test]
fn a_refused_containment_edge_says_why_in_words_and_names_both_nodes() {
    let dir = tempdir().unwrap();
    let path = new_world(dir.path());
    let alder = create_node(&path, "Alder").unwrap().id;
    let birch = create_node(&path, "Birch").unwrap().id;
    create_edge(&path, alder, birch, "located in", true).unwrap();

    let err = create_edge(&path, birch, alder, "located in", true).unwrap_err();

    let text = err.to_string();
    assert!(
        text.contains("\"Birch\"") && text.contains("\"Alder\""),
        "the refusal names both Nodes: {text}"
    );
    assert!(
        text.contains("close a loop"),
        "the refusal says why: {text}"
    );
    assert!(
        text.contains("Nothing was saved"),
        "the refusal says nothing changed: {text}"
    );
}
