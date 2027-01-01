//! Undo and redo of a card saved with a list of secrets (ADR 0020, ADR 0034, secrets-and-knowers ticket 02): one save
//! is one step, typing in one secret is one step, and a removed secret comes back with its text and its knowers.
mod support;

use std::path::PathBuf;

use support::links::{hidden_by, secret_to};
use support::{assert_sound, content, stored_secrets};
use tempfile::{tempdir, TempDir};
use world_engine::{
    clear_undo_history, create_node, create_world, history_labels, redo, save_card, set_undo_clock,
    undo, CardContent, SecretEntry,
};

/// Duke Perrin with two secrets. The second is the newest in the World and mentions the Boar Guard.
struct World {
    _dir: TempDir,
    path: PathBuf,
    silas: i64,
    ysra: i64,
    guard: i64,
    duke: i64,
    first: i64,
    second: i64,
}

fn entry(id: Option<i64>, text: &str, knower_ids: &[i64]) -> SecretEntry {
    SecretEntry {
        id,
        text: text.into(),
        known_by: secret_to(knower_ids),
    }
}

impl World {
    fn save(&self, title: &str, list: Vec<SecretEntry>, group: Option<&str>) {
        let content = CardContent {
            title: title.into(),
            secrets: list,
            ..Default::default()
        };
        save_card(&self.path, self.duke, content, group).unwrap();
    }

    fn first(&self) -> SecretEntry {
        entry(Some(self.first), "He is a changeling.", &[self.silas])
    }

    fn second_text(&self) -> String {
        format!("He reports to @[Boar Guard](node:{}).", self.guard)
    }

    fn second(&self) -> SecretEntry {
        entry(
            Some(self.second),
            &self.second_text(),
            &[self.silas, self.ysra],
        )
    }

    /// The id of the Duke's last secret, as a card learns it from the save before.
    fn last_id(&self) -> i64 {
        stored_secrets(&self.path, self.duke).last().unwrap().id
    }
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
    let mut w = World {
        _dir: dir,
        path,
        silas,
        ysra,
        guard,
        duke,
        first: 0,
        second: 0,
    };
    let list = [w.first(), w.second()].map(|s| SecretEntry { id: None, ..s });
    w.save("Duke Perrin", list.to_vec(), None);
    let stored = stored_secrets(&w.path, duke);
    (w.first, w.second) = (stored[0].id, stored[1].id);
    clear_undo_history(&w.path);
    w
}

/// Runs `write`, which must be one step, then undoes and redoes it twice over.
fn check(write: impl Fn(&World)) {
    let w = world();
    let before = content(&w.path);
    write(&w);
    let after = content(&w.path);
    assert_ne!(after, before, "the write changed nothing");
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

#[test]
fn a_save_that_changes_several_secrets_and_knowers_is_one_step() {
    check(|w| {
        w.save(
            "Duke Perrin II",
            vec![
                entry(None, "He is cursed.", &[w.duke]),
                entry(Some(w.second), "He reports to no one.", &[w.ysra]),
                entry(Some(w.first), "He is two changelings.", &[]),
            ],
            None,
        );
        let label = history_labels(&w.path).unwrap().undo_label;
        assert_eq!(label.as_deref(), Some("Edit Node Duke Perrin II"));
    });
}

#[test]
fn a_change_of_knowers_alone_is_undone_exactly() {
    check(|w| {
        let first = SecretEntry {
            known_by: hidden_by(&[w.ysra, w.duke]),
            ..w.first()
        };
        w.save("Duke Perrin", vec![first, w.second()], None);
    });
}

#[test]
fn undoing_a_removal_brings_back_the_text_the_knowers_and_the_mention_edge() {
    check(|w| w.save("Duke Perrin", vec![w.first()], None));
    check(|w| w.save("Duke Perrin", vec![w.second()], None));
    check(|w| w.save("Duke Perrin", vec![], None));
}

#[test]
fn a_reorder_is_undone_exactly() {
    check(|w| w.save("Duke Perrin", vec![w.second(), w.first()], None));
}

#[test]
fn a_save_that_swaps_the_newest_secret_for_a_new_one_is_undone_exactly() {
    // The new row may take the id of the row deleted in the same save.
    check(|w| {
        let list = vec![w.first(), entry(None, "He is cursed.", &[w.duke])];
        w.save("Duke Perrin", list, None);
    });
}

#[test]
fn typing_a_new_secret_over_several_saves_is_one_step() {
    check(|w| {
        let group = Some("node:4:secret:new-1");
        let typed = |id, text| vec![w.first(), w.second(), entry(id, text, &[])];
        w.save("Duke Perrin", typed(None, "He"), group);
        let id = w.last_id();
        w.save("Duke Perrin", typed(Some(id), "He is"), group);
        w.save("Duke Perrin", typed(Some(id), "He is cursed."), group);
        assert_eq!(w.last_id(), id);
    });
}

#[test]
fn clearing_a_secret_and_typing_again_is_one_step_that_brings_its_knowers_back() {
    check(|w| {
        let group = Some("node:4:secret:2");
        let typed = |id, text| vec![w.first(), entry(id, text, &[w.silas, w.ysra])];
        w.save("Duke Perrin", typed(Some(w.second), ""), group);
        w.save("Duke Perrin", typed(None, "He is cursed."), group);
    });
}

#[test]
fn typing_in_two_secrets_is_two_steps() {
    let w = world();
    let changed = SecretEntry {
        text: "He is cursed.".into(),
        ..w.first()
    };
    w.save(
        "Duke Perrin",
        vec![changed.clone(), w.second()],
        Some("node:4:secret:1"),
    );
    let between = content(&w.path);
    let owes = SecretEntry {
        text: "He owes.".into(),
        ..w.second()
    };
    w.save("Duke Perrin", vec![changed, owes], Some("node:4:secret:2"));

    undo(&w.path).unwrap();

    assert_eq!(content(&w.path), between);
}
