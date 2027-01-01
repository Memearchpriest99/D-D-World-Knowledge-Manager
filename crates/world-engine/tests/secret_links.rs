//! Secret links (ADR 0034, secrets-and-knowers ticket 06): an `@` mention in a secret makes an Edge known only to those who
//! know the secret, and the Edge follows the secret and its text. An empty list of knowers is nobody, never everyone.
//! These tests use no Edge.secret, so who knows an Edge is read from View as and from the list behind its badge.
mod support;

use support::links::{
    assert_known_by, assert_public, cards, entries, hidden_by, known_by, only, secret, secret_to,
    viewers, Cards,
};
use support::{open, rows};
use world_engine::{
    create_edge, delete_node, edges_of_node, get_edge, get_node, rename_edge, reverse_edge,
    save_card, set_edge_known_by, set_node_text, CardContent, KnownByLevel, TextField,
};

// ---- who knows the link ------------------------------------------------------------------------

#[test]
fn a_link_from_a_secret_is_known_by_whoever_knows_the_secret_and_nobody_else() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    // Not the Duke, who holds the secret, nor the Boar Guard, whom it names.
    assert_known_by(&w.path, link, &[w.silas]);
}

#[test]
fn a_link_from_a_secret_nobody_knows_is_known_by_nobody_and_not_by_everyone() {
    let w = cards();
    let link = w.duke_reports(&[]);
    assert_known_by(&w.path, link, &[]);
}

#[test]
fn two_secrets_that_name_one_node_make_one_link_known_by_whoever_knows_either() {
    let w = cards();
    let guard = w.at(w.guard);
    w.write(
        w.duke,
        "",
        vec![
            secret(format!("He reports to {guard}."), &[w.silas]),
            secret(format!("He pays {guard}."), &[w.silas, w.ysra]),
            secret(format!("He fears {guard}."), &[]),
        ],
    );
    let link = w.link(w.duke, w.guard);
    assert_known_by(&w.path, link, &[w.silas, w.ysra]);

    let mut left = entries(&w.path, w.duke);
    left.remove(1);
    w.write(w.duke, "", left.clone());
    assert_eq!(w.link(w.duke, w.guard), link, "the link is kept");
    assert_known_by(&w.path, link, &[w.silas]);

    left.remove(0);
    w.write(w.duke, "", left);
    assert_known_by(&w.path, link, &[]);
}

#[test]
fn one_secret_that_names_two_nodes_makes_two_links_it_alone_decides() {
    let w = cards();
    let text = format!("{} guards {}.", w.at(w.guard), w.at(w.mill));
    let gambles = secret("He gambles.", &[w.ysra]);
    w.write(w.duke, "", vec![secret(text, &[w.silas]), gambles]);
    for named in [w.guard, w.mill] {
        assert_known_by(&w.path, w.link(w.duke, named), &[w.silas]);
    }
}

#[test]
fn the_link_follows_each_change_of_the_secrets_known_by_list() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    for knowers in [vec![w.silas, w.duke], vec![w.ysra], vec![], vec![w.silas]] {
        let mut list = entries(&w.path, w.duke);
        list[0].known_by = secret_to(&knowers);
        w.write(w.duke, "", list);
        assert_eq!(w.link(w.duke, w.guard), link);
        assert_known_by(&w.path, link, &knowers);
    }
}

#[test]
fn deleting_the_only_knower_is_allowed_and_leaves_the_link_to_nobody() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    assert_known_by(&w.path, link, &[w.silas]);

    // On an ordinary Edge this delete is refused, because the Edge would become known to everyone.
    assert_eq!(delete_node(&w.path, w.silas).unwrap(), 0);

    assert_known_by(&w.path, link, &[]);
}

// ---- public text -------------------------------------------------------------------------------

#[test]
fn a_mention_in_public_text_too_makes_the_link_public() {
    for in_hook in [true, false] {
        let w = cards();
        let link = w.duke_reports(&[w.silas]);
        assert_known_by(&w.path, link, &[w.silas]);
        let text = format!("Seen with {}.", w.at(w.guard));
        let field = if in_hook {
            TextField::Hook
        } else {
            TextField::Trait(0)
        };

        set_node_text(&w.path, w.duke, field, &text, None).unwrap();
        assert_eq!(w.link(w.duke, w.guard), link, "the same Edge");
        assert_public(&w.path, link);

        // The secret still names the Node, so without the public mention the link is secret again.
        set_node_text(&w.path, w.duke, field, "", None).unwrap();
        assert_eq!(w.link(w.duke, w.guard), link);
        assert_known_by(&w.path, link, &[w.silas]);
    }
}

#[test]
fn a_mention_moved_between_public_text_and_a_secret_changes_the_link_at_once() {
    let w = cards();
    let text = format!("Serves {}.", w.at(w.guard));
    w.write(w.duke, &text, vec![]);
    let link = w.link(w.duke, w.guard);
    assert_public(&w.path, link);

    w.write(w.duke, "", vec![secret(&text, &[])]);
    assert_eq!(w.link(w.duke, w.guard), link);
    assert_known_by(&w.path, link, &[]);

    w.write(w.duke, &text, vec![]);
    assert_eq!(w.link(w.duke, w.guard), link);
    assert_public(&w.path, link);
}

#[test]
fn an_edge_that_becomes_secret_loses_the_audiences_it_had() {
    let w = cards();
    let text = format!("Serves {}.", w.at(w.guard));
    w.write(w.duke, &text, vec![]);
    let link = w.link(w.duke, w.guard);
    set_edge_known_by(&w.path, link, only(&[w.ysra])).unwrap();

    w.write(w.duke, "", vec![secret(&text, &[w.silas])]);

    assert_known_by(&w.path, link, &[w.silas]);
    let own = rows(&open(&w.path), "SELECT edge_id FROM edge_audiences");
    assert_eq!(own, [] as [String; 0], "the Edge holds no list of its own");
    w.write(w.duke, &text, vec![]);
    assert_public(&w.path, link);
}

// ---- the DM's own Edges ------------------------------------------------------------------------

#[test]
fn an_edge_the_dm_made_or_renamed_as_a_public_one_never_becomes_secret() {
    let w = cards();
    let own = create_edge(&w.path, w.duke, w.guard, "commands", false)
        .unwrap()
        .id;
    w.write(w.duke, &format!("Owns {}.", w.at(w.mill)), vec![]);
    let renamed = w.link(w.duke, w.mill);
    rename_edge(&w.path, renamed, "owns").unwrap();

    let text = format!("{} hides at {}.", w.at(w.guard), w.at(w.mill));
    w.write(w.duke, "", vec![secret(text, &[w.silas])]);

    // One Edge each: the mention makes no second one.
    assert_eq!(w.link(w.duke, w.guard), own);
    assert_eq!(w.link(w.duke, w.mill), renamed);
    assert_public(&w.path, own);
    assert_public(&w.path, renamed);
}

#[test]
fn an_edge_the_other_way_does_not_stand_in_for_the_link() {
    let w = cards();
    let back = create_edge(&w.path, w.guard, w.duke, "protects", false)
        .unwrap()
        .id;
    let link = w.duke_reports(&[w.silas]);
    assert_ne!(link, back);
    assert_known_by(&w.path, link, &[w.silas]);
    assert_public(&w.path, back);
}

// ---- a renamed link ----------------------------------------------------------------------------

#[test]
fn a_renamed_link_stays_secret_and_still_follows_the_known_by_list() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    rename_edge(&w.path, link, "secretly serves").unwrap();
    assert_known_by(&w.path, link, &[w.silas]);

    let mut list = entries(&w.path, w.duke);
    list[0].known_by = hidden_by(&[w.ysra]);
    w.write(w.duke, "", list);

    assert_eq!(w.link(w.duke, w.guard), link, "no second Edge");
    assert_known_by(&w.path, link, &[w.ysra]);
}

#[test]
fn a_renamed_link_becomes_public_when_public_text_mentions_the_node() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    rename_edge(&w.path, link, "secretly serves").unwrap();
    assert_known_by(&w.path, link, &[w.silas]);

    let hook = format!("Seen with {}.", w.at(w.guard));
    set_node_text(&w.path, w.duke, TextField::Hook, &hook, None).unwrap();

    assert_eq!(w.link(w.duke, w.guard), link);
    assert_public(&w.path, link);
    assert_eq!(
        get_edge(&w.path, link).unwrap().predicate,
        "secretly serves"
    );
}

#[test]
fn a_renamed_link_whose_secret_goes_stays_and_is_known_by_nobody() {
    for removed in [true, false] {
        let w = cards();
        let link = w.duke_reports(&[w.silas]);
        rename_edge(&w.path, link, "secretly serves").unwrap();
        let mut list = entries(&w.path, w.duke);
        if removed {
            list.clear();
        } else {
            list[0].text = "He reports to no one.".into();
        }

        w.write(w.duke, "", list);

        assert_eq!(w.link(w.duke, w.guard), link, "secret removed: {removed}");
        assert_known_by(&w.path, link, &[]);

        // A later save changes nothing, and a new secret that names the Node says again who knows the link.
        w.write(w.duke, "Of the marches.", entries(&w.path, w.duke));
        assert_known_by(&w.path, link, &[]);
        assert_eq!(w.duke_reports(&[w.ysra]), link);
        assert_known_by(&w.path, link, &[w.ysra]);
    }
}

#[test]
fn a_reversed_link_stays_secret_with_the_same_knowers_after_either_card_is_saved() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    reverse_edge(&w.path, link).unwrap();
    assert_known_by(&w.path, link, &[w.silas]);

    // The Boar Guard is its source now, and nothing on that card says why the link is secret.
    w.write(w.guard, "Wears a tusk.", vec![]);
    assert_known_by(&w.path, link, &[w.silas]);
    w.write(w.duke, "Of the marches.", entries(&w.path, w.duke));
    assert_known_by(&w.path, link, &[w.silas]);
}

#[test]
fn a_reversed_link_follows_its_holder_when_the_save_removes_the_secret_it_came_from() {
    let reversed = || {
        let w = cards();
        let link = w.duke_reports(&[w.silas]);
        reverse_edge(&w.path, link).unwrap();
        (w, link)
    };

    // The secret goes and public text names the Boar Guard instead, in one save.
    let (w, link) = reversed();
    let hook = format!("Seen with {}.", w.at(w.guard));
    w.write(w.duke, &hook, vec![]);
    assert_public(&w.path, link);

    // The secret goes and another that names the Boar Guard comes, in one save.
    let (w, link) = reversed();
    assert_eq!(entries(&w.path, w.duke).len(), 1);
    let text = format!("He is the brother of {}.", w.at(w.guard));
    w.write(w.duke, "", vec![secret(text, &[w.ysra])]);
    assert_known_by(&w.path, link, &[w.ysra]);
}

#[test]
fn public_text_at_the_other_end_does_not_open_a_link_that_a_secret_still_makes() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    reverse_edge(&w.path, link).unwrap();
    w.write(w.guard, &format!("Serves {}.", w.at(w.duke)), vec![]);
    assert_known_by(&w.path, link, &[w.silas]);
}

/// A renamed link between the Duke and the Boar Guard whose secret is gone, so that nobody knows it.
fn left_over(reversed: bool) -> (Cards, i64) {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    rename_edge(&w.path, link, "secretly serves").unwrap();
    if reversed {
        reverse_edge(&w.path, link).unwrap();
    }
    w.write(w.duke, "", vec![]);
    assert_known_by(&w.path, link, &[]);
    (w, link)
}

#[test]
fn a_link_without_a_secret_follows_whichever_end_names_the_other_next() {
    // Whether the save also makes a second Edge is left open, so only the link itself is looked at.
    for reversed in [false, true] {
        for duke_saves in [true, false] {
            let case = format!("reversed: {reversed}, the Duke is saved: {duke_saves}");
            let ends = |w: &Cards| {
                if duke_saves {
                    (w.duke, w.guard)
                } else {
                    (w.guard, w.duke)
                }
            };

            let (w, link) = left_over(reversed);
            let (saved, other) = ends(&w);
            let text = format!("Fears {}.", w.at(other));
            w.write(saved, "", vec![secret(&text, &[w.ysra])]);
            assert_eq!(viewers(&w.path, link), [w.ysra], "a secret, {case}");
            assert_known_by(&w.path, link, &[w.ysra]);

            let (w, link) = left_over(reversed);
            let (saved, other) = ends(&w);
            w.write(saved, &format!("Fears {}.", w.at(other)), vec![]);
            let level = known_by(&w.path, link).level;
            assert_eq!(level, KnownByLevel::Public, "public text, {case}");
            assert_public(&w.path, link);
        }
    }
}

#[test]
fn public_text_that_named_the_other_end_all_along_does_not_open_a_link_without_a_secret() {
    let w = cards();
    let hook = format!("Serves {}.", w.at(w.duke));
    w.write(w.guard, &hook, vec![]);
    let link = w.duke_reports(&[w.silas]);
    reverse_edge(&w.path, link).unwrap();
    w.write(w.duke, "", vec![]);
    assert_known_by(&w.path, link, &[]);

    set_node_text(&w.path, w.guard, TextField::Trait(0), "Tall.", None).unwrap();
    assert_known_by(&w.path, link, &[]);

    // Taken out and written again, it names the Duke newly.
    w.write(w.guard, "", vec![]);
    assert_known_by(&w.path, link, &[]);
    w.write(w.guard, &hook, vec![]);
    assert_public(&w.path, link);
}

#[test]
fn a_secret_beside_older_public_text_takes_the_link_only_once_that_text_goes() {
    let w = cards();
    let hook = format!("Serves {}.", w.at(w.duke));
    w.write(w.guard, &hook, vec![]);
    let link = w.duke_reports(&[w.silas]);
    reverse_edge(&w.path, link).unwrap();
    w.write(w.duke, "", vec![]);
    let row_count = || {
        let sql = format!("SELECT secret_id FROM secret_edges WHERE edge_id = {link}");
        rows(&open(&w.path), &sql).len()
    };
    let assert_left_alone = || {
        assert_known_by(&w.path, link, &[]);
        assert_eq!(row_count(), 0, "the link has no secret");
    };
    assert_left_alone();

    let text = format!("Spies on {}.", w.at(w.duke));
    w.write(w.guard, &hook, vec![secret(text, &[w.ysra])]);
    assert_left_alone();

    let content = CardContent {
        title: "Wolf Guard".into(),
        hook: hook.clone(),
        secrets: entries(&w.path, w.guard),
        ..Default::default()
    };
    save_card(&w.path, w.guard, content, None).unwrap();
    assert_left_alone();

    w.write(w.guard, "", entries(&w.path, w.guard));
    assert_known_by(&w.path, link, &[w.ysra]);
    assert_eq!(row_count(), 1);
}

#[test]
fn two_nodes_whose_secrets_name_each_other_have_a_link_each_that_follows_its_own_secret() {
    let w = cards();
    let from_duke = w.duke_reports(&[w.silas]);
    let text = format!("Spies on {}.", w.at(w.duke));
    w.write(w.guard, "", vec![secret(text, &[w.ysra])]);
    let from_guard = w.link(w.guard, w.duke);
    assert_known_by(&w.path, from_duke, &[w.silas]);
    assert_known_by(&w.path, from_guard, &[w.ysra]);

    let mut list = entries(&w.path, w.duke);
    list[0].known_by = hidden_by(&[w.mill]);
    w.write(w.duke, "", list);
    assert_known_by(&w.path, from_duke, &[w.mill]);
    assert_known_by(&w.path, from_guard, &[w.ysra]);

    w.write(w.guard, "", vec![]);
    assert!(w.edges(w.guard, w.duke).is_empty());
    assert_eq!(w.link(w.duke, w.guard), from_duke);
    assert_known_by(&w.path, from_duke, &[w.mill]);
}

// ---- the Nodes at its ends ---------------------------------------------------------------------

#[test]
fn renaming_the_named_node_or_the_holder_leaves_the_link_as_it_was() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    for (id, title) in [(w.guard, "Wolf Guard"), (w.duke, "Duke Perrin II")] {
        let content = CardContent {
            title: title.into(),
            secrets: entries(&w.path, id),
            ..Default::default()
        };
        save_card(&w.path, id, content, None).unwrap();
        assert_eq!(w.link(w.duke, w.guard), link);
        assert_known_by(&w.path, link, &[w.silas]);
    }
    let text = &get_node(&w.path, w.duke).unwrap().secrets[0].text;
    assert_eq!(
        text,
        &format!("He reports to @[Wolf Guard](node:{}).", w.guard)
    );
}

#[test]
fn deleting_the_named_node_takes_its_link_and_no_other() {
    let w = cards();
    let text = format!("{} guards {}.", w.at(w.guard), w.at(w.mill));
    w.write(w.duke, "", vec![secret(text, &[w.silas])]);
    let mill = w.link(w.duke, w.mill);

    assert_eq!(delete_node(&w.path, w.guard).unwrap(), 1);

    let left: Vec<i64> = edges_of_node(&w.path, w.duke)
        .unwrap()
        .iter()
        .map(|e| e.edge.id)
        .collect();
    assert_eq!(left, [mill]);
    assert_known_by(&w.path, mill, &[w.silas]);
}
