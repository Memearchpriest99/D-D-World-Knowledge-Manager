//! Onboarding Proposals (ADR 0009, 0014): accepting one goes through the shared write path as one undo
//! step, links resolve to Nodes already in the World, and the compact graph summary takes a Node subset.
use std::path::PathBuf;

use tempfile::{tempdir, TempDir};
use world_engine::{
    accept_node_proposal, create_edge, create_node, create_world, edges_of_node, graph_summary,
    history_labels, list_labels, list_nodes, redo, set_node_labels, undo, update_node,
    world_revision, EngineError, NodeContent, NodeProposal, ProposedLink,
};

struct World {
    _dir: TempDir,
    path: PathBuf,
    empire: i64,
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Onboarding.world");
    create_world(&path, "Onboarding").unwrap();
    let empire = create_node(&path, "The Sapphire Empire").unwrap().id;
    World {
        _dir: dir,
        path,
        empire,
    }
}

fn harasia() -> NodeProposal {
    NodeProposal {
        title: "Harasia".into(),
        label: Some("city".into()),
        hook: "A port city of glass towers.".into(),
        traits: vec!["Ruled by a merchant council".into(), "  ".into()],
        links: vec![ProposedLink {
            predicate: "located in".into(),
            target: "the sapphire empire".into(),
            containment: true,
        }],
    }
}

#[test]
fn accepting_a_proposal_creates_the_node_its_label_and_its_links_as_one_undo_step() {
    let w = world();
    let before = list_nodes(&w.path).unwrap();

    let accepted = accept_node_proposal(&w.path, &harasia()).unwrap();

    let node = &accepted.node;
    assert_eq!(node.title, "Harasia");
    assert_eq!(node.hook, "A port city of glass towers.");
    assert_eq!(node.traits, vec!["Ruled by a merchant council".to_string()]);
    let labels: Vec<&str> = node.labels.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        labels,
        vec!["City"],
        "the label matches the catalogue ignoring case"
    );
    assert_eq!(accepted.edges.len(), 1);
    let edge = &accepted.edges[0];
    assert_eq!((edge.source, edge.target), (node.id, w.empire));
    assert_eq!(edge.predicate, "located in");
    assert!(edge.containment);
    assert!(accepted.skipped_links.is_empty());
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label.as_deref(),
        Some("Accept proposal Harasia")
    );

    undo(&w.path).unwrap();
    assert_eq!(
        list_nodes(&w.path).unwrap(),
        before,
        "one undo takes the whole proposal back"
    );
    assert!(edges_of_node(&w.path, w.empire).unwrap().is_empty());

    redo(&w.path).unwrap();
    assert_eq!(list_nodes(&w.path).unwrap().len(), before.len() + 1);
    assert_eq!(edges_of_node(&w.path, w.empire).unwrap().len(), 1);
}

#[test]
fn a_label_not_in_the_catalogue_is_created_and_undone_with_the_proposal() {
    let w = world();
    let labels_before = list_labels(&w.path).unwrap();
    let proposal = NodeProposal {
        label: Some("Sky Island".into()),
        links: vec![],
        ..harasia()
    };

    let accepted = accept_node_proposal(&w.path, &proposal).unwrap();
    assert_eq!(accepted.node.labels[0].name, "Sky Island");
    assert_eq!(list_labels(&w.path).unwrap().len(), labels_before.len() + 1);

    undo(&w.path).unwrap();
    assert_eq!(list_labels(&w.path).unwrap(), labels_before);
}

#[test]
fn a_link_to_a_node_that_is_not_in_the_world_is_skipped_and_reported() {
    let w = world();
    let proposal = NodeProposal {
        links: vec![
            ProposedLink {
                predicate: "rivals".into(),
                target: "The Ember Court".into(),
                containment: false,
            },
            ProposedLink {
                predicate: "trades with".into(),
                target: "The Sapphire Empire".into(),
                containment: false,
            },
        ],
        ..harasia()
    };

    let accepted = accept_node_proposal(&w.path, &proposal).unwrap();

    assert_eq!(accepted.skipped_links, vec!["The Ember Court".to_string()]);
    assert_eq!(accepted.edges.len(), 1);
    assert_eq!(accepted.edges[0].predicate, "trades with");
}

#[test]
fn an_invalid_proposal_writes_nothing() {
    let w = world();
    let revision = world_revision(&w.path).unwrap();
    let nodes = list_nodes(&w.path).unwrap();

    let blank = NodeProposal {
        title: "  ".into(),
        ..harasia()
    };
    assert!(matches!(
        accept_node_proposal(&w.path, &blank),
        Err(EngineError::InvalidTitle)
    ));
    let long_hook = NodeProposal {
        hook: "x".repeat(201),
        ..harasia()
    };
    assert!(matches!(
        accept_node_proposal(&w.path, &long_hook),
        Err(EngineError::HookTooLong { .. })
    ));
    let no_predicate = NodeProposal {
        links: vec![ProposedLink {
            predicate: " ".into(),
            target: "The Sapphire Empire".into(),
            containment: false,
        }],
        ..harasia()
    };
    assert!(matches!(
        accept_node_proposal(&w.path, &no_predicate),
        Err(EngineError::InvalidPredicate)
    ));

    assert_eq!(world_revision(&w.path).unwrap(), revision);
    assert_eq!(list_nodes(&w.path).unwrap(), nodes);
}

#[test]
fn the_graph_summary_lists_accepted_nodes_and_edges_without_secrets() {
    let w = world();
    let accepted = accept_node_proposal(&w.path, &harasia()).unwrap();
    let hidden = create_node(&w.path, "The Hidden Vault").unwrap().id;
    update_node(
        &w.path,
        hidden,
        NodeContent {
            title: "The Hidden Vault".into(),
            hook: "A vault under the harbour.".into(),
            traits: vec![],
            secrets: "The council stole the crown jewels".into(),
        },
        None,
    )
    .unwrap();

    let summary = graph_summary(&w.path, None).unwrap();
    let titles: Vec<&str> = summary.nodes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(
        titles,
        vec!["The Sapphire Empire", "Harasia", "The Hidden Vault"]
    );
    assert_eq!(summary.edges.len(), 1);
    let text = summary.to_text();
    assert!(
        text.contains("Harasia [City]: A port city of glass towers."),
        "{text}"
    );
    assert!(
        text.contains("Harasia located in The Sapphire Empire"),
        "{text}"
    );
    assert!(
        !text.contains("crown jewels"),
        "secrets stay out of the summary: {text}"
    );
    assert_eq!(accepted.node.title, "Harasia");
}

#[test]
fn the_graph_summary_of_a_subset_keeps_only_those_nodes_and_the_edges_between_them() {
    let w = world();
    let a = create_node(&w.path, "Harasia").unwrap().id;
    let b = create_node(&w.path, "Lord Veyl").unwrap().id;
    create_edge(&w.path, a, w.empire, "located in", true).unwrap();
    create_edge(&w.path, b, a, "rules", false).unwrap();
    let label = list_labels(&w.path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Person")
        .unwrap()
        .id;
    set_node_labels(&w.path, b, &[label]).unwrap();

    let summary = graph_summary(&w.path, Some(&[a, b])).unwrap();

    let titles: Vec<&str> = summary.nodes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles, vec!["Harasia", "Lord Veyl"]);
    assert_eq!(summary.edges.len(), 1);
    assert_eq!(summary.edges[0].predicate, "rules");
    assert!(summary.to_text().contains("Lord Veyl [Person]"));
}

#[test]
fn an_empty_world_summarises_as_nothing_accepted_yet() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Empty.world");
    create_world(&path, "Empty").unwrap();

    let summary = graph_summary(&path, None).unwrap();

    assert!(summary.nodes.is_empty());
    assert_eq!(summary.to_text(), "Nothing has been accepted yet.");
}

#[test]
fn a_summary_subset_naming_a_missing_node_is_refused() {
    let w = world();
    assert!(matches!(
        graph_summary(&w.path, Some(&[w.empire, 9999])),
        Err(EngineError::NodeNotFound(9999))
    ));
}
