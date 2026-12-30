//! The built-in Secret Label and who knows a secret Node (ADR 0034, secrets-and-knowers ticket 04). A Node is secret
//! while it carries the Label. Its Known by list is saved whole, an empty one means nobody, and it goes with the Label.
//! Undo is in `secret_label_undo.rs`, the upgrade in `secret_label_upgrade.rs`, and View as in `secret_views.rs`.
mod support;

use std::path::{Path, PathBuf};

use support::{add_secret, assert_sound, content, stored_node_knowers, use_temp_checkpoints};
use tempfile::{tempdir, TempDir};
use world_engine::{
    accept_session_edge, assign_label_to_tier, checkpoint_on_open, create_child_node, create_edge,
    create_historical_event, create_label, create_node, create_world, delete_label, delete_node,
    edges_of_node, get_node, history_labels, list_checkpoints, list_labels, list_needs_detail,
    list_nodes, list_nodes_with_label, list_stubs, list_tiers, node_deletion_impact,
    node_known_by_count, rename_label, restore_checkpoint, set_edge_audiences, set_node_knowers,
    set_node_labels, set_node_text, unassign_label_from_tier, update_node, world_revision,
    AudienceNode, EngineError, Node, NodeContent, RestoreChats, TextField, SECRET_LABEL,
};

/// A secret cult that Silas and Ysra know, and a public Duke.
struct World {
    _dir: TempDir,
    path: PathBuf,
    silas: i64,
    ysra: i64,
    duke: i64,
    cult: i64,
}

fn label(path: &Path, name: &str) -> i64 {
    list_labels(path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == name)
        .unwrap_or_else(|| panic!("no Label named {name}"))
        .id
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let node = |title: &str| create_node(&path, title).unwrap().id;
    let (silas, ysra, duke, cult) = (
        node("Silas Quint"),
        node("Lady Ysra"),
        node("Duke Perrin"),
        node("Cult of the Seven"),
    );
    let w = World {
        _dir: dir,
        path,
        silas,
        ysra,
        duke,
        cult,
    };
    w.set_labels(cult, &["Faction", SECRET_LABEL]);
    set_node_knowers(&w.path, cult, &[silas, ysra]).unwrap();
    w
}

impl World {
    fn set_labels(&self, node: i64, names: &[&str]) -> Node {
        let ids: Vec<i64> = names.iter().map(|n| label(&self.path, n)).collect();
        set_node_labels(&self.path, node, &ids).unwrap()
    }

    fn node(&self, id: i64) -> Node {
        get_node(&self.path, id).unwrap()
    }

    fn knowers(&self, id: i64) -> Vec<i64> {
        self.node(id).knowers.iter().map(|k| k.id).collect()
    }

    /// The cult is still secret, and still known by Silas and Ysra.
    fn assert_cult_unchanged(&self, after: &str) {
        assert!(self.node(self.cult).secret, "{after}");
        assert_eq!(
            stored_node_knowers(&self.path, self.cult),
            [self.silas, self.ysra],
            "{after}"
        );
    }
}

// ---- the Label ---------------------------------------------------------------------------------

#[test]
fn a_new_world_has_the_built_in_secret_label() {
    let w = world();
    assert_eq!(SECRET_LABEL, "Secret");
    let found: Vec<_> = list_labels(&w.path)
        .unwrap()
        .into_iter()
        .filter(|l| l.name.eq_ignore_ascii_case("secret"))
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Secret");
    assert!(found[0].builtin);
}

#[test]
fn the_secret_label_cannot_be_renamed_or_deleted_and_no_custom_label_takes_its_name() {
    let w = world();
    let secret = label(&w.path, SECRET_LABEL);
    let ruin = create_label(&w.path, "Ruin").unwrap().id;
    let before = content(&w.path);

    for refused in [
        rename_label(&w.path, secret, "Hidden").map(|_| ()),
        rename_label(&w.path, secret, "secret").map(|_| ()),
        delete_label(&w.path, secret),
    ] {
        assert!(
            matches!(refused, Err(EngineError::BuiltInLabel(_))),
            "{refused:?}"
        );
    }
    for name in ["Secret", "SECRET", " secret "] {
        let made = create_label(&w.path, name);
        assert!(
            matches!(made, Err(EngineError::DuplicateLabel(_))),
            "{made:?}"
        );
        let renamed = rename_label(&w.path, ruin, name);
        assert!(
            matches!(renamed, Err(EngineError::DuplicateLabel(_))),
            "{renamed:?}"
        );
    }

    assert_eq!(content(&w.path), before);
}

#[test]
fn a_node_is_secret_only_while_it_carries_the_label() {
    let w = world();
    assert!(!w.node(w.duke).secret);
    assert!(w.set_labels(w.duke, &["Person", "Secret"]).secret);
    assert!(w.node(w.duke).secret);
    assert!(!w.set_labels(w.duke, &["Person"]).secret);
    assert!(!w.node(w.duke).secret);

    // Holding a secret does not make the Node itself secret, nor does a Label that only contains the word.
    add_secret(&w.path, w.duke, 0, "He is a changeling.", &[]);
    create_label(&w.path, "Secret Society").unwrap();
    assert!(!w.set_labels(w.duke, &["Secret Society"]).secret);
}

// ---- who knows the Node ------------------------------------------------------------------------

#[test]
fn a_secret_node_starts_known_by_nobody() {
    let w = world();
    let marked = w.set_labels(w.duke, &["Secret"]);
    assert_eq!(marked.knowers, []);
    assert!(stored_node_knowers(&w.path, w.duke).is_empty());
}

#[test]
fn the_list_replaces_the_one_before_and_every_reader_carries_it() {
    let w = world();
    let saved = set_node_knowers(&w.path, w.cult, &[w.duke, w.silas, w.duke]).unwrap();

    // Lowest id first, each Node once, with the titles the card shows.
    let expected = [
        AudienceNode {
            id: w.silas,
            title: "Silas Quint".into(),
        },
        AudienceNode {
            id: w.duke,
            title: "Duke Perrin".into(),
        },
    ];
    assert_eq!(saved.id, w.cult);
    assert_eq!(saved.knowers, expected);
    assert_eq!(saved, w.node(w.cult));
    let listed = list_nodes(&w.path)
        .unwrap()
        .into_iter()
        .find(|n| n.id == w.cult);
    assert_eq!(listed.unwrap(), saved);
    let with_label = list_nodes_with_label(&w.path, label(&w.path, "Secret")).unwrap();
    assert_eq!(with_label, [saved]);

    assert_eq!(
        set_node_knowers(&w.path, w.cult, &[]).unwrap().knowers,
        [],
        "an empty list is allowed, and means nobody"
    );
    assert!(w.node(w.cult).secret);
}

#[test]
fn a_secret_node_may_be_listed_as_knowing_itself() {
    let w = world();
    set_node_knowers(&w.path, w.cult, &[w.cult]).unwrap();
    assert_eq!(w.knowers(w.cult), [w.cult]);
}

#[test]
fn a_renamed_knower_shows_its_new_title() {
    let w = world();
    let content = NodeContent {
        title: "Silas the Grey".into(),
        ..Default::default()
    };
    update_node(&w.path, w.silas, content, None).unwrap();
    assert_eq!(w.node(w.cult).knowers[0].title, "Silas the Grey");
}

#[test]
fn a_known_by_list_is_refused_on_a_node_without_the_label() {
    let w = world();
    let before = content(&w.path);
    let revision = world_revision(&w.path).unwrap();
    let label_before = history_labels(&w.path).unwrap().undo_label;

    // An empty list is refused too: the DM is told the truth, that the list does not apply.
    for list in [vec![w.silas], vec![]] {
        let refused = set_node_knowers(&w.path, w.duke, &list).unwrap_err();
        assert!(
            matches!(refused, EngineError::NotSecret(id) if id == w.duke),
            "{refused:?}"
        );
        assert_eq!(refused.kind(), "NotSecret");
        assert_eq!(
            refused.to_string(),
            format!(
                "Node {} needs the Secret Label before it can have a Known by list. Nothing was saved.",
                w.duke
            )
        );
    }

    assert_eq!(content(&w.path), before);
    assert_eq!(world_revision(&w.path).unwrap(), revision);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, label_before);
}

#[test]
fn a_missing_node_or_knower_is_refused_and_nothing_is_saved() {
    let w = world();
    let before = content(&w.path);
    assert!(matches!(
        set_node_knowers(&w.path, 9999, &[w.silas]),
        Err(EngineError::NodeNotFound(9999))
    ));
    assert!(matches!(
        set_node_knowers(&w.path, w.cult, &[w.duke, 9999]),
        Err(EngineError::NodeNotFound(9999))
    ));
    assert_eq!(content(&w.path), before);
}

// ---- the ways the Label changes ----------------------------------------------------------------

#[test]
fn taking_the_label_off_deletes_the_list_and_adding_it_again_starts_empty() {
    let w = world();

    let public = w.set_labels(w.cult, &["Faction"]);

    assert!(!public.secret);
    assert_eq!(public.knowers, []);
    assert!(
        stored_node_knowers(&w.path, w.cult).is_empty(),
        "the rows go too"
    );
    let again = w.set_labels(w.cult, &["Faction", "Secret"]);
    assert!(again.secret);
    assert_eq!(again.knowers, []);
    assert_sound(&w.path);
}

#[test]
fn changing_the_other_labels_keeps_the_list() {
    let w = world();
    // The card sends the whole list of Labels each time, so Secret is among them although it did not change.
    for names in [
        &["Secret", "Family"][..],
        &["Secret"],
        &["Unsorted", "Secret", "Faction"],
    ] {
        let node = w.set_labels(w.cult, names);
        assert_eq!(node.knowers.len(), 2, "{names:?}");
        w.assert_cult_unchanged(&format!("{names:?}"));
    }
}

#[test]
fn a_refused_label_change_keeps_the_label_and_the_list() {
    let w = world();
    let secret = label(&w.path, "Secret");
    assert!(set_node_labels(&w.path, w.cult, &[]).is_err());
    assert!(set_node_labels(&w.path, w.cult, &[secret, 9999]).is_err());
    assert!(delete_label(&w.path, secret).is_err());
    w.assert_cult_unchanged("a refused change");
}

#[test]
fn removing_the_label_from_one_node_leaves_the_lists_of_others() {
    let w = world();
    w.set_labels(w.duke, &["Secret"]);
    set_node_knowers(&w.path, w.duke, &[w.cult]).unwrap();

    w.set_labels(w.duke, &["Person"]);

    w.assert_cult_unchanged("another Node became public");
}

#[test]
fn a_node_that_becomes_public_is_still_a_knower_of_others() {
    // The rows deleted are those of the Node's own list, never the rows that name it as a knower.
    let w = world();
    w.set_labels(w.silas, &["Secret"]);
    set_node_knowers(&w.path, w.silas, &[w.cult]).unwrap();

    w.set_labels(w.silas, &["Person"]);

    w.assert_cult_unchanged("a knower became public");
}

#[test]
fn saving_the_card_or_its_tier_never_changes_the_label_or_the_list() {
    let w = world();
    let content = NodeContent {
        title: "Cult of the Eight".into(),
        hook: "They meet below the mill.".into(),
        ..Default::default()
    };
    update_node(&w.path, w.cult, content, None).unwrap();
    w.assert_cult_unchanged("the card was saved");
    set_node_text(&w.path, w.cult, TextField::Hook, "Seven of them.", None).unwrap();
    w.assert_cult_unchanged("one field was saved");

    let secret = label(&w.path, "Secret");
    let tier = list_tiers(&w.path).unwrap()[0].id;
    assign_label_to_tier(&w.path, secret, tier).unwrap();
    w.assert_cult_unchanged("the Label got a Tier");
    unassign_label_from_tier(&w.path, secret).unwrap();
    w.assert_cult_unchanged("the Label lost its Tier");
}

#[test]
fn a_node_made_from_a_secret_node_is_public() {
    let w = world();
    let child = create_child_node(&w.path, w.cult, "The Cellar", "within", true)
        .unwrap()
        .node;
    assert!(!child.secret);
    assert_eq!(child.knowers, []);
    w.assert_cult_unchanged("a child was made");
}

#[test]
fn accepting_session_proposals_changes_no_secret_label_and_no_list() {
    let w = world();
    let log = create_node(&w.path, "Session 1").unwrap().id;
    w.set_labels(log, &["Session Log", "Secret"]);
    set_node_knowers(&w.path, log, &[w.ysra]).unwrap();
    let bullet = format!("The @[Cult](node:{}) met the Duke.", w.cult);
    set_node_text(&w.path, log, TextField::Trait(0), &bullet, None).unwrap();

    accept_session_edge(&w.path, w.cult, w.duke, "threatens", Some("The Watch")).unwrap();
    let event = create_historical_event(&w.path, log, None, false)
        .unwrap()
        .node;

    w.assert_cult_unchanged("proposals were accepted");
    assert_eq!(w.knowers(log), [w.ysra]);
    // With the switch off the event is public. `secret_proposals.rs` has it on.
    assert!(!event.secret);
    assert_eq!(event.knowers, []);
    let stub = list_nodes(&w.path)
        .unwrap()
        .into_iter()
        .find(|n| n.title == "The Watch")
        .unwrap();
    assert!(!stub.secret);
}

#[test]
fn a_secret_node_is_still_the_dms_in_every_list() {
    let w = world();
    w.set_labels(w.cult, &["Secret", "Needs detail"]);
    let has = |nodes: Vec<Node>| nodes.iter().any(|n| n.id == w.cult && n.secret);
    assert!(has(list_nodes(&w.path).unwrap()));
    // Who knows a Node is not detail about it, so a bare secret Node is still a Stub.
    assert!(has(list_stubs(&w.path).unwrap()));
    assert!(has(list_needs_detail(&w.path).unwrap()));
}

// ---- deletes -----------------------------------------------------------------------------------

#[test]
fn deleting_a_knower_is_allowed_and_the_last_one_leaves_the_node_known_by_nobody() {
    let w = world();
    set_node_knowers(&w.path, w.cult, &[w.silas]).unwrap();

    delete_node(&w.path, w.silas).expect("a knower is never a sole Audience");

    let cult = w.node(w.cult);
    assert!(cult.secret, "nobody, not everybody");
    assert_eq!(cult.knowers, []);
    assert!(stored_node_knowers(&w.path, w.cult).is_empty());
    assert_sound(&w.path);
}

#[test]
fn deleting_a_secret_node_takes_its_list_with_it() {
    let w = world();
    delete_node(&w.path, w.cult).unwrap();
    assert!(stored_node_knowers(&w.path, w.cult).is_empty());
    assert_eq!(node_known_by_count(&w.path, w.silas).unwrap(), 0);
    assert_sound(&w.path);
}

#[test]
fn the_known_by_count_adds_the_secret_nodes_and_the_secrets_that_name_the_node() {
    let w = world();
    let count = |id| node_known_by_count(&w.path, id).unwrap();
    assert_eq!(count(w.silas), 1, "one secret Node");
    assert_eq!(count(w.cult), 0, "who knows the cult does not count for it");

    add_secret(&w.path, w.duke, 0, "He is a changeling.", &[w.silas]);
    add_secret(
        &w.path,
        w.cult,
        0,
        "They serve the Duke.",
        &[w.silas, w.cult],
    );
    assert_eq!(count(w.silas), 3, "one secret Node and two secrets");
    set_node_knowers(&w.path, w.cult, &[w.silas, w.cult]).unwrap();
    assert_eq!(count(w.cult), 2, "itself, and its own secret");
    assert_eq!(count(w.ysra), 0);

    // An Edge's Audience is another thing, with its own refusal.
    let edge = create_edge(&w.path, w.duke, w.cult, "funds", false).unwrap();
    set_edge_audiences(&w.path, edge.id, &[w.silas, w.ysra]).unwrap();
    assert_eq!(count(w.silas), 3);
    assert_eq!(node_deletion_impact(&w.path, w.silas).unwrap(), 0);
    assert_eq!(edges_of_node(&w.path, w.duke).unwrap().len(), 1);
}

// ---- Checkpoints -------------------------------------------------------------------------------

#[test]
fn a_checkpoint_restore_brings_the_label_and_the_list_back() {
    use_temp_checkpoints();
    let w = world();
    checkpoint_on_open(&w.path);
    let checkpoint = list_checkpoints(&w.path).unwrap()[0].id.clone();
    w.set_labels(w.cult, &["Faction"]);
    w.set_labels(w.duke, &["Secret"]);
    set_node_knowers(&w.path, w.duke, &[w.silas]).unwrap();

    restore_checkpoint(&w.path, &checkpoint, RestoreChats::KeepCurrent).unwrap();

    w.assert_cult_unchanged("the restore");
    assert!(!w.node(w.duke).secret);
    assert!(stored_node_knowers(&w.path, w.duke).is_empty());
}
