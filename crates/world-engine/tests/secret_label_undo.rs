//! Undo and redo of the Secret Label and of who knows a secret Node (ADR 0020, ADR 0034, secrets-and-knowers ticket 04).
//! Each write is one step, and the Label and its list always come and go together.
mod support;

use std::path::PathBuf;

use support::{assert_sound, content, stored_node_knowers};
use tempfile::{tempdir, TempDir};
use world_engine::{
    clear_undo_history, create_node, create_world, delete_node, get_node, history_labels,
    list_labels, redo, set_node_knowers, set_node_labels, undo,
};

/// The Cult is secret and known by Silas and Ysra. The Mill is public.
struct World {
    _dir: TempDir,
    path: PathBuf,
    silas: i64,
    ysra: i64,
    mill: i64,
    cult: i64,
}

impl World {
    fn set_labels(&self, node: i64, names: &[&str]) {
        let labels = list_labels(&self.path).unwrap();
        let ids: Vec<i64> = names
            .iter()
            .map(|name| labels.iter().find(|l| l.name == *name).unwrap().id)
            .collect();
        set_node_labels(&self.path, node, &ids).unwrap();
    }

    fn state(&self, node: i64) -> (bool, Vec<i64>) {
        let secret = get_node(&self.path, node).unwrap().secret;
        (secret, stored_node_knowers(&self.path, node))
    }
}

fn world() -> World {
    let dir = tempdir().unwrap();
    let path = dir.path().join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    let node = |title: &str| create_node(&path, title).unwrap().id;
    let (silas, ysra, mill, cult) = (
        node("Silas Quint"),
        node("Lady Ysra"),
        node("The Mill"),
        node("The Cult"),
    );
    let w = World {
        _dir: dir,
        path,
        silas,
        ysra,
        mill,
        cult,
    };
    w.set_labels(cult, &["Faction", "Secret"]);
    set_node_knowers(&w.path, cult, &[silas, ysra]).unwrap();
    clear_undo_history(&w.path);
    w
}

/// Runs `write`, which must be one step called `name`, then undoes and redoes it twice over.
fn check(name: &str, write: impl Fn(&World)) {
    let w = world();
    let before = content(&w.path);
    write(&w);
    let after = content(&w.path);
    assert_ne!(after, before, "the write changed nothing");
    assert_eq!(
        history_labels(&w.path).unwrap().undo_label.as_deref(),
        Some(name)
    );
    for _ in 0..2 {
        undo(&w.path).unwrap();
        assert_eq!(content(&w.path), before, "undo of {name}");
        assert_sound(&w.path);
        assert_eq!(
            history_labels(&w.path).unwrap().undo_label,
            None,
            "one step"
        );
        redo(&w.path).unwrap();
        assert_eq!(content(&w.path), after, "redo of {name}");
        assert_sound(&w.path);
    }
}

#[test]
fn a_change_of_who_knows_a_node_is_one_step() {
    check("Set who knows The Cult", |w| {
        set_node_knowers(&w.path, w.cult, &[w.mill, w.ysra]).unwrap();
    });
    check("Set who knows The Cult", |w| {
        set_node_knowers(&w.path, w.cult, &[]).unwrap();
    });
}

#[test]
fn taking_the_label_off_and_its_list_are_one_step() {
    check("Change Labels on The Cult", |w| {
        w.set_labels(w.cult, &["Faction"])
    });
}

#[test]
fn putting_the_label_on_and_changing_labels_beside_it_are_one_step() {
    check("Change Labels on The Mill", |w| {
        w.set_labels(w.mill, &["Secret"])
    });
    check("Change Labels on The Cult", |w| {
        w.set_labels(w.cult, &["Family", "Secret"])
    });
}

#[test]
fn undoing_the_removal_brings_the_label_and_the_list_back_together() {
    let w = world();
    let known = (true, vec![w.silas, w.ysra]);
    w.set_labels(w.cult, &["Faction"]);
    assert_eq!(w.state(w.cult), (false, vec![]));

    undo(&w.path).unwrap();
    assert_eq!(w.state(w.cult), known);
    let titles: Vec<String> = get_node(&w.path, w.cult)
        .unwrap()
        .knowers
        .into_iter()
        .map(|k| k.title)
        .collect();
    assert_eq!(titles, ["Silas Quint", "Lady Ysra"]);

    redo(&w.path).unwrap();
    assert_eq!(w.state(w.cult), (false, vec![]));
}

#[test]
fn walking_back_over_a_removal_and_a_new_list_never_mixes_the_two_lists() {
    let w = world();
    w.set_labels(w.cult, &["Faction"]);
    w.set_labels(w.cult, &["Faction", "Secret"]);
    set_node_knowers(&w.path, w.cult, &[w.mill]).unwrap();
    let steps = [
        (true, vec![]),
        (false, vec![]),
        (true, vec![w.silas, w.ysra]),
    ];

    for expected in &steps {
        undo(&w.path).unwrap();
        assert_eq!(&w.state(w.cult), expected);
    }
    for expected in [(false, vec![]), (true, vec![]), (true, vec![w.mill])] {
        redo(&w.path).unwrap();
        assert_eq!(w.state(w.cult), expected);
    }
}

#[test]
fn undoing_a_delete_brings_back_the_rows_on_both_sides() {
    check("Delete Node Silas Quint", |w| {
        delete_node(&w.path, w.silas).unwrap();
        assert_eq!(w.state(w.cult), (true, vec![w.ysra]));
    });
    check("Delete Node The Cult", |w| {
        delete_node(&w.path, w.cult).unwrap();
    });
}
