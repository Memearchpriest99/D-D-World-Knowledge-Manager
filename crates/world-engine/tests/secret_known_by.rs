//! Known by on a DM Secret (ADR 0034, amendment of 2026-12-30, known-by ticket 04): each secret says who knows it
//! (Everyone, Only these, or Nobody) and whether they are hiding it, and a secret link takes its Known by from the
//! secrets behind it. The card saves the whole list of secrets with `save_card`. Tests call the public engine API on
//! real temporary World files.
mod support;

use std::path::Path;

use support::links::{
    assert_known, assert_public, cards, choice, entries, everyone, hidden_by, new_entry, nobody,
    only, secret, sent_back, viewers, Cards,
};
use support::{as_list, assert_sound, content, open};
use world_engine::{
    clear_undo_history, create_edge, create_node, delete_edge, delete_node, edge_audiences_of_node,
    edge_known_by_of_node, get_edge, get_node, history_labels, list_unplaced, neighbourhood_page,
    redo, rename_edge, reverse_edge, save_card, set_edge_known_by, set_undo_clock, tree_view, undo,
    AudienceNode, EdgeFilter, EngineError, HopLimit, KnownBy, KnownByContent, KnownByLevel,
    KnownByScope, Node,
};

const LIE: &str = "He is a changeling.";

/// The Known by of each of the Duke's secrets, in the DM's order.
fn all(w: &Cards) -> Vec<KnownBy> {
    get_node(&w.path, w.duke)
        .unwrap()
        .secrets
        .into_iter()
        .map(|s| s.known_by.expect("the DM reads who knows a secret"))
        .collect()
}

/// The Known by of the Duke's only secret.
#[track_caller]
fn the_only(w: &Cards) -> KnownBy {
    let mut found = all(w);
    assert_eq!(found.len(), 1);
    found.remove(0)
}

/// Gives the Duke's secret at this place in the list another Known by, as the card does.
fn set(w: &Cards, place: usize, known_by: KnownByContent) {
    let mut list = entries(&w.path, w.duke);
    list[place].known_by = known_by;
    w.save(list);
}

/// The Duke with one secret that names no Node, and an empty Undo history.
fn duke(known_by: KnownByContent) -> Cards {
    let w = cards();
    w.save(vec![new_entry(LIE, known_by)]);
    clear_undo_history(&w.path);
    w
}

/// The Duke with one secret for each Known by, each naming the Boar Guard. They all make the same link, which is
/// returned. The Undo history is empty.
fn linked(known_by: impl Fn(&Cards) -> Vec<KnownByContent>) -> (Cards, i64) {
    let w = cards();
    let list = known_by(&w).into_iter().enumerate().map(|(i, known)| {
        let text = format!("Reason {i} to fear {}.", w.at(w.guard));
        new_entry(text, known)
    });
    w.save(list.collect());
    let link = w.link(w.duke, w.guard);
    clear_undo_history(&w.path);
    (w, link)
}

fn as_known_to(audience: i64) -> EdgeFilter {
    EdgeFilter {
        audience: Some(audience),
        ..EdgeFilter::default()
    }
}

/// The Duke in every answer that takes a View and carries whole Nodes, by the query's name.
fn seen(w: &Cards, filter: EdgeFilter) -> Vec<(&'static str, Node)> {
    let hood = neighbourhood_page(&w.path, w.duke, HopLimit::All, 0, filter).unwrap();
    let tree = tree_view(&w.path, None, HopLimit::All, 0, true, filter).unwrap();
    let unplaced = list_unplaced(&w.path, 0, filter).unwrap();
    let hood = hood.nodes.into_iter().map(|n| ("neighbourhood", n.node));
    let tree = tree.nodes.into_iter().map(|n| ("tree_view", n.node));
    let unplaced = unplaced.nodes.into_iter().map(|n| ("list_unplaced", n));
    let found: Vec<_> = hood
        .chain(tree)
        .chain(unplaced)
        .filter(|(_, n)| n.id == w.duke)
        .collect();
    assert!(!found.is_empty(), "the Duke himself is no secret");
    found
}

/// Whether this Audience sees the Duke's only secret, which every answer must agree on.
#[track_caller]
fn sees(w: &Cards, audience: i64) -> bool {
    let shown: Vec<bool> = seen(w, as_known_to(audience))
        .iter()
        .map(|(_, n)| !n.secrets.is_empty())
        .collect();
    assert!(shown.iter().all(|s| *s == shown[0]), "{shown:?}");
    shown[0]
}

// ---- the value and its level -------------------------------------------------------------------

#[test]
fn each_choice_is_stored_and_has_its_level() {
    let w = duke(nobody());
    let id = entries(&w.path, w.duke)[0].id;
    for (sent, level) in [
        (only(&[w.silas]), KnownByLevel::LittleKnown),
        (hidden_by(&[w.silas, w.ysra]), KnownByLevel::Secret),
        (nobody(), KnownByLevel::Unknown),
        (everyone(), KnownByLevel::Public),
        (nobody(), KnownByLevel::Unknown),
    ] {
        let mut list = entries(&w.path, w.duke);
        list[0].known_by = sent.clone();

        let saved = save_card(&w.path, w.duke, w.card("", list), None).unwrap();

        let known = the_only(&w);
        assert_eq!(sent_back(&known), sent);
        assert_eq!(known.level, level);
        assert_eq!(saved.secrets[0].known_by, Some(known), "what it returns");
        assert_eq!(entries(&w.path, w.duke)[0].id, id, "the same secret");
    }
}

#[test]
fn a_new_secret_can_start_with_any_choice() {
    let w = cards();
    let sent = [everyone(), only(&[w.ysra]), hidden_by(&[w.duke]), nobody()];

    w.save(sent.iter().map(|k| new_entry(LIE, k.clone())).collect());

    let known: Vec<KnownByContent> = all(&w).iter().map(sent_back).collect();
    assert_eq!(known, sent, "the Duke may know his own secret");
}

#[test]
fn the_knowers_are_named_lowest_id_first_and_each_once() {
    let w = cards();

    w.save(vec![new_entry(LIE, only(&[w.ysra, w.silas, w.ysra]))]);

    let knower = |id, title: &str| AudienceNode {
        id,
        title: title.into(),
    };
    assert_eq!(
        the_only(&w).knowers,
        [knower(w.silas, "Silas Quint"), knower(w.ysra, "Lady Ysra")]
    );
}

#[test]
fn being_hidden_and_the_knowers_are_kept_only_with_only_these() {
    for scope in [KnownByScope::Everyone, KnownByScope::Nobody] {
        let w = cards();
        w.save(vec![new_entry(LIE, hidden_by(&[w.silas]))]);

        set(&w, 0, choice(scope, true, &[w.silas]));

        assert_eq!(sent_back(&the_only(&w)), choice(scope, false, &[]));
        // Nothing of the old choice comes back with Only these.
        set(&w, 0, only(&[w.ysra]));
        assert_eq!(sent_back(&the_only(&w)), only(&[w.ysra]));
    }
}

#[test]
fn a_change_of_text_or_order_keeps_each_secrets_known_by() {
    let w = cards();
    let sent = [everyone(), only(&[w.ysra]), hidden_by(&[w.silas]), nobody()];
    w.save(sent.iter().map(|k| new_entry(LIE, k.clone())).collect());

    let mut list = entries(&w.path, w.duke);
    list.reverse();
    list[1].text = "He gambles.".into();
    w.save(list);

    let known: Vec<KnownByContent> = all(&w).iter().map(sent_back).collect();
    let reversed: Vec<KnownByContent> = sent.into_iter().rev().collect();
    assert_eq!(known, reversed);
}

// ---- what is refused ---------------------------------------------------------------------------

/// The card's save with this Known by is refused, and nothing on the card is saved.
#[track_caller]
fn refusal(w: &Cards, known_by: KnownByContent) -> EngineError {
    let before = content(&w.path);
    let mut list = entries(&w.path, w.duke);
    list[0].text = "He gambles.".into();
    list[0].known_by = known_by;
    let card = w.card("Of the marches.", list);

    let refused = save_card(&w.path, w.duke, card, None).unwrap_err();

    assert_eq!(content(&w.path), before);
    assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
    refused
}

#[test]
fn only_these_with_nobody_picked_is_refused_and_nothing_is_saved() {
    let w = duke(nobody());
    for sent in [only(&[]), hidden_by(&[])] {
        let refused = refusal(&w, sent);
        assert!(matches!(refused, EngineError::NoKnowers), "{refused:?}");
    }
}

#[test]
fn a_knower_that_does_not_exist_is_refused_and_nothing_is_saved() {
    let w = duke(nobody());
    let refused = refusal(&w, only(&[w.silas, 9_999]));
    assert!(
        matches!(refused, EngineError::NodeNotFound(9_999)),
        "{refused:?}"
    );
}

#[test]
fn a_blank_secret_is_dropped_whatever_its_known_by_says() {
    let w = cards();

    w.save(vec![
        new_entry("  ", only(&[])),
        new_entry(LIE, only(&[w.silas])),
        new_entry("", hidden_by(&[9_999])),
    ]);

    assert_eq!(sent_back(&the_only(&w)), only(&[w.silas]));
}

// ---- Undo --------------------------------------------------------------------------------------

#[test]
fn each_change_of_known_by_is_one_step_and_redo_restores_it_exactly() {
    let (w, link) = linked(|_| vec![nobody()]);
    // Each change starts from the one before it, so every scope is both left and entered.
    for sent in [
        only(&[w.silas]),
        hidden_by(&[w.silas]),
        nobody(),
        hidden_by(&[w.ysra, w.mill]),
        everyone(),
        nobody(),
        everyone(),
        only(&[w.ysra]),
    ] {
        clear_undo_history(&w.path);
        let before = content(&w.path);
        let was = sent_back(&the_only(&w));
        set(&w, 0, sent.clone());
        let after = content(&w.path);

        for _ in 0..2 {
            let labels = history_labels(&w.path).unwrap();
            assert_eq!(labels.undo_label.as_deref(), Some("Edit Node Duke Perrin"));
            undo(&w.path).unwrap();
            assert_eq!(content(&w.path), before);
            assert_known(&w.path, link, &was);
            assert_eq!(history_labels(&w.path).unwrap().undo_label, None);
            redo(&w.path).unwrap();
            assert_eq!(content(&w.path), after);
            assert_eq!(sent_back(&the_only(&w)), sent);
            assert_known(&w.path, link, &sent);
            assert_sound(&w.path);
        }
    }
}

#[test]
fn changes_with_no_group_are_a_step_each_however_quick_they_are() {
    set_undo_clock(|| 1_000);
    let w = duke(nobody());
    let mut typed = entries(&w.path, w.duke);
    typed[0].text = "He gambles.".into();
    w.save_in(typed, Some("typing in the card"));
    set(&w, 0, only(&[w.silas]));
    set(&w, 0, hidden_by(&[w.silas]));

    undo(&w.path).unwrap();
    assert_eq!(sent_back(&the_only(&w)), only(&[w.silas]));
    undo(&w.path).unwrap();
    assert_eq!(sent_back(&the_only(&w)), nobody());
    assert_eq!(entries(&w.path, w.duke)[0].text, "He gambles.");
    undo(&w.path).unwrap();
    assert_eq!(entries(&w.path, w.duke)[0].text, LIE);
}

/// Runs `same`, a save of what the card already has, with one step to undo and one to redo in the history. It must
/// change nothing, record no step and keep the redo.
#[track_caller]
fn assert_no_step(w: &Cards, same: impl Fn()) {
    clear_undo_history(&w.path);
    create_node(&w.path, "Fenwick").unwrap();
    create_node(&w.path, "Marrow").unwrap();
    undo(&w.path).unwrap();
    let before = content(&w.path);
    let labels = history_labels(&w.path).unwrap();
    assert_eq!(labels.undo_label.as_deref(), Some("Create Node Fenwick"));
    assert_eq!(labels.redo_label.as_deref(), Some("Create Node Marrow"));

    same();

    assert_eq!(content(&w.path), before);
    assert_eq!(
        history_labels(&w.path).unwrap(),
        labels,
        "no step, and redo is kept"
    );
    redo(&w.path).unwrap();
    undo(&w.path).unwrap();
    undo(&w.path).unwrap();
}

#[test]
fn saving_the_known_by_a_secret_already_has_records_no_step_and_keeps_redo() {
    let w = duke(nobody());
    for (saved, same) in [
        (everyone(), everyone()),
        // What the scope drops is not a difference.
        (everyone(), choice(KnownByScope::Everyone, true, &[w.silas])),
        (nobody(), nobody()),
        (nobody(), choice(KnownByScope::Nobody, true, &[w.silas])),
        (only(&[w.silas]), only(&[w.silas])),
        // Nor are the order of the knowers and a repeat.
        (
            hidden_by(&[w.silas, w.ysra]),
            hidden_by(&[w.ysra, w.silas, w.ysra]),
        ),
    ] {
        set(&w, 0, saved);
        assert_no_step(&w, || set(&w, 0, same.clone()));
    }
}

#[test]
fn saving_an_unchanged_card_with_all_its_text_records_no_step_and_keeps_redo() {
    let (w, _) = linked(|_| vec![everyone(), nobody()]);
    let card = |w: &Cards| {
        let mut card = w.card("Of the marches.", entries(&w.path, w.duke));
        card.traits = vec!["Rides a grey horse".into()];
        card
    };
    save_card(&w.path, w.duke, card(&w), None).unwrap();
    assert_no_step(&w, || {
        save_card(&w.path, w.duke, card(&w), None).unwrap();
    });
}

#[test]
fn undoing_the_removal_of_a_secret_brings_its_known_by_back() {
    let (w, link) = linked(|_| vec![nobody()]);
    for sent in [everyone(), only(&[w.silas]), hidden_by(&[w.ysra])] {
        set(&w, 0, sent.clone());
        w.save(vec![]);
        assert!(get_edge(&w.path, link).is_err(), "the link went with it");

        undo(&w.path).unwrap();

        assert_eq!(sent_back(&the_only(&w)), sent);
        assert_known(&w.path, link, &sent);
    }
}

// ---- View as -----------------------------------------------------------------------------------

#[test]
fn view_as_shows_a_secret_and_its_link_exactly_when_the_audience_knows_it() {
    let (w, link) = linked(|_| vec![nobody()]);
    let nodes = [w.silas, w.ysra, w.guard, w.mill, w.duke];
    for (sent, knows) in [
        (nobody(), vec![]),
        (only(&[w.silas]), vec![w.silas]),
        (hidden_by(&[w.silas, w.ysra]), vec![w.silas, w.ysra]),
        (everyone(), nodes.to_vec()),
    ] {
        set(&w, 0, sent.clone());
        for node in nodes {
            assert_eq!(sees(&w, node), knows.contains(&node), "{node}: {sent:?}");
        }
        assert_eq!(viewers(&w.path, link), knows, "the link: {sent:?}");
    }
}

#[test]
fn view_as_never_says_who_knows_a_secret_or_that_it_is_hidden() {
    let w = duke(nobody());
    for sent in [everyone(), only(&[w.silas]), hidden_by(&[w.silas])] {
        set(&w, 0, sent);
        for (query, node) in seen(&w, as_known_to(w.silas)) {
            assert_eq!(node.secrets[0].text, LIE, "{query}");
            assert_eq!(node.secrets[0].known_by, None, "{query}");
        }
        for (query, node) in seen(&w, EdgeFilter::default()) {
            assert!(node.secrets[0].known_by.is_some(), "{query} for the DM");
        }
    }
}

#[test]
fn a_node_whose_only_text_is_a_secret_everyone_knows_is_no_stub_to_an_audience() {
    for (sent, stub) in [(everyone(), false), (nobody(), true)] {
        let w = duke(sent);
        for (query, node) in seen(&w, as_known_to(w.silas)) {
            assert_eq!(node.stub, stub, "{query}");
        }
    }
}

#[test]
fn a_secret_for_only_these_with_no_knower_left_reads_as_known_to_nobody() {
    // Deleting the only knower stores Nobody. A damaged file can still hold Only these with no knower, which must read the
    // same and never as known to everyone.
    for sent in [only, hidden_by] {
        for deleted in [true, false] {
            let (w, link) = linked(|_| vec![nobody()]);
            set(&w, 0, sent(&[w.silas]));
            if deleted {
                delete_node(&w.path, w.silas).unwrap();
            } else {
                open(&w.path)
                    .execute("DELETE FROM secret_knowers", [])
                    .unwrap();
                // A write by the engine moves the revision, so no answer comes from a graph read before the change.
                create_node(&w.path, "Fenwick").unwrap();
            }

            let known = the_only(&w);
            assert_eq!(sent_back(&known), nobody());
            assert_eq!(known.level, KnownByLevel::Unknown);
            assert_known(&w.path, link, &nobody());
            for node in [w.ysra, w.guard, w.mill, w.duke] {
                assert!(!sees(&w, node), "{node}");
            }

            // The card still saves its other text, with the Known by it was given.
            let card = w.card("Of the marches.", entries(&w.path, w.duke));
            save_card(&w.path, w.duke, card, None).unwrap();
            assert_eq!(sent_back(&the_only(&w)), nobody());
            assert_no_step(&w, || {
                let card = w.card("Of the marches.", entries(&w.path, w.duke));
                save_card(&w.path, w.duke, card, None).unwrap();
            });
        }
    }
}

#[test]
fn deleting_one_of_the_knowers_leaves_the_rest_and_whether_they_hide_it() {
    for sent in [only, hidden_by] {
        let (w, link) = linked(|_| vec![nobody()]);
        set(&w, 0, sent(&[w.silas, w.ysra]));

        delete_node(&w.path, w.silas).unwrap();

        assert_eq!(sent_back(&the_only(&w)), sent(&[w.ysra]));
        assert_known(&w.path, link, &sent(&[w.ysra]));
    }
}

// ---- secret links ------------------------------------------------------------------------------

#[test]
fn a_link_from_one_secret_has_the_known_by_of_that_secret() {
    let (w, link) = linked(|_| vec![nobody()]);
    for sent in [
        everyone(),
        only(&[w.silas]),
        hidden_by(&[w.silas, w.ysra]),
        nobody(),
    ] {
        set(&w, 0, sent.clone());
        assert_known(&w.path, link, &sent);
        assert!(get_edge(&w.path, link).unwrap().secret, "still a link");
    }
}

#[test]
fn a_link_from_two_secrets_puts_their_known_by_together() {
    let w = cards();
    let (silas, ysra) = (w.silas, w.ysra);
    for (a, b, expected) in [
        // Everyone, if any secret behind it is known to everyone.
        (everyone(), everyone(), everyone()),
        (everyone(), nobody(), everyone()),
        (everyone(), only(&[silas]), everyone()),
        (everyone(), hidden_by(&[silas]), everyone()),
        // Otherwise all their knowers, hidden only when every secret that has knowers is.
        (
            hidden_by(&[silas]),
            hidden_by(&[ysra]),
            hidden_by(&[silas, ysra]),
        ),
        (
            hidden_by(&[silas]),
            hidden_by(&[silas]),
            hidden_by(&[silas]),
        ),
        (hidden_by(&[silas]), only(&[ysra]), only(&[silas, ysra])),
        (hidden_by(&[silas]), only(&[silas]), only(&[silas])),
        (only(&[silas]), only(&[ysra]), only(&[silas, ysra])),
        // A secret nobody knows has no knowers, so it does not decide.
        (hidden_by(&[silas]), nobody(), hidden_by(&[silas])),
        (only(&[silas]), nobody(), only(&[silas])),
        (nobody(), nobody(), nobody()),
    ] {
        for order in [[a.clone(), b.clone()], [b.clone(), a.clone()]] {
            // The ids of the Nodes are the same in every World made by `cards`.
            let (w, link) = linked(|_| order.to_vec());
            assert_known(&w.path, link, &expected);
        }
    }
}

#[test]
fn a_secret_with_no_knower_left_does_not_open_a_hidden_link() {
    // It is stored as Only these and not hidden, but it has no knowers, so it does not count.
    let (w, link) = linked(|_| vec![nobody(), nobody()]);
    set(&w, 0, only(&[w.mill]));
    set(&w, 1, hidden_by(&[w.silas]));
    assert_known(&w.path, link, &only(&[w.silas, w.mill]));

    delete_node(&w.path, w.mill).unwrap();

    assert_known(&w.path, link, &hidden_by(&[w.silas]));
}

#[test]
fn a_link_follows_every_change_of_the_secrets_behind_it() {
    let (w, link) = linked(|w| vec![everyone(), hidden_by(&[w.silas])]);
    assert_public(&w.path, link);

    set(&w, 0, nobody());
    assert_known(&w.path, link, &hidden_by(&[w.silas]));

    set(&w, 0, only(&[w.ysra]));
    assert_known(&w.path, link, &only(&[w.silas, w.ysra]));

    let mut list = entries(&w.path, w.duke);
    list.remove(1);
    w.save(list);
    assert_known(&w.path, link, &only(&[w.ysra]));

    let mut list = entries(&w.path, w.duke);
    list[0].text = "He gambles.".into();
    w.save(list);
    assert!(get_edge(&w.path, link).is_err(), "no secret names it now");
}

#[test]
fn a_renamed_or_reversed_link_still_takes_its_known_by_from_its_secret() {
    let (w, link) = linked(|w| vec![only(&[w.silas])]);
    rename_edge(&w.path, link, "fears").unwrap();
    let reversed = reverse_edge(&w.path, link).unwrap();
    assert_eq!(reversed.level, Some(KnownByLevel::LittleKnown));
    for sent in [everyone(), nobody(), hidden_by(&[w.ysra])] {
        set(&w, 0, sent.clone());
        assert_known(&w.path, link, &sent);
    }

    // A renamed link outlives its secret, and then nobody knows it.
    w.save(vec![]);
    assert_known(&w.path, link, &nobody());
}

#[test]
fn a_mention_in_public_text_still_takes_the_link_over_whatever_the_secret_says() {
    for sent in [everyone, nobody] {
        let (w, link) = linked(|_| vec![sent()]);
        let hook = format!("Seen with {}.", w.at(w.guard));

        let card = w.card(&hook, entries(&w.path, w.duke));
        save_card(&w.path, w.duke, card, None).unwrap();

        assert_public(&w.path, link);
        assert!(!get_edge(&w.path, link).unwrap().secret);
        // It is an ordinary Edge now, so it takes a Known by of its own.
        set_edge_known_by(&w.path, link, only(&[w.ysra])).unwrap();
        assert_known(&w.path, link, &only(&[w.ysra]));

        w.save(entries(&w.path, w.duke));

        assert!(get_edge(&w.path, link).unwrap().secret);
        assert_known(&w.path, link, &sent());
    }
}

#[test]
fn the_older_list_has_no_entry_for_a_link_everyone_knows() {
    let (w, link) = linked(|w| vec![everyone(), only(&[w.silas])]);
    for end in [w.duke, w.guard] {
        assert_eq!(edge_audiences_of_node(&w.path, end).unwrap(), []);
    }
    set(&w, 0, nobody());
    let listed = edge_audiences_of_node(&w.path, w.duke).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].edge_id, link);
}

// ---- setting it on the link itself -------------------------------------------------------------

/// The refusal of a Known by set on this link, which must change nothing.
#[track_caller]
fn link_refusal(path: &Path, link: i64) -> EngineError {
    clear_undo_history(path);
    let before = content(path);
    let refused = set_edge_known_by(path, link, everyone()).unwrap_err();
    assert_eq!(content(path), before);
    assert_eq!(history_labels(path).unwrap().undo_label, None);
    assert_eq!(refused.kind(), "SecretEdge");
    refused
}

#[test]
fn a_known_by_set_on_a_link_is_refused_and_the_message_names_its_secret() {
    let w = cards();
    let text = format!("Fears {}.", w.at(w.guard));
    w.save(vec![
        new_entry(LIE, nobody()),
        new_entry(text, only(&[w.silas])),
    ]);
    let link = w.link(w.duke, w.guard);

    let refused = link_refusal(&w.path, link);

    assert_eq!(
        refused.to_string(),
        format!(
            "Edge {link} is a secret link, so it follows its secret: secret 2 on \"Duke Perrin\". \
             Change who knows it there. Nothing was saved."
        )
    );
    assert!(
        matches!(&refused, EngineError::SecretEdge { edge_id, secrets }
            if *edge_id == link && secrets == &["secret 2 on \"Duke Perrin\""]),
        "{refused:?}"
    );
}

#[test]
fn the_refusal_names_every_secret_behind_the_link() {
    let (w, link) = linked(|_| vec![everyone(), nobody()]);
    assert_eq!(
        link_refusal(&w.path, link).to_string(),
        format!(
            "Edge {link} is a secret link, so it follows its secrets: secret 1 on \"Duke Perrin\", \
             secret 2 on \"Duke Perrin\". Change who knows it there. Nothing was saved."
        )
    );
}

#[test]
fn the_refusal_of_a_link_left_without_a_secret_says_that_no_secret_names_it() {
    let (w, link) = linked(|_| vec![everyone()]);
    rename_edge(&w.path, link, "fears").unwrap();
    w.save(vec![]);

    assert_eq!(
        link_refusal(&w.path, link).to_string(),
        format!(
            "Edge {link} is a secret link, so it follows its secret, and no secret names it now. \
             Delete it, or name its Node in a text again. Nothing was saved."
        )
    );
    delete_edge(&w.path, link).unwrap();
}

// ---- what the Edges list says about where it comes from ------------------------------------------

/// The secrets the one read of a Node's Edges names for this Edge.
#[track_caller]
fn named(w: &Cards, node: i64, edge: i64) -> Vec<String> {
    edge_known_by_of_node(&w.path, node)
        .unwrap()
        .into_iter()
        .find(|e| e.edge_id == edge)
        .expect("every Edge of a Node is listed")
        .secrets
}

#[test]
fn the_edges_of_either_end_name_every_secret_behind_a_link_as_the_refusal_does() {
    let (w, link) = linked(|w| vec![everyone(), nobody(), only(&[w.silas])]);
    let own = create_edge(&w.path, w.duke, w.guard, "commands", false)
        .unwrap()
        .id;
    let mut list = entries(&w.path, w.duke);
    list.insert(1, new_entry(LIE, nobody()));
    w.save(list);

    let expected = [1, 3, 4].map(|n| format!("secret {n} on \"Duke Perrin\""));
    for end in [w.duke, w.guard] {
        assert_eq!(named(&w, end, link), expected, "the card that holds them");
        assert_eq!(named(&w, end, own), [] as [&str; 0], "an ordinary Edge");
    }
    let refused = link_refusal(&w.path, link);
    assert!(
        matches!(&refused, EngineError::SecretEdge { secrets, .. } if *secrets == expected),
        "{refused:?}"
    );
}

#[test]
fn the_names_follow_the_order_of_the_secrets_and_the_title_of_their_card() {
    let (w, link) = linked(|_| vec![nobody()]);
    let mut list = entries(&w.path, w.duke);
    list.insert(0, new_entry(LIE, nobody()));
    let mut card = w.card("", list);
    card.title = "Duke Perrin II".into();

    save_card(&w.path, w.duke, card, None).unwrap();

    assert_eq!(named(&w, w.guard, link), ["secret 2 on \"Duke Perrin II\""]);
}

#[test]
fn links_from_several_cards_each_name_their_own_and_one_without_a_secret_names_none() {
    let (w, link) = linked(|_| vec![nobody()]);
    let text = format!("It hides {}.", w.at(w.guard));
    w.write(w.mill, "", vec![secret(text, &[])]);
    let other = w.link(w.mill, w.guard);
    assert_eq!(named(&w, w.guard, link), ["secret 1 on \"Duke Perrin\""]);
    assert_eq!(named(&w, w.guard, other), ["secret 1 on \"Old Mill\""]);

    rename_edge(&w.path, link, "fears").unwrap();
    w.save(vec![]);
    assert_eq!(named(&w, w.guard, link), [] as [&str; 0]);

    let hook = format!("Beside {}.", w.at(w.guard));
    w.write(w.mill, &hook, as_list(&w.path, w.mill));
    assert_eq!(named(&w, w.guard, other), [] as [&str; 0], "public now");
}

// ---- the older way to say who knows a secret ---------------------------------------------------

#[test]
fn the_old_operation_says_nobody_with_an_empty_list_and_hidden_with_any_other() {
    let (w, link) = linked(|_| vec![nobody()]);
    let text = entries(&w.path, w.duke)[0].text.clone();
    for before in [everyone(), only(&[w.silas]), nobody()] {
        for (ids, expected) in [
            (vec![], nobody()),
            (vec![w.silas], hidden_by(&[w.silas])),
            (vec![w.ysra, w.silas], hidden_by(&[w.silas, w.ysra])),
        ] {
            set(&w, 0, before.clone());
            let mut list = as_list(&w.path, w.duke);
            list[0].knower_ids = ids;

            w.write(w.duke, "", list);

            assert_eq!(sent_back(&the_only(&w)), expected);
            assert_known(&w.path, link, &expected);
        }
    }
    w.write(w.duke, "", vec![secret(text, &[w.ysra])]);
    assert_eq!(sent_back(&the_only(&w)), hidden_by(&[w.ysra]), "a new one");
}

#[test]
fn the_old_operation_with_what_the_card_already_has_records_no_step_and_keeps_redo() {
    let w = duke(nobody());
    for sent in [nobody(), hidden_by(&[w.silas])] {
        set(&w, 0, sent.clone());
        assert_no_step(&w, || w.write(w.duke, "", as_list(&w.path, w.duke)));
        assert_eq!(sent_back(&the_only(&w)), sent);
    }
}
