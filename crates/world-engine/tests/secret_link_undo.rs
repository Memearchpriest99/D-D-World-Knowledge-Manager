//! Undo and redo of every write that touches a secret link (ADR 0020, ADR 0034, secrets-and-knowers ticket 06): the link
//! changes in the same step as the text or the list it follows, and comes back exactly, with who knows it.
mod support;

use support::links::{
    assert_known_by, assert_public, cards, entries, hidden_by, known_by, nobody, only, secret,
    secret_to, viewers, Cards,
};
use support::{assert_sound, content, open, rows};
use world_engine::{
    clear_undo_history, delete_node, history_labels, list_nodes, redo, rename_edge, reverse_edge,
    save_card, set_edge_known_by, set_node_text, set_undo_clock, undo, CardContent, KnownBy,
    TextField,
};

/// The Duke reports to the Boar Guard (Silas knows), and pays the Guard for the Old Mill (Lady Ysra knows). The second
/// secret, the link to the Mill and its row are the newest in the World, so a new one may take their ids.
fn world() -> Cards {
    // The clock stands still, so edits with one group key are always one step however slow the machine is.
    set_undo_clock(|| 1_000);
    let w = cards();
    let (guard, mill) = (w.at(w.guard), w.at(w.mill));
    w.write(
        w.duke,
        "",
        vec![
            secret(format!("He reports to {guard}."), &[w.silas]),
            secret(format!("He pays {guard} for {mill}."), &[w.ysra]),
        ],
    );
    assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas, w.ysra]);
    assert_known_by(&w.path, w.link(w.duke, w.mill), &[w.ysra]);
    clear_undo_history(&w.path);
    w
}

/// Every Edge with who sees it and its Known by.
fn links(w: &Cards) -> Vec<(i64, Vec<i64>, KnownBy)> {
    let ids: Vec<i64> = open(&w.path)
        .prepare("SELECT id FROM edges ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    ids.into_iter()
        .map(|id| (id, viewers(&w.path, id), known_by(&w.path, id)))
        .collect()
}

/// Runs `write`, which must be one step, checks what it did, then undoes and redoes it twice over.
fn check(w: Cards, write: impl Fn(&Cards), done: impl Fn(&Cards)) {
    let before = (content(&w.path), links(&w));
    write(&w);
    done(&w);
    let after = (content(&w.path), links(&w));
    assert_ne!(after, before, "the write changed nothing");
    for _ in 0..2 {
        undo(&w.path).unwrap();
        assert_eq!((content(&w.path), links(&w)), before, "undo");
        assert_sound(&w.path);
        let label = history_labels(&w.path).unwrap().undo_label;
        assert_eq!(label, None, "it was one step");
        redo(&w.path).unwrap();
        assert_eq!((content(&w.path), links(&w)), after, "redo");
        assert_sound(&w.path);
    }
}

#[test]
fn a_change_of_knowers_moves_the_link_in_the_same_step() {
    check(
        world(),
        |w| {
            let mut list = entries(&w.path, w.duke);
            list[0].known_by = hidden_by(&[w.duke]);
            list[1].known_by = nobody();
            w.write(w.duke, "", list);
        },
        |w| {
            assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.duke]);
            assert_known_by(&w.path, w.link(w.duke, w.mill), &[]);
        },
    );
}

#[test]
fn moving_a_mention_into_public_text_is_one_step() {
    check(
        world(),
        |w| {
            let mut list = entries(&w.path, w.duke);
            list[1].text = "He pays.".into();
            w.write(w.duke, &format!("Owns {}.", w.at(w.mill)), list);
        },
        |w| {
            assert_public(&w.path, w.link(w.duke, w.mill));
            assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas]);
        },
    );
}

#[test]
fn a_public_mention_beside_the_secret_one_is_undone_to_a_secret_link() {
    check(
        world(),
        |w| {
            let text = format!("Seen with {}.", w.at(w.guard));
            set_node_text(&w.path, w.duke, TextField::Trait(0), &text, None).unwrap();
        },
        |w| assert_public(&w.path, w.link(w.duke, w.guard)),
    );
}

#[test]
fn an_edge_that_becomes_secret_gets_its_own_audiences_back_on_undo() {
    let w = cards();
    let text = format!("Serves {}.", w.at(w.guard));
    w.write(w.duke, &text, vec![]);
    let link = w.link(w.duke, w.guard);
    set_edge_known_by(&w.path, link, only(&[w.ysra, w.mill])).unwrap();
    clear_undo_history(&w.path);
    check(
        w,
        |w| w.write(w.duke, "", vec![secret(&text, &[w.silas])]),
        |w| {
            assert_known_by(&w.path, link, &[w.silas]);
            let own = rows(&open(&w.path), "SELECT edge_id FROM edge_audiences");
            assert!(own.is_empty(), "{own:?}");
        },
    );
}

#[test]
fn removing_a_secret_is_one_step_with_its_links() {
    check(
        world(),
        |w| w.write(w.duke, "", entries(&w.path, w.duke)[..1].to_vec()),
        |w| {
            assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas]);
            assert!(w.edges(w.duke, w.mill).is_empty());
        },
    );
    check(
        world(),
        |w| w.write(w.duke, "", vec![]),
        |w| assert!(w.edges(w.duke, w.guard).is_empty()),
    );
}

#[test]
fn naming_another_node_in_the_same_save_is_undone_exactly() {
    // The link to the Mill goes and one to Silas comes, which may take its id.
    check(
        world(),
        |w| {
            let mut list = entries(&w.path, w.duke);
            list[1].text = format!("He pays {}.", w.at(w.silas));
            w.write(w.duke, "", list);
        },
        |w| {
            assert!(w.edges(w.duke, w.mill).is_empty());
            assert_known_by(&w.path, w.link(w.duke, w.silas), &[w.ysra]);
        },
    );
}

#[test]
fn swapping_a_secret_for_a_new_one_that_names_the_same_node_is_undone_exactly() {
    // The new secret may take the id of the one deleted in the same save. It has other knowers.
    check(
        world(),
        |w| {
            let mut list = entries(&w.path, w.duke);
            list[1] = secret(format!("He burned {}.", w.at(w.mill)), &[w.duke]);
            w.write(w.duke, "", list);
        },
        |w| {
            assert_known_by(&w.path, w.link(w.duke, w.mill), &[w.duke]);
            assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas]);
        },
    );
}

#[test]
fn deleting_a_knower_the_holder_or_the_named_node_is_undone_with_the_links() {
    check(
        world(),
        |w| {
            delete_node(&w.path, w.ysra).unwrap();
        },
        |w| {
            assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas]);
            assert_known_by(&w.path, w.link(w.duke, w.mill), &[]);
        },
    );
    check(
        world(),
        |w| {
            delete_node(&w.path, w.duke).unwrap();
        },
        |w| assert!(links(w).is_empty()),
    );
    check(
        world(),
        |w| {
            delete_node(&w.path, w.mill).unwrap();
        },
        |w| {
            assert_eq!(links(w).len(), 1);
            assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas, w.ysra]);
        },
    );
}

#[test]
fn renaming_the_named_node_is_undone_and_the_link_stays_known_by_the_same() {
    check(
        world(),
        |w| {
            let content = CardContent {
                title: "Wolf Guard".into(),
                ..Default::default()
            };
            save_card(&w.path, w.guard, content, None).unwrap();
        },
        |w| assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas, w.ysra]),
    );
}

#[test]
fn renaming_or_reversing_a_link_is_undone_exactly() {
    check(
        world(),
        |w| {
            rename_edge(&w.path, w.link(w.duke, w.mill), "secretly owns").unwrap();
        },
        |w| assert_known_by(&w.path, w.link(w.duke, w.mill), &[w.ysra]),
    );
    check(
        world(),
        |w| {
            reverse_edge(&w.path, w.link(w.duke, w.mill)).unwrap();
        },
        |w| assert_known_by(&w.path, w.link(w.mill, w.duke), &[w.ysra]),
    );
}

#[test]
fn a_renamed_link_left_without_its_secret_gets_its_knowers_back_on_undo() {
    let w = world();
    let link = w.link(w.duke, w.mill);
    rename_edge(&w.path, link, "secretly owns").unwrap();
    clear_undo_history(&w.path);
    check(
        w,
        |w| w.write(w.duke, "", entries(&w.path, w.duke)[..1].to_vec()),
        |w| assert_known_by(&w.path, link, &[]),
    );
}

#[test]
fn typing_a_mention_over_several_autosaves_is_one_step_with_its_link() {
    check(
        world(),
        |w| {
            let group = Some("node:5:secret:new-1");
            let list = entries(&w.path, w.duke);
            let save = |text: String| {
                let mut typed = list.clone();
                let mut new = secret(text, &[w.silas]);
                new.id = entries(&w.path, w.duke).get(2).and_then(|s| s.id);
                typed.push(new);
                w.write_in(w.duke, "", typed, group);
            };
            save("She is".into());
            save(format!("She is {}", w.at(w.ysra)));
            save("She is".into());
            save(format!("She is {} again.", w.at(w.ysra)));
        },
        |w| assert_known_by(&w.path, w.link(w.duke, w.ysra), &[w.silas]),
    );
}

#[test]
fn typing_that_ends_where_it_began_leaves_no_step_on_a_card_with_secret_links() {
    // A save writes to a secret link only what differs. A write of the same values would stay in the step, and the DM
    // would get an Undo that does nothing.
    let w = world();
    let before = content(&w.path);
    let list = entries(&w.path, w.duke);
    for hook in ["T", "Th", ""] {
        w.write_in(w.duke, hook, list.clone(), Some("node:5:hook"));
    }
    assert_eq!(content(&w.path), before);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
}

#[test]
fn retyping_a_mention_within_one_group_keeps_who_knows_the_link() {
    // The link goes and comes back inside the step, so undo and redo must not lose its row.
    check(
        world(),
        |w| {
            let group = Some("node:5:secret:2");
            let mill = w.at(w.mill);
            for text in ["He pays.".to_string(), format!("He pays for {mill}.")] {
                let mut list = entries(&w.path, w.duke);
                list[1].text = text;
                w.write_in(w.duke, "", list, group);
            }
        },
        |w| {
            assert_known_by(&w.path, w.link(w.duke, w.mill), &[w.ysra]);
            assert_known_by(&w.path, w.link(w.duke, w.guard), &[w.silas]);
        },
    );
}

#[test]
fn a_reversed_link_whose_secret_goes_in_the_same_save_is_undone_exactly() {
    let reversed = || {
        let w = world();
        let link = w.link(w.duke, w.guard);
        reverse_edge(&w.path, link).unwrap();
        clear_undo_history(&w.path);
        (w, link)
    };

    let (w, link) = reversed();
    check(
        w,
        |w| w.write(w.duke, &format!("Seen with {}.", w.at(w.guard)), vec![]),
        |w| assert_public(&w.path, link),
    );

    let (w, link) = reversed();
    check(
        w,
        |w| {
            let text = format!("He is the brother of {}.", w.at(w.guard));
            w.write(w.duke, "", vec![secret(text, &[w.duke])]);
        },
        |w| assert_known_by(&w.path, link, &[w.duke]),
    );
}

#[test]
fn each_change_of_the_list_is_its_own_step() {
    let w = world();
    let link = w.link(w.duke, w.mill);
    let steps = [vec![w.silas], vec![], vec![w.silas, w.duke]];
    for knowers in &steps {
        let mut list = entries(&w.path, w.duke);
        list[1].known_by = secret_to(&knowers);
        w.write(w.duke, "", list);
    }
    for knowers in [&steps[1], &steps[0], &vec![w.ysra]] {
        undo(&w.path).unwrap();
        assert_known_by(&w.path, link, knowers);
    }
    for knowers in &steps {
        redo(&w.path).unwrap();
        assert_known_by(&w.path, link, knowers);
    }
    assert_eq!(list_nodes(&w.path).unwrap().len(), 5);
}
