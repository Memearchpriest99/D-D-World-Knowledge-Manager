//! Undo and redo of every write that touches secrets (ADR 0020, ADR 0034, secrets-and-knowers ticket 01): the
//! secrets, their ids and order, and who knows them come back exactly, with the rest of the World.
mod support;

use std::path::PathBuf;

use support::{add_secret, assert_sound, content, stored_secrets};
use tempfile::{tempdir, TempDir};
use world_engine::{
    clear_undo_history, create_node, create_world, delete_node, history_labels, redo,
    set_node_text, set_undo_clock, undo, update_node, NodeContent, TextField,
};

/// Duke Perrin holds two secrets and knows one of them himself, the second mentions the Boar Guard. Lady Ysra holds
/// one that mentions the guard too, and it is the newest secret in the World. Silas Quint only knows secrets.
struct World {
    _dir: TempDir,
    path: PathBuf,
    silas: i64,
    ysra: i64,
    guard: i64,
    duke: i64,
}

fn world() -> World {
    // The clock stands still, so edits with one group key are always one step however slow the machine is.
    set_undo_clock(|| 1_000);
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let node = |title: &str| create_node(&path, title).unwrap().id;
    let (silas, ysra, guard, duke) = (
        node("Silas Quint"),
        node("Lady Ysra"),
        node("Boar Guard"),
        node("Duke Perrin"),
    );
    let token = format!("@[Boar Guard](node:{guard})");
    let hook = |id: i64, text: &str| {
        set_node_text(&path, id, TextField::Hook, text, None).unwrap();
    };
    // The hook's mention makes the Edge; the secret then keeps it.
    for id in [duke, ysra] {
        hook(id, &token);
    }
    add_secret(
        &path,
        duke,
        0,
        " He is a changeling.\n",
        &[silas, ysra, duke],
    );
    add_secret(&path, duke, 1, &format!("He reports to {token}."), &[silas]);
    add_secret(
        &path,
        ysra,
        0,
        &format!("She pays {token}."),
        &[duke, silas],
    );
    for id in [duke, ysra] {
        hook(id, "Of the marches.");
    }
    clear_undo_history(&path);
    World {
        _dir: dir,
        path,
        silas,
        ysra,
        guard,
        duke,
    }
}

type Rows = Vec<(String, Vec<String>)>;

fn secrets_in(rows: &Rows) -> Rows {
    rows.iter()
        .filter(|(table, _)| table == "secrets" || table == "secret_knowers")
        .cloned()
        .collect()
}

/// Runs `write`, which must change stored secrets as one step, then undoes and redoes it twice over.
fn check(write: impl Fn(&World)) {
    let w = world();
    let before = content(&w.path);
    assert_eq!(secrets_in(&before).len(), 2, "both tables are compared");

    write(&w);

    let after = content(&w.path);
    assert_ne!(
        secrets_in(&after),
        secrets_in(&before),
        "the write changed no secret, so its undo shows nothing"
    );
    for _ in 0..2 {
        undo(&w.path).unwrap();
        assert_eq!(content(&w.path), before, "undo");
        assert_sound(&w.path);
        assert_eq!(
            history_labels(&w.path).unwrap().undo_label,
            None,
            "it was one step"
        );
        redo(&w.path).unwrap();
        assert_eq!(content(&w.path), after, "redo");
        assert_sound(&w.path);
    }
}

fn set_secrets(w: &World, id: i64, text: &str, group: Option<&str>) {
    set_node_text(&w.path, id, TextField::Secrets, text, group).unwrap();
}

fn save(w: &World, id: i64, title: &str, secrets: &str) {
    let content = NodeContent {
        title: title.into(),
        hook: "A new hook.".into(),
        secrets: secrets.into(),
        ..Default::default()
    };
    update_node(&w.path, id, content, None).unwrap();
}

#[test]
fn changing_the_text_is_undone_exactly() {
    check(|w| set_secrets(w, w.duke, "He is cursed.", None));
}

#[test]
fn saving_the_card_with_a_new_text_and_title_is_undone_exactly() {
    check(|w| save(w, w.duke, "Duke Perrin II", "He is cursed."));
}

#[test]
fn removing_a_secret_with_blank_text_is_undone_with_its_knowers() {
    check(|w| set_secrets(w, w.duke, "", None));
    check(|w| save(w, w.duke, "Duke Perrin", ""));
}

#[test]
fn a_first_secret_on_a_node_without_any_is_undone_exactly() {
    check(|w| set_secrets(w, w.silas, "He forges letters.", None));
    check(|w| save(w, w.silas, "Silas Quint", "He forges letters."));
}

#[test]
fn renaming_a_node_mentioned_in_secrets_is_undone_exactly() {
    check(|w| save(w, w.guard, "Wolf Guard", ""));
}

#[test]
fn deleting_a_node_mentioned_in_secrets_is_undone_exactly() {
    check(|w| {
        delete_node(&w.path, w.guard).unwrap();
    });
}

#[test]
fn deleting_a_node_that_holds_secrets_is_undone_exactly() {
    // The Duke also knows a secret of his own and one of Lady Ysra's.
    check(|w| {
        delete_node(&w.path, w.duke).unwrap();
    });
}

#[test]
fn deleting_a_node_that_knows_secrets_is_undone_exactly() {
    check(|w| {
        delete_node(&w.path, w.silas).unwrap();
    });
}

#[test]
fn typing_a_new_secret_is_one_step() {
    check(|w| {
        for text in ["He", "He forges", "He forges letters."] {
            set_secrets(w, w.silas, text, Some("secrets"));
        }
    });
}

#[test]
fn clearing_a_secret_and_typing_again_is_one_step_that_brings_its_knowers_back() {
    // Lady Ysra's secret is the newest, so the row typed after it may take the same id. The Duke's is not.
    for holder in [|w: &World| w.duke, |w: &World| w.ysra] {
        check(|w| {
            set_secrets(w, holder(w), "", Some("secrets"));
            set_secrets(w, holder(w), "Something else.", Some("secrets"));
        });
    }
}

#[test]
fn steps_that_reuse_a_deleted_secrets_id_are_undone_in_turn() {
    let w = world();
    let before = content(&w.path);

    delete_node(&w.path, w.ysra).unwrap();
    set_secrets(&w, w.silas, "He forges letters.", None);
    let after = content(&w.path);
    assert_eq!(stored_secrets(&w.path, w.silas).len(), 1);

    undo(&w.path).unwrap();
    undo(&w.path).unwrap();
    assert_eq!(content(&w.path), before);
    redo(&w.path).unwrap();
    redo(&w.path).unwrap();
    assert_eq!(content(&w.path), after);
    assert_sound(&w.path);
}
