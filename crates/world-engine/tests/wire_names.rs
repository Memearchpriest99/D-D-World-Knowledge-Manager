//! The field names of the engine types that cross the wire for the audiences work (ADR 0028) and for
//! secrets with their knowers (ADR 0034). The UI reads these names as JSON, so a missing camelCase rename shows up only
//! in the app. These tests pin the names on the engine side.

use tempfile::tempdir;
use world_engine::{
    calendar_preset, create_edge, create_node, create_world, edge_audiences_of_node,
    edge_known_by_of_node, edges_of_node, hidden_in_view, list_dated, list_labels,
    neighbourhood_page, repeat_occurrences_in_range, save_calendar, save_card, session_proposals,
    set_edge_audiences, set_edge_known_by, set_node_dates, set_node_known_by, set_node_labels,
    set_node_repeat, update_node, AiPredicateSuggestion, CalendarDate, CalendarPreset, CardContent,
    DateEntry, DatePrecision, EdgeFilter, HopLimit, KnownBy, KnownByContent, KnownByLevel,
    KnownByScope, NamedKnownBy, NodeContent, Repeat, SecretContent,
};

/// The keys of a JSON object, sorted, and checked to be exactly `expected` (camelCase, no more, no fewer).
fn assert_keys(value: &serde_json::Value, expected: &[&str], what: &str) {
    let object = value
        .as_object()
        .unwrap_or_else(|| panic!("{what} is not an object: {value}"));
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    got.sort();
    let mut want = expected.to_vec();
    want.sort();
    assert_eq!(got, want, "field names of {what}");
}

#[test]
fn edge_audiences_serialise_as_edge_id_and_audiences() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "Kazan").unwrap().id;
    let cult = create_node(&path, "The Cult").unwrap().id;
    let edge = create_edge(&path, a, b, "rules", false).unwrap().id;
    set_edge_audiences(&path, edge, &[cult]).unwrap();

    let list = edge_audiences_of_node(&path, a).unwrap();
    let value = serde_json::to_value(&list[0]).unwrap();
    assert_keys(&value, &["edgeId", "audiences"], "an EdgeAudiences entry");
    assert_eq!(value["edgeId"], edge);
}

#[test]
fn known_by_crosses_the_wire_in_camel_case_with_the_words_the_ui_reads() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "Kazan").unwrap().id;
    let cult = create_node(&path, "The Cult").unwrap().id;
    let edge = create_edge(&path, a, b, "rules", false).unwrap().id;
    for (scope, being_hidden, knower_ids, level) in [
        ("nobody", false, vec![], "unknown"),
        ("everyone", false, vec![], "public"),
        ("some", false, vec![cult], "littleKnown"),
        ("some", true, vec![cult], "secret"),
    ] {
        // What the UI sends as the command's `knownBy`.
        let sent: KnownByContent = serde_json::from_value(serde_json::json!({
            "scope": scope, "beingHidden": being_hidden, "knowerIds": knower_ids,
        }))
        .unwrap();
        let saved = serde_json::to_value(set_edge_known_by(&path, edge, sent).unwrap()).unwrap();

        assert_keys(
            &saved,
            &["scope", "beingHidden", "knowers", "level"],
            "a KnownBy",
        );
        assert_eq!(saved["scope"], scope);
        assert_eq!(saved["beingHidden"], being_hidden);
        assert_eq!(saved["level"], level);
        for knower in saved["knowers"].as_array().unwrap() {
            assert_keys(knower, &["id", "title"], "a knower");
        }
        let listed = serde_json::to_value(&edge_known_by_of_node(&path, a).unwrap()[0]).unwrap();
        assert_keys(
            &listed,
            &["edgeId", "knownBy", "secrets"],
            "an EdgeKnownBy entry",
        );
        assert_eq!(listed["secrets"], serde_json::json!([]), "no secret link");
        assert_eq!(listed["edgeId"], edge);
        assert_eq!(listed["knownBy"], saved);
        // The Edge itself, whose own keys are snake_case.
        let drawn = serde_json::to_value(&edges_of_node(&path, a).unwrap()[0]).unwrap();
        assert_eq!(drawn["level"], level);
    }
    // In View as the level is there too: the last one set, which the Cult knows.
    let filter = EdgeFilter {
        audience: Some(cult),
        ..EdgeFilter::default()
    };
    let seen = neighbourhood_page(&path, a, HopLimit::Hops(1), 0, filter).unwrap();
    let seen = serde_json::to_value(&seen.edges[0]).unwrap();
    assert_eq!(seen["level"], "secret");
}

#[test]
fn who_knows_a_node_crosses_the_wire_as_the_ui_reads_it() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let silas = create_node(&path, "Silas Quint").unwrap().id;
    let cult = create_node(&path, "The Cult").unwrap().id;
    let read = |filter| {
        let hood = neighbourhood_page(&path, cult, HopLimit::Hops(1), 0, filter).unwrap();
        serde_json::to_value(&hood.nodes[0].node).unwrap()
    };
    let keys = [
        "id",
        "title",
        "hook",
        "traits",
        "labels",
        "secrets",
        "stub",
        "over_trait_nudge",
        "is_session_log",
        "known_by",
        "level",
    ];
    for (scope, being_hidden, knower_ids, level) in [
        ("some", false, vec![silas], "littleKnown"),
        ("nobody", false, vec![], "unknown"),
        ("everyone", false, vec![], "public"),
        ("some", true, vec![silas], "secret"),
    ] {
        // What the UI sends as the command's `knownBy`.
        let sent: KnownByContent = serde_json::from_value(serde_json::json!({
            "scope": scope, "beingHidden": being_hidden, "knowerIds": knower_ids,
        }))
        .unwrap();
        let saved = serde_json::to_value(set_node_known_by(&path, cult, sent).unwrap()).unwrap();

        // The Node's own keys are snake_case, and those inside its Known by camelCase, as on an Edge.
        let node = read(EdgeFilter::default());
        assert_keys(&node, &keys, "a Node");
        assert_eq!(node["known_by"], saved);
        assert_eq!(node["level"], level);
        assert_keys(
            &saved,
            &["scope", "beingHidden", "knowers", "level"],
            "a KnownBy",
        );
        assert_eq!(saved["scope"], scope);
        assert_eq!(saved["beingHidden"], being_hidden);
        assert_eq!(saved["level"], level);
        for knower in saved["knowers"].as_array().unwrap() {
            assert_keys(knower, &["id", "title"], "a knower");
        }
    }
    // In View as who knows the Node is there as null, so the UI reads "not said" and never "public". The level of the last
    // one set, which Silas knows, is beside it.
    let seen = read(EdgeFilter {
        audience: Some(silas),
        ..EdgeFilter::default()
    });
    assert_keys(&seen, &keys, "a Node in View as");
    assert_eq!(seen["known_by"], serde_json::Value::Null);
    assert_eq!(seen["level"], "secret");
}

#[test]
fn the_hidden_set_serialises_as_node_ids_and_edge_ids() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let hidden = hidden_in_view(&path, EdgeFilter::default()).unwrap();
    let value = serde_json::to_value(&hidden).unwrap();
    assert_keys(&value, &["nodeIds", "edgeIds"], "the hidden view result");
}

/// `NewEdgeProposal`'s own keys are pinned in `session_proposals.rs`, with the rest of the view.
#[test]
fn a_suggested_edge_carries_who_it_starts_as_known_by() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "Kazan").unwrap().id;
    let log = create_node(&path, "Session 1").unwrap().id;
    let labels = list_labels(&path).unwrap();
    let label = labels.iter().find(|l| l.name == "Session Log").unwrap().id;
    set_node_labels(&path, log, &[label]).unwrap();
    let card = NodeContent {
        title: "Session 1".into(),
        traits: vec![format!("@[Harasia](node:{a}) and @[Kazan](node:{b})")],
        ..Default::default()
    };
    update_node(&path, log, card, None).unwrap();

    let view = serde_json::to_value(session_proposals(&path, log).unwrap()).unwrap();

    assert_eq!(
        view["newEdges"][0]["knownBy"],
        serde_json::json!({ "scope": "everyone", "beingHidden": false, "knowers": [], "level": "public" })
    );
}

#[test]
fn an_ai_suggestion_carries_the_known_by_its_audience_gives() {
    let known_by = |scope, level| KnownBy {
        scope,
        being_hidden: false,
        knowers: vec![],
        level,
    };
    let mut suggestion = AiPredicateSuggestion {
        fingerprints: vec!["fp".to_string()],
        source_id: 1,
        source_title: "Harasia".to_string(),
        target_id: 2,
        target_title: "Kazan".to_string(),
        predicate: "rules".to_string(),
        named_known_by: Some(NamedKnownBy {
            from: known_by(KnownByScope::Everyone, KnownByLevel::Public),
            known_by: known_by(KnownByScope::Some, KnownByLevel::LittleKnown),
            new_knower: Some("The Cult".to_string()),
        }),
    };
    let value = serde_json::to_value(&suggestion).unwrap();
    assert_keys(
        &value,
        &[
            "fingerprints",
            "sourceId",
            "sourceTitle",
            "targetId",
            "targetTitle",
            "predicate",
            "namedKnownBy",
        ],
        "a predicate suggestion",
    );
    let named = &value["namedKnownBy"];
    assert_keys(named, &["from", "knownBy", "newKnower"], "a NamedKnownBy");
    assert_eq!(named["from"]["level"], "public");
    assert_eq!(named["knownBy"]["scope"], "some");
    assert_eq!(named["newKnower"], "The Cult");

    // No Audience is there as null, not left out.
    suggestion.named_known_by = None;
    let value = serde_json::to_value(&suggestion).unwrap();
    assert_eq!(value.get("namedKnownBy"), Some(&serde_json::Value::Null));
}

#[test]
fn a_dated_node_and_its_occurrences_serialise_under_camel_case_names() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    save_calendar(&path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
    let id = create_node(&path, "Harvest Fair").unwrap().id;
    let event = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Event")
        .unwrap()
        .id;
    set_node_labels(&path, id, &[event]).unwrap();
    let day = |year: i64, month: u32, day: u32| DateEntry::Exact {
        year: Some(year),
        month: Some(month),
        day: Some(day),
        precision: DatePrecision::Day,
        about: false,
    };
    set_node_dates(&path, id, Some(day(1000, 3, 12)), None).unwrap();
    set_node_repeat(
        &path,
        id,
        Some(Repeat {
            every_years: 1,
            until: None,
        }),
    )
    .unwrap();

    let listed = list_dated(&path).unwrap();
    let value = serde_json::to_value(&listed[0]).unwrap();
    assert_keys(
        &value,
        &["nodeId", "title", "kind", "start", "end", "repeat"],
        "a DatedNode",
    );
    assert_eq!(value["kind"], "event");
    assert_keys(&value["start"], &["date", "display"], "a DatedView");
    assert_keys(&value["repeat"], &["everyYears", "until"], "a Repeat");

    let from = CalendarDate {
        year: 1000,
        month: 1,
        day: 1,
    };
    let to = CalendarDate {
        year: 1000,
        month: 12,
        day: 31,
    };
    let bulk = repeat_occurrences_in_range(&path, from, to).unwrap();
    let value = serde_json::to_value(&bulk[0]).unwrap();
    assert_keys(
        &value,
        &["nodeId", "occurrences"],
        "a NodeOccurrences entry",
    );
    assert_keys(&value["occurrences"][0], &["start", "end"], "an Occurrence");
}

#[test]
fn a_secret_crosses_the_wire_with_its_known_by_in_camel_case() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let duke = create_node(&path, "Duke Perrin").unwrap().id;
    // The Duke knows his own secret, so a knower that carried its own secrets would never end.
    // What the UI sends as the command's `content`.
    let sent = serde_json::json!({
        "title": "Duke Perrin",
        "hook": "Lord of the marches.",
        "traits": ["Rides a grey horse"],
        "secrets": [{
            "id": null,
            "text": "He is a changeling.",
            "knownBy": { "scope": "some", "beingHidden": true, "knowerIds": [duke] },
        }],
    });
    let content: CardContent = serde_json::from_value(sent.clone()).unwrap();
    assert_eq!(serde_json::to_value(&content).unwrap(), sent);

    let node = serde_json::to_value(save_card(&path, duke, content, None).unwrap()).unwrap();

    // A Node's own keys are snake_case.
    let secret = &node["secrets"][0];
    assert_keys(
        secret,
        &["id", "nodeId", "position", "text", "knownBy"],
        "a Secret",
    );
    assert_eq!(secret["nodeId"], duke);
    assert_eq!(
        secret["knownBy"],
        serde_json::json!({
            "scope": "some",
            "beingHidden": true,
            "knowers": [{ "id": duke, "title": "Duke Perrin" }],
            "level": "secret",
        })
    );

    // In View as it is there as null, so the UI reads "not said" and never a level.
    let filter = EdgeFilter {
        audience: Some(duke),
        ..EdgeFilter::default()
    };
    let seen = neighbourhood_page(&path, duke, HopLimit::Hops(1), 0, filter).unwrap();
    let seen = serde_json::to_value(&seen.nodes[0].node.secrets[0]).unwrap();
    assert_eq!(seen["text"], "He is a changeling.");
    assert_eq!(seen.get("knownBy"), Some(&serde_json::Value::Null));
}

#[test]
fn a_card_sent_without_its_secrets_or_without_who_knows_one_is_refused() {
    // The list is the whole truth, so a missing one must never read as "delete them all".
    let card = |secrets: Option<serde_json::Value>| {
        let mut sent = serde_json::json!({ "title": "Duke Perrin", "hook": "", "traits": [] });
        if let Some(secrets) = secrets {
            sent["secrets"] = secrets;
        }
        serde_json::from_value::<CardContent>(sent)
    };
    assert!(card(Some(serde_json::json!([]))).is_ok());
    assert!(card(None).is_err());
    let entry = serde_json::json!([{ "id": null, "text": "He gambles." }]);
    assert!(card(Some(entry)).is_err());
}

#[test]
fn an_edge_says_whether_it_is_secret_and_keeps_its_other_names() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("wire.world");
    create_world(&path, "Wire").unwrap();
    let guard = create_node(&path, "Boar Guard").unwrap().id;
    let duke = create_node(&path, "Duke Perrin").unwrap().id;
    let content = NodeContent {
        title: "Duke Perrin".to_string(),
        secrets: vec![SecretContent {
            text: format!("He reports to @[Boar Guard](node:{guard})."),
            ..Default::default()
        }],
        ..Default::default()
    };
    update_node(&path, duke, content, None).unwrap();

    // One of a Node's Edges, as the card lists it: an Edge's own keys are snake_case.
    let listed = serde_json::to_value(&edges_of_node(&path, duke).unwrap()[0]).unwrap();
    assert_keys(
        &listed,
        &[
            "id",
            "source",
            "target",
            "predicate",
            "time_state",
            "certainty",
            "containment",
            "secret",
            "level",
            "direction",
            "other_id",
            "other_title",
        ],
        "an Edge of a Node",
    );
    assert_eq!(listed["secret"], true);
    let own = create_edge(&path, guard, duke, "guards", false).unwrap();
    assert_eq!(serde_json::to_value(&own).unwrap()["secret"], false);
}

#[test]
fn a_nodes_content_reads_the_secrets_the_card_sends() {
    let read = |json: serde_json::Value| serde_json::from_value::<NodeContent>(json).unwrap();

    let card = read(serde_json::json!({
        "title": "Duke Perrin", "hook": "", "traits": [],
        "secrets": [
            { "id": 7, "text": "He is a changeling.", "knowerIds": [3] },
            { "id": null, "text": "He gambles.", "knowerIds": [] },
        ],
    }));
    let entry = |id, text: &str, knower_ids| SecretContent {
        id,
        text: text.to_string(),
        knower_ids,
    };
    assert_eq!(
        card.secrets,
        vec![
            entry(Some(7), "He is a changeling.", vec![3]),
            entry(None, "He gambles.", vec![]),
        ]
    );
}

#[test]
fn a_nodes_content_without_a_secrets_list_is_refused_so_nothing_is_deleted() {
    // An empty list deletes every secret of the Node, so a call that leaves the list out is an error, never an empty list.
    let read = |json: serde_json::Value| serde_json::from_value::<NodeContent>(json);

    assert!(read(serde_json::json!({
        "title": "Duke Perrin", "hook": "", "traits": [],
    }))
    .is_err());
    assert!(read(serde_json::json!({
        "title": "Duke Perrin", "hook": "", "traits": [], "secrets": "He is a changeling."
    }))
    .is_err());
}
