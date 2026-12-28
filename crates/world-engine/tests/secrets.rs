//! Secrets saved as a list (ADR 0034, secrets-and-knowers ticket 01). The list is the whole truth: a secret it leaves out
//! is deleted with its knowers. Every reader sees all of a Node's secrets when secrets are on, and none of them, nor who
//! knows them, otherwise.
mod support;

use std::path::{Path, PathBuf};

use support::{add_secret, as_list, open, stored_secrets, StoredSecret};
use tempfile::{tempdir, TempDir};
use world_engine::{
    create_node, create_world, delete_edge, delete_node, edges_of_node, get_node, keyword_search,
    list_labels, list_needs_detail, list_nodes, list_nodes_with_label, list_stubs, pinned_context,
    semantic_search, set_node_labels, set_node_text, stale_embeddings, store_embedding,
    update_node, EmbeddingJob, Node, NodeContent, Secret, SecretContent, TextField, VectorIndex,
    EMBEDDING_DIMENSIONS,
};

const MODEL: &str = "model";

struct World {
    _dir: TempDir,
    path: PathBuf,
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    World { _dir: dir, path }
}

impl World {
    fn node(&self, title: &str) -> i64 {
        create_node(&self.path, title).unwrap().id
    }

    /// Saves the whole card with these fields and no traits.
    fn save(&self, id: i64, title: &str, hook: &str, secrets: Vec<SecretContent>) -> Node {
        let content = NodeContent {
            title: title.into(),
            hook: hook.into(),
            secrets,
            ..Default::default()
        };
        update_node(&self.path, id, content, None).unwrap()
    }

    /// Saves the Node's secrets as this list, and its title, hook and traits as they are.
    fn save_secrets(&self, id: i64, secrets: Vec<SecretContent>) -> Node {
        let card = get_node(&self.path, id).unwrap();
        let content = NodeContent {
            title: card.title,
            hook: card.hook,
            traits: card.traits,
            secrets,
        };
        update_node(&self.path, id, content, None).unwrap()
    }

    fn set(&self, id: i64, field: TextField, text: &str) -> Node {
        set_node_text(&self.path, id, field, text, None)
            .unwrap()
            .node
    }

    fn label(&self, name: &str) -> i64 {
        list_labels(&self.path)
            .unwrap()
            .into_iter()
            .find(|l| l.name == name)
            .unwrap()
            .id
    }

    /// The Nodes at the other end of each Edge of a Node.
    fn linked(&self, id: i64) -> Vec<i64> {
        edges_of_node(&self.path, id)
            .unwrap()
            .iter()
            .map(|e| e.other_id)
            .collect()
    }

    fn store(&self, job: &EmbeddingJob) {
        let mut vector = vec![0.0; EMBEDDING_DIMENSIONS];
        vector[0] = 1.0;
        let stored = store_embedding(
            &self.path,
            job.node_id,
            job.index,
            MODEL,
            &job.content_hash,
            &vector,
        );
        assert!(stored.unwrap());
    }

    fn embed_all(&self) {
        for job in stale_embeddings(&self.path, MODEL).unwrap() {
            self.store(&job);
        }
    }

    fn stale(&self) -> Vec<(i64, VectorIndex)> {
        stale_embeddings(&self.path, MODEL)
            .unwrap()
            .iter()
            .map(|j| (j.node_id, j.index))
            .collect()
    }

    fn vector_text(&self, id: i64, index: VectorIndex) -> String {
        stale_embeddings(&self.path, MODEL)
            .unwrap()
            .into_iter()
            .find(|j| j.node_id == id && j.index == index)
            .expect("the vector is not made yet")
            .text
    }
}

/// Duke Perrin with two secrets, each known by someone. The second is stored first, so its id is the lower one.
struct Duke {
    w: World,
    id: i64,
    silas: i64,
}

fn duke() -> Duke {
    let w = world();
    let silas = w.node("Silas Quint");
    let ysra = w.node("Lady Ysra");
    let id = w.node("Duke Perrin");
    add_secret(&w.path, id, 1, "He gambles.", &[ysra]);
    add_secret(&w.path, id, 0, "He is a changeling.", &[silas, ysra]);
    Duke { w, id, silas }
}

impl Duke {
    fn stored(&self) -> Vec<StoredSecret> {
        stored_secrets(&self.w.path, self.id)
    }
}

/// The texts of a Node's secrets, in the DM's order.
fn texts(secrets: &[Secret]) -> Vec<&str> {
    secrets.iter().map(|s| s.text.as_str()).collect()
}

// ---- the list ----------------------------------------------------------------------------------

#[test]
fn every_read_of_a_node_gives_all_of_its_secrets_in_order() {
    let d = duke();
    let path = &d.w.path;
    let label = d.w.label("Needs detail");
    set_node_labels(path, d.id, &[label]).unwrap();
    let only = |nodes: Vec<Node>| nodes.into_iter().find(|n| n.id == d.id).unwrap().secrets;
    let expected = ["He is a changeling.", "He gambles."];

    assert_eq!(texts(&get_node(path, d.id).unwrap().secrets), expected);
    assert_eq!(texts(&only(list_nodes(path).unwrap())), expected);
    assert_eq!(
        texts(&only(list_nodes_with_label(path, label).unwrap())),
        expected
    );
    assert_eq!(texts(&only(list_needs_detail(path).unwrap())), expected);
    assert!(get_node(path, d.silas).unwrap().secrets.is_empty());
}

#[test]
fn a_changed_secret_changes_its_text_and_nothing_else() {
    let d = duke();
    let mut expected = d.stored();
    let mut list = as_list(&d.w.path, d.id);
    list[0].text = "  He is two changelings. ".into();

    let saved = d.w.save_secrets(d.id, list);

    expected[0].text = "He is two changelings.".into();
    assert_eq!(
        texts(&saved.secrets),
        ["He is two changelings.", "He gambles."]
    );
    assert_eq!(d.stored(), expected, "keeps ids, order and knowers");
}

#[test]
fn a_new_secret_is_one_that_nobody_knows_and_a_blank_one_is_no_secret() {
    let w = world();
    let id = w.node("Duke Perrin");

    w.save_secrets(
        id,
        vec![SecretContent {
            text: "   ".into(),
            ..Default::default()
        }],
    );
    assert!(stored_secrets(&w.path, id).is_empty(), "blank text");

    w.save_secrets(
        id,
        vec![SecretContent {
            text: " He is a changeling. ".into(),
            ..Default::default()
        }],
    );
    let stored = stored_secrets(&w.path, id);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].position, 0);
    assert_eq!(stored[0].text, "He is a changeling.");
    assert!(stored[0].knowers.is_empty());
}

#[test]
fn an_edit_of_another_field_leaves_every_secret_as_it_was() {
    let d = duke();
    // Spaces an upgraded World can hold: an edit of another field does not trim them.
    open(&d.w.path)
        .execute("UPDATE secrets SET text = ' ' || text || ' '", [])
        .unwrap();
    let before = d.stored();

    d.w.set(d.id, TextField::Hook, "Lord of the marches.");
    d.w.set(d.id, TextField::Trait(0), "Rides a grey horse");
    assert_eq!(d.stored(), before, "set_node_text");

    let d = duke();
    let before = d.stored();
    d.w.save(
        d.id,
        "Duke Perrin II",
        "Lord of the marches.",
        as_list(&d.w.path, d.id),
    );
    assert_eq!(d.stored(), before, "update_node with the list it read");
}

// ---- the Stub rule -----------------------------------------------------------------------------

#[test]
fn a_node_is_a_stub_only_while_it_holds_no_secret_at_all() {
    let d = duke();
    let is_stub = || {
        let listed = list_stubs(&d.w.path).unwrap().iter().any(|n| n.id == d.id);
        assert_eq!(get_node(&d.w.path, d.id).unwrap().stub, listed);
        listed
    };
    assert!(!is_stub());

    let mut list = as_list(&d.w.path, d.id);
    list.remove(0);
    let saved = d.w.save_secrets(d.id, list);
    assert!(!saved.stub, "it still holds its second secret");
    assert!(!is_stub());

    let w = world();
    let id = w.node("Lady Ysra");
    let one = vec![SecretContent {
        text: "She pays the guard.".into(),
        ..Default::default()
    }];
    assert!(!w.save_secrets(id, one).stub);
    assert!(w.save_secrets(id, vec![]).stub);
}

// ---- mentions ----------------------------------------------------------------------------------

/// Duke Perrin, linked to the Boar Guard by a mention in his second secret alone.
fn duke_reporting_to_the_guard() -> (Duke, i64) {
    let d = duke();
    let guard = d.w.node("Boar Guard");
    let token = format!("@[Boar Guard](node:{guard})");
    d.w.set(d.id, TextField::Hook, &format!("Seen with {token}"));
    open(&d.w.path)
        .execute(
            "UPDATE secrets SET text = ?1 WHERE node_id = ?2 AND position = 1",
            rusqlite::params![format!("He reports to {token}."), d.id],
        )
        .unwrap();
    assert_eq!(d.w.linked(d.id), [guard]);
    (d, guard)
}

#[test]
fn a_mention_in_any_secret_keeps_its_edge() {
    let (d, guard) = duke_reporting_to_the_guard();

    d.w.set(d.id, TextField::Hook, "Lord of the marches.");
    assert_eq!(d.w.linked(d.id), [guard], "the hook's mention is gone");

    let mut list = as_list(&d.w.path, d.id);
    list[0].text = "He is cursed.".into();
    d.w.save_secrets(d.id, list.clone());
    assert_eq!(d.w.linked(d.id), [guard], "the first secret changed");

    list.remove(0);
    d.w.save_secrets(d.id, list);
    assert_eq!(d.w.linked(d.id), [guard], "the first secret is gone");
}

#[test]
fn an_edge_goes_when_no_secret_mentions_its_node_any_more() {
    let d = duke();
    let guard = d.w.node("Boar Guard");
    let token = format!("@[Boar Guard](node:{guard})");
    let mut list = as_list(&d.w.path, d.id);
    list[0].text = format!("He pays {token}.");
    d.w.save_secrets(d.id, list);
    assert_eq!(d.w.linked(d.id), [guard]);

    let mut list = as_list(&d.w.path, d.id);
    list[0].text = "He pays no one.".into();
    d.w.save_secrets(d.id, list);

    assert!(d.w.linked(d.id).is_empty());
}

#[test]
fn a_mention_edge_deleted_by_hand_stays_deleted_while_a_later_secret_mentions_its_node() {
    let (d, guard) = duke_reporting_to_the_guard();
    d.w.set(d.id, TextField::Hook, "");
    let edge = edges_of_node(&d.w.path, d.id).unwrap()[0].edge.id;
    delete_edge(&d.w.path, edge).unwrap();

    // The Node was mentioned before this save, so the save makes no Edge.
    d.w.set(
        d.id,
        TextField::Hook,
        &format!("Seen with @[Boar Guard](node:{guard})"),
    );

    assert!(d.w.linked(d.id).is_empty());
}

/// Two Nodes with a mention of the Boar Guard in each secret, and one of Silas that must not change.
/// `shown` is how the guard's mention reads.
fn guard_texts(silas: i64, shown: &str) -> [String; 3] {
    [
        format!("{shown} pays him, says @[Silas Quint](node:{silas})."),
        format!("He reports to {shown}.\r\n Then to {shown} again. "),
        format!("She leads {shown}."),
    ]
}

/// Checks that `change` makes every stored mention of the Boar Guard read as `shown`, in every secret of every
/// Node, and touches nothing else about the secrets.
fn check_mention_rewrite(change: impl Fn(&World, i64), shown: impl Fn(i64) -> String) {
    let w = world();
    let silas = w.node("Silas Quint");
    let guard = w.node("Boar Guard");
    let duke = w.node("Duke Perrin");
    let ysra = w.node("Lady Ysra");
    let [a, b, c] = guard_texts(silas, &format!("@[Boar Guard](node:{guard})"));
    add_secret(&w.path, duke, 0, &a, &[silas]);
    add_secret(&w.path, duke, 1, &b, &[ysra]);
    add_secret(&w.path, ysra, 3, &c, &[duke]);
    let mut expected = [stored_secrets(&w.path, duke), stored_secrets(&w.path, ysra)].concat();

    change(&w, guard);

    for (secret, text) in expected.iter_mut().zip(guard_texts(silas, &shown(guard))) {
        secret.text = text;
    }
    let stored = [stored_secrets(&w.path, duke), stored_secrets(&w.path, ysra)].concat();
    assert_eq!(stored, expected);
}

#[test]
fn renaming_a_node_updates_its_mentions_in_every_secret() {
    check_mention_rewrite(
        |w, guard| {
            w.save(guard, "Wolf Guard", "", vec![]);
        },
        |guard| format!("@[Wolf Guard](node:{guard})"),
    );
}

#[test]
fn deleting_a_node_turns_its_mentions_into_plain_text_in_every_secret() {
    check_mention_rewrite(
        |w, guard| {
            delete_node(&w.path, guard).unwrap();
        },
        |_| "Boar Guard".to_string(),
    );
}

// ---- deleting ----------------------------------------------------------------------------------

#[test]
fn deleting_a_node_that_knows_a_secret_is_allowed_and_leaves_the_secret_to_nobody() {
    let w = world();
    let silas = w.node("Silas Quint");
    let duke = w.node("Duke Perrin");
    add_secret(&w.path, duke, 0, "He is a changeling.", &[silas]);
    let mut expected = stored_secrets(&w.path, duke);

    assert_eq!(delete_node(&w.path, silas).unwrap(), 0, "no Edge went");

    expected[0].knowers.clear();
    assert_eq!(stored_secrets(&w.path, duke), expected);
}

#[test]
fn deleting_a_node_removes_its_secrets_and_who_knew_them() {
    let d = duke();
    let silas_secret = add_secret(&d.w.path, d.silas, 0, "He forges letters.", &[d.id]);

    delete_node(&d.w.path, d.id).unwrap();

    assert!(d.stored().is_empty());
    let left = stored_secrets(&d.w.path, d.silas);
    assert_eq!((left.len(), left[0].id), (1, silas_secret));
    assert!(left[0].knowers.is_empty());
    let knowers: i64 = open(&d.w.path)
        .query_row("SELECT COUNT(*) FROM secret_knowers", [], |r| r.get(0))
        .unwrap();
    assert_eq!(knowers, 0);
}

// ---- vectors and search ------------------------------------------------------------------------

#[test]
fn the_full_text_has_a_line_for_each_secret_and_the_public_text_has_none() {
    let (d, _guard) = duke_reporting_to_the_guard();
    d.w.set(d.id, TextField::Hook, "Lord of the marches.");
    d.w.set(d.id, TextField::Trait(0), "Rides a grey horse");

    // Whole texts, so nothing about who knows the secrets can be in them.
    assert_eq!(
        d.w.vector_text(d.id, VectorIndex::Full),
        "Duke Perrin\nType: Unsorted\nHook: Lord of the marches.\n\
         DM Secrets: He is a changeling.\nDM Secrets: He reports to Boar Guard.\n\
         Traits:\n- Rides a grey horse"
    );
    assert_eq!(
        d.w.vector_text(d.id, VectorIndex::Public),
        "Duke Perrin\nType: Unsorted\nHook: Lord of the marches.\nTraits:\n- Rides a grey horse"
    );

    let mut list = as_list(&d.w.path, d.id);
    list.remove(0);
    d.w.save_secrets(d.id, list);
    let text = d.w.vector_text(d.id, VectorIndex::Full);
    assert!(
        text.contains("\nDM Secrets: He reports to Boar Guard.\n"),
        "a secret after a removed first one is still read: {text}"
    );
}

#[test]
fn a_change_to_any_secret_makes_only_that_nodes_full_vector_stale() {
    let d = duke();
    d.w.embed_all();
    assert_eq!(d.w.stale(), []);

    open(&d.w.path)
        .execute(
            "UPDATE secrets SET text = 'He gambles badly.' WHERE node_id = ?1 AND position = 1",
            [d.id],
        )
        .unwrap();
    assert_eq!(d.w.stale(), [(d.id, VectorIndex::Full)], "the second");
    let query = {
        let mut query = vec![0.0; EMBEDDING_DIMENSIONS];
        query[0] = 1.0;
        query
    };
    let found = |index| -> Vec<i64> {
        semantic_search(&d.w.path, MODEL, &query, index, 10)
            .unwrap()
            .iter()
            .map(|h| h.id)
            .collect()
    };
    assert!(!found(VectorIndex::Full).contains(&d.id), "not searched");
    assert!(found(VectorIndex::Public).contains(&d.id));

    d.w.embed_all();
    assert!(found(VectorIndex::Full).contains(&d.id));
    let mut list = as_list(&d.w.path, d.id);
    list[0].text = "He is cursed.".into();
    d.w.save_secrets(d.id, list);
    assert_eq!(d.w.stale(), [(d.id, VectorIndex::Full)], "the first");
}

#[test]
fn who_knows_a_secret_is_not_embedded() {
    let d = duke();
    d.w.embed_all();

    open(&d.w.path)
        .execute("DELETE FROM secret_knowers", [])
        .unwrap();

    assert_eq!(d.w.stale(), []);
}

#[test]
fn keyword_search_finds_no_secret() {
    let d = duke();

    assert!(keyword_search(&d.w.path, "changeling", 10)
        .unwrap()
        .is_empty());
    assert!(keyword_search(&d.w.path, "gambles", 10).unwrap().is_empty());
}

// ---- pinned World Rules ------------------------------------------------------------------------

fn pinned(path: &Path, include_secrets: bool) -> String {
    pinned_context(path, include_secrets, 10_000).unwrap().text
}

#[test]
fn a_pinned_rule_gives_each_of_its_secrets_on_its_line_only_with_secrets_on() {
    let w = world();
    let silas = w.node("Silas Quint");
    let gods = w.node("The Gods");
    let rule = w.node("No spellcasting");
    set_node_labels(&w.path, rule, &[w.label("World Rules")]).unwrap();
    w.save(rule, "No spellcasting", "Magic is not cast.", vec![]);
    add_secret(
        &w.path,
        rule,
        1,
        &format!("@[The Gods](node:{gods}) sleep."),
        &[silas],
    );
    add_secret(&w.path, rule, 0, "Relics are bones.", &[silas]);

    // Whole lines, so nothing about who knows the secrets can be in them.
    assert_eq!(
        pinned(&w.path, true).lines().skip(1).collect::<Vec<_>>(),
        [format!(
            "- [{rule}] No spellcasting: Magic is not cast. DM Secrets: Relics are bones. DM Secrets: The Gods sleep."
        )]
    );
    assert_eq!(
        pinned(&w.path, false).lines().skip(1).collect::<Vec<_>>(),
        [format!("- [{rule}] No spellcasting: Magic is not cast.")]
    );
}
