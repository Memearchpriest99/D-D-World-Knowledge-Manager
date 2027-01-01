//! Who a suggested Edge starts as known by (ADR 0034, amendment of 2026-12-30, known-by ticket 09): what both ends share,
//! narrowed to the Audience the notes name. The engine works it out and the review shows it. What accepting saves is in
//! `secret_proposals.rs`.
mod support;

use serde_json::json;
use support::links::{
    cards, everyone, hidden_by, known_by, nobody, node_known_by, only, sent_back, Cards,
};
use world_engine::{
    create_node, delete_node, list_labels, list_nodes, session_ai_request, session_proposals,
    set_node_known_by, set_node_labels, update_node, world_revision, AiPredicateSuggestion,
    AiSessionReply, KnownBy, KnownByContent, KnownByLevel, NodeContent, SessionAiRequest,
    SESSION_LOG_LABEL,
};

/// A Session Log with these bullets.
fn log(w: &Cards, bullets: Vec<String>) -> i64 {
    let log = create_node(&w.path, "Session 1").unwrap().id;
    let labels = list_labels(&w.path).unwrap();
    let label = labels.iter().find(|l| l.name == SESSION_LOG_LABEL).unwrap();
    set_node_labels(&w.path, log, &[label.id]).unwrap();
    let card = NodeContent {
        title: "Session 1".into(),
        traits: bullets,
        ..Default::default()
    };
    update_node(&w.path, log, card, None).unwrap();
    log
}

/// The one bullet names the Duke and the Boar Guard, and then says this.
fn paid(w: &Cards, more: &str) -> i64 {
    let bullet = format!("{} paid {}. {more}", w.at(w.duke), w.at(w.guard));
    log(w, vec![bullet])
}

/// Who the suggested Edge between these two Nodes starts as known by.
#[track_caller]
fn start(w: &Cards, log: i64, a: i64, b: i64) -> KnownBy {
    let view = session_proposals(&w.path, log).unwrap();
    let mut rows = view
        .new_edges
        .into_iter()
        .filter(|e| [(a, b), (b, a)].contains(&(e.source_id, e.target_id)));
    let row = rows.next().expect("the pair is suggested");
    assert!(rows.next().is_none(), "once");
    row.known_by
}

// ---- the start ---------------------------------------------------------------------------------

#[test]
fn an_edge_starts_with_what_both_ends_share_at_every_pair_of_levels() {
    let w = cards();
    let log = paid(&w, "");
    let (s, y) = (w.silas, w.ysra);
    let cases = [
        // Both ends Public.
        (everyone(), everyone(), everyone()),
        // A Public end does not limit it: the other end's knowers, and whether they hide it.
        (everyone(), only(&[s, y]), only(&[s, y])),
        (everyone(), hidden_by(&[s, y]), hidden_by(&[s, y])),
        (everyone(), nobody(), nobody()),
        // Little known at both ends: all, some and none shared.
        (only(&[s, y]), only(&[s, y]), only(&[s, y])),
        (only(&[s, y]), only(&[y]), only(&[y])),
        (only(&[s]), only(&[y]), nobody()),
        // One end is being hidden, so the Edge is, whoever else knows either end.
        (only(&[s, y]), hidden_by(&[s, y]), hidden_by(&[s, y])),
        (only(&[s]), hidden_by(&[s, y]), hidden_by(&[s])),
        (only(&[s, y]), hidden_by(&[y]), hidden_by(&[y])),
        // Nobody can hide it: the flag does not outlive the knowers.
        (only(&[s]), hidden_by(&[y]), nobody()),
        // Both are being hidden.
        (hidden_by(&[s, y]), hidden_by(&[s, y]), hidden_by(&[s, y])),
        (hidden_by(&[s, y]), hidden_by(&[s]), hidden_by(&[s])),
        (hidden_by(&[s]), hidden_by(&[y]), nobody()),
        // An Unknown end leaves nobody.
        (only(&[s, y]), nobody(), nobody()),
        (hidden_by(&[s, y]), nobody(), nobody()),
        (nobody(), nobody(), nobody()),
    ];
    for (one, other, expected) in cases {
        for (duke, guard) in [(&one, &other), (&other, &one)] {
            set_node_known_by(&w.path, w.duke, duke.clone()).unwrap();
            set_node_known_by(&w.path, w.guard, guard.clone()).unwrap();

            let found = start(&w, log, w.duke, w.guard);

            assert_eq!(sent_back(&found), expected, "{duke:?} and {guard:?}");
        }
    }
}

#[test]
fn a_start_carries_the_level_and_the_knowers_by_title() {
    let w = cards();
    let log = paid(&w, "");
    for (known, level, titles) in [
        (everyone(), KnownByLevel::Public, vec![]),
        (
            only(&[w.silas, w.ysra]),
            KnownByLevel::LittleKnown,
            vec!["Silas Quint", "Lady Ysra"],
        ),
        (
            hidden_by(&[w.ysra]),
            KnownByLevel::Secret,
            vec!["Lady Ysra"],
        ),
        (nobody(), KnownByLevel::Unknown, vec![]),
    ] {
        set_node_known_by(&w.path, w.guard, known).unwrap();

        let found = start(&w, log, w.duke, w.guard);

        assert_eq!(found.level, level);
        let named: Vec<&str> = found.knowers.iter().map(|k| k.title.as_str()).collect();
        assert_eq!(named, titles);
    }
}

/// ADR 0034: nobody is taken to know anything that no list says, so an end does not know itself or the Edge.
#[test]
fn an_end_that_knows_the_other_counts_only_where_the_lists_name_it() {
    let w = cards();
    let log = paid(&w, "");
    let set = |node: i64, known: KnownByContent| set_node_known_by(&w.path, node, known).unwrap();

    // The Duke knows the Guard, and everyone knows the Duke.
    set(w.guard, hidden_by(&[w.duke]));
    assert_eq!(
        sent_back(&start(&w, log, w.duke, w.guard)),
        hidden_by(&[w.duke])
    );

    // Each knows the other. The two lists share nobody.
    set(w.duke, only(&[w.guard]));
    assert_eq!(sent_back(&start(&w, log, w.duke, w.guard)), nobody());

    // The Duke is on his own list as well, so both lists name him.
    set(w.duke, only(&[w.guard, w.duke]));
    assert_eq!(
        sent_back(&start(&w, log, w.duke, w.guard)),
        hidden_by(&[w.duke])
    );
}

#[test]
fn each_pair_of_a_log_has_its_own_start_and_reading_them_writes_nothing() {
    let w = cards();
    let log = log(
        &w,
        vec![
            format!("{} and {}.", w.at(w.duke), w.at(w.guard)),
            format!("{}, {} and {}.", w.at(w.duke), w.at(w.mill), w.at(w.guard)),
        ],
    );
    set_node_known_by(&w.path, w.guard, hidden_by(&[w.silas, w.ysra])).unwrap();
    set_node_known_by(&w.path, w.mill, only(&[w.ysra])).unwrap();
    let before = world_revision(&w.path).unwrap();

    let of = |a: i64, b: i64| sent_back(&start(&w, log, a, b));

    assert_eq!(of(w.duke, w.guard), hidden_by(&[w.silas, w.ysra]));
    assert_eq!(of(w.duke, w.mill), only(&[w.ysra]));
    assert_eq!(of(w.guard, w.mill), hidden_by(&[w.ysra]));
    assert_eq!(world_revision(&w.path).unwrap(), before);
}

#[test]
fn the_start_follows_the_ends_as_they_are_now() {
    let w = cards();
    let log = paid(&w, "");
    set_node_known_by(&w.path, w.guard, hidden_by(&[w.silas, w.ysra])).unwrap();
    let now = || sent_back(&start(&w, log, w.duke, w.guard));
    assert_eq!(now(), hidden_by(&[w.silas, w.ysra]));

    delete_node(&w.path, w.silas).unwrap();
    assert_eq!(now(), hidden_by(&[w.ysra]));

    delete_node(&w.path, w.ysra).unwrap();
    assert_eq!(now(), nobody(), "the last knower is gone");

    set_node_known_by(&w.path, w.guard, everyone()).unwrap();
    assert_eq!(now(), everyone());
}

#[test]
fn the_level_of_the_log_itself_changes_no_start() {
    let w = cards();
    let log = paid(&w, "");
    set_node_known_by(&w.path, log, hidden_by(&[w.silas])).unwrap();
    assert_eq!(sent_back(&start(&w, log, w.duke, w.guard)), everyone());
}

// ---- the Audience the notes name ----------------------------------------------------------------

#[track_caller]
fn asked(w: &Cards, log: i64) -> SessionAiRequest {
    session_ai_request(&w.path, log)
        .unwrap()
        .expect("a pair to ask about")
}

/// The suggestion for a reply that names this Audience. The reply passes the engine's check.
#[track_caller]
fn suggested(
    w: &Cards,
    request: &SessionAiRequest,
    audience: Option<&str>,
) -> AiPredicateSuggestion {
    let reply: AiSessionReply = serde_json::from_value(json!({
        "edges": [{ "source": w.guard, "target": w.duke, "predicate": "serves", "audience": audience }],
        "flips": []
    }))
    .unwrap();
    assert_eq!(request.check(&reply), Ok(()));
    let mut found = request.suggestions(&w.path, &reply).unwrap().predicates;
    assert_eq!(found.len(), 1);
    found.remove(0)
}

#[test]
fn a_named_audience_narrows_the_start_and_never_widens_it() {
    let w = cards();
    let log = paid(&w, "Only silas quint knows this.");
    let (s, y) = (w.silas, w.ysra);
    // The other end is Public, so the start is the Guard's own Known by. None: the start stands.
    for (guard, narrowed) in [
        (everyone(), Some(only(&[s]))),
        (only(&[s, y]), Some(only(&[s]))),
        // It stays hidden because the start is. The Audience never sets it.
        (hidden_by(&[s, y]), Some(hidden_by(&[s]))),
        (only(&[y]), None),
        (hidden_by(&[y]), None),
        (nobody(), None),
    ] {
        set_node_known_by(&w.path, w.guard, guard.clone()).unwrap();

        let named = suggested(&w, &asked(&w, log), Some(" silas quint ")).named_known_by;

        assert_eq!(
            named.as_ref().map(|n| sent_back(&n.known_by)),
            narrowed,
            "{guard:?}"
        );
        if let Some(named) = named {
            assert_eq!(named.from, start(&w, log, w.duke, w.guard));
            assert_eq!(named.new_knower, None);
            assert_eq!(named.known_by.knowers[0].title, "Silas Quint");
            let level = if guard.being_hidden {
                KnownByLevel::Secret
            } else {
                KnownByLevel::LittleKnown
            };
            assert_eq!(named.known_by.level, level);
        }
    }
}

#[test]
fn a_reply_that_names_no_audience_leaves_the_start_as_it_is() {
    let w = cards();
    let log = paid(&w, "Only Silas Quint knows this.");
    for guard in [everyone(), hidden_by(&[w.silas, w.ysra]), nobody()] {
        set_node_known_by(&w.path, w.guard, guard).unwrap();
        assert_eq!(suggested(&w, &asked(&w, log), None).named_known_by, None);
    }
}

#[test]
fn an_audience_with_no_node_is_a_new_knower_only_where_the_start_is_everyone() {
    let w = cards();
    let log = paid(&w, "Only the Ashen Cult knows this.");
    let nodes = list_nodes(&w.path).unwrap().len();

    let named = suggested(&w, &asked(&w, log), Some("Ashen Cult"))
        .named_known_by
        .unwrap();

    assert_eq!(named.new_knower.as_deref(), Some("Ashen Cult"));
    assert_eq!(sent_back(&named.from), everyone());
    // Only these, with the knower still to come.
    assert_eq!(sent_back(&named.known_by), only(&[]));
    assert_eq!(named.known_by.level, KnownByLevel::LittleKnown);
    assert_eq!(
        list_nodes(&w.path).unwrap().len(),
        nodes,
        "nothing is made before the DM accepts"
    );

    // Nobody new can be on a list that limits the Edge.
    for guard in [only(&[w.silas]), hidden_by(&[w.silas]), nobody()] {
        set_node_known_by(&w.path, w.guard, guard).unwrap();
        let named = suggested(&w, &asked(&w, log), Some("Ashen Cult")).named_known_by;
        assert_eq!(named, None);
    }
}

#[test]
fn every_node_with_the_named_title_is_shown_where_the_start_allows_it() {
    let w = cards();
    let twin = create_node(&w.path, "SILAS QUINT").unwrap().id;
    let log = paid(&w, "Only Silas Quint knows this.");
    for (guard, narrowed) in [
        (everyone(), only(&[w.silas, twin])),
        (hidden_by(&[w.ysra, twin]), hidden_by(&[twin])),
    ] {
        set_node_known_by(&w.path, w.guard, guard).unwrap();
        let named = suggested(&w, &asked(&w, log), Some("Silas Quint"))
            .named_known_by
            .unwrap();
        assert_eq!(sent_back(&named.known_by), narrowed);
        assert_eq!(named.new_knower, None);
    }
}

/// A model takes seconds to answer, and the DM may change the World meanwhile.
#[test]
fn the_suggestion_uses_the_ends_as_they_are_when_the_model_has_answered() {
    let w = cards();
    let log = paid(&w, "Only Silas Quint knows this.");
    let request = asked(&w, log);

    set_node_known_by(&w.path, w.guard, hidden_by(&[w.silas, w.ysra])).unwrap();
    let named = suggested(&w, &request, Some("Silas Quint"))
        .named_known_by
        .unwrap();
    assert_eq!(sent_back(&named.from), hidden_by(&[w.silas, w.ysra]));
    assert_eq!(sent_back(&named.known_by), hidden_by(&[w.silas]));

    // An end that is gone is no error: its row is gone from the review too.
    delete_node(&w.path, w.guard).unwrap();
    let named = suggested(&w, &request, Some("Silas Quint")).named_known_by;
    assert_eq!(named, None);
}

// ---- the prompt --------------------------------------------------------------------------------

#[test]
fn what_the_model_is_asked_is_the_same_whatever_the_levels() {
    let w = cards();
    // An Edge the prompt lists, so that its level is covered too.
    let edge = world_engine::create_edge(&w.path, w.duke, w.mill, "owns", false)
        .unwrap()
        .id;
    let log = paid(&w, "");
    let sent = || {
        let request = asked(&w, log);
        (request.prompt.clone(), request.schema.clone())
    };
    let public = sent();
    assert!(public.0.contains("Duke Perrin owns Old Mill"));
    for known in [
        only(&[w.silas, w.ysra]),
        hidden_by(&[w.silas, w.ysra]),
        nobody(),
    ] {
        for node in [w.duke, w.guard, w.mill, log] {
            set_node_known_by(&w.path, node, known.clone()).unwrap();
        }
        world_engine::set_edge_known_by(&w.path, edge, known.clone()).unwrap();
        assert_eq!(sent_back(&known_by(&w.path, edge)), known);
        assert_eq!(sent_back(&node_known_by(&w.path, w.guard)), known);

        assert_eq!(sent(), public, "{known:?}");
    }
}
