//! Secret links (ADR 0034, secrets-and-knowers ticket 06): an `@` mention in a secret makes an Edge known only to those who
//! know the secret, and the Edge follows the secret and its text. An empty list of knowers is nobody, never everyone.
//! These tests use no Edge.secret, so who knows an Edge is read from View as and from the list behind its badge.
mod support;

use support::links::{assert_known_by, assert_public, cards, secret};
use support::{as_list, open, rows};
use world_engine::{
    create_edge, delete_node, edges_of_node, get_edge, get_node, rename_edge, reverse_edge,
    set_edge_audiences, set_node_text, update_node, NodeContent, TextField,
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

    let mut left = as_list(&w.path, w.duke);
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
        let mut list = as_list(&w.path, w.duke);
        list[0].knower_ids = knowers.clone();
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
    set_edge_audiences(&w.path, link, &[w.ysra]).unwrap();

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

    let mut list = as_list(&w.path, w.duke);
    list[0].knower_ids = vec![w.ysra];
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
        let mut list = as_list(&w.path, w.duke);
        if removed {
            list.clear();
        } else {
            list[0].text = "He reports to no one.".into();
        }

        w.write(w.duke, "", list);

        assert_eq!(w.link(w.duke, w.guard), link, "secret removed: {removed}");
        assert_known_by(&w.path, link, &[]);

        // A later save changes nothing, and a new secret that names the Node says again who knows the link.
        w.write(w.duke, "Of the marches.", as_list(&w.path, w.duke));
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
    w.write(w.duke, "Of the marches.", as_list(&w.path, w.duke));
    assert_known_by(&w.path, link, &[w.silas]);
}

// ---- the Nodes at its ends ---------------------------------------------------------------------

#[test]
fn renaming_the_named_node_or_the_holder_leaves_the_link_as_it_was() {
    let w = cards();
    let link = w.duke_reports(&[w.silas]);
    for (id, title) in [(w.guard, "Wolf Guard"), (w.duke, "Duke Perrin II")] {
        let content = NodeContent {
            title: title.into(),
            secrets: as_list(&w.path, id),
            ..Default::default()
        };
        update_node(&w.path, id, content, None).unwrap();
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
