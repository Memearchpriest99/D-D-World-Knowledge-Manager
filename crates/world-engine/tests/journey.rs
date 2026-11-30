//! End-to-end journey through the same World Engine commands the UI calls (src-tauri is a thin
//! pass-through): create a World, add Nodes, link them (Edge, Tab child, @mention), navigate the
//! canvas (re-centre the neighbourhood, search-and-jump), then re-open the file.
//! Desktop UI automation is covered by the manual checklist in docs/manual-smoke-checklist.txt.

use tempfile::tempdir;
use world_engine::{
    create_child_node, create_edge, create_node, create_world, list_nodes, neighbourhood,
    open_world, search_nodes, set_node_text, TextField, MENTION_PREDICATE,
};

#[test]
fn a_dm_builds_a_small_world_links_it_and_navigates_the_canvas() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("eldermarch.world");

    // Create World
    let info = create_world(&path, "Eldermarch").unwrap();
    assert_eq!(info.name, "Eldermarch");

    // Add Nodes
    let king = create_node(&path, "King Aldric").unwrap();
    let mire = create_node(&path, "Lord Mire").unwrap();
    let far_isles = create_node(&path, "The Far Isles").unwrap();
    assert!(king.stub, "a new Node with only a title is a Stub");
    assert_eq!(list_nodes(&path).unwrap().len(), 3);

    // Link: an Edge, a Tab child, and an @mention in the hook
    let funds = create_edge(&path, king.id, mire.id, "funds", false).unwrap();
    let keep = create_child_node(&path, mire.id, "Mire Keep", "is seat of", true).unwrap();
    assert_eq!(
        keep.edge.target, mire.id,
        "the Tab child is contained by its selected Node"
    );
    let mention_text = format!(
        "Rules from the keep, with @[Lord Mire](node:{}) as vassal.",
        mire.id
    );
    let change = set_node_text(&path, far_isles.id, TextField::Hook, &mention_text, None).unwrap();
    assert_eq!(
        change.created.len(),
        1,
        "one mention makes one default Edge"
    );
    assert_eq!(change.created[0].predicate, MENTION_PREDICATE);

    // Navigate the canvas: the focus is centred with its 1-hop neighbours
    let hood = neighbourhood(&path, king.id, 1).unwrap();
    let mut around_king: Vec<&str> = hood.nodes.iter().map(|n| n.node.title.as_str()).collect();
    around_king.sort();
    assert_eq!(around_king, vec!["King Aldric", "Lord Mire"]);
    assert_eq!(
        hood.edges.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![funds.id]
    );

    // Clicking Lord Mire re-centres the view; the Tab child is one hop further
    let recentred = neighbourhood(&path, mire.id, 2).unwrap();
    assert_eq!(recentred.focus_id, mire.id);
    let mut titles: Vec<&str> = recentred
        .nodes
        .iter()
        .map(|n| n.node.title.as_str())
        .collect();
    titles.sort();
    assert_eq!(
        titles,
        vec!["King Aldric", "Lord Mire", "Mire Keep", "The Far Isles"]
    );

    // Search-and-jump: the DM finds the Node by a partial title and centres on it
    let hits = search_nodes(&path, "far isl", None).unwrap();
    assert_eq!(hits.first().map(|h| h.id), Some(far_isles.id));

    // The World survives a close and re-open
    let reopened = open_world(&path).unwrap();
    assert_eq!(reopened.name, "Eldermarch");
    assert_eq!(
        list_nodes(&path).unwrap().len(),
        4,
        "three Nodes, one Tab child"
    );
    assert_eq!(neighbourhood(&path, king.id, 1).unwrap().nodes.len(), 2);
}
