//! World revision and undo: every public command is registered, writes bump the revision, and writes undo exactly.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{types::Value, Connection};
use tempfile::{tempdir, TempDir};
use world_engine::{
    add_calendar_rename, add_hop_button, assign_label_to_tier, calendar_is_off, calendar_preset,
    checkpoint_on_open, clear_undo_history, close_world, create_child_node, create_edge,
    create_historical_event, create_label, create_node, create_world, default_world_path,
    delete_calendar_rename, delete_edge, delete_era, delete_label, delete_node, dismiss_proposal,
    dismiss_proposals, edges_of_node, era_of, get_edge, get_node, history_labels,
    list_calendar_renames, list_checkpoints, list_dated, list_eras, list_hop_buttons, list_labels,
    list_needs_detail, list_nodes, list_nodes_with_label, list_stubs, list_tiers, list_unplaced,
    neighbourhood, neighbourhood_page, neighbourhood_uncapped, node_dates, node_deletion_impact,
    notations_for_date, open_world, pinned_context, pinned_context_without_secret_texts,
    read_calendar, recent_worlds, record_recent_world, redo, remove_hop_button, rename_edge,
    rename_label, repeat_occurrences, repeat_occurrences_in_range, resolve_tiers,
    restore_checkpoint, reverse_edge, save_calendar, save_eras, search_nodes, session_ai_request,
    session_proposals, set_checkpoint_dir, set_edge_containment, set_node_dates, set_node_labels,
    set_node_repeat, set_node_text, timeline_summary, tree_view, turn_off_calendar,
    turn_on_calendar, unassign_label_from_tier, undo, update_node, world_revision, CalendarDate,
    CalendarPreset, DateEntry, DatePrecision, EngineError, EraInput, EraStart, HopLimit,
    NodeContent, NotationKind, RenameInput, RenameKind, Repeat, RestoreChats, TextField,
};
use world_engine::{
    delete_conversation, list_conversations, load_conversation, save_conversation,
    ConversationKind, ConversationRecord, SecretContent,
};
use world_engine::{edge_dates, edge_dates_of_node, set_edge_dates};
use world_engine::{
    embedding_progress, keyword_search, semantic_search, stale_embeddings, store_embedding,
    EMBEDDING_DIMENSIONS,
};
use world_engine::{save_card, CardContent, KnownByContent, KnownByScope, SecretEntry};

/// A seeded World: two Nodes, one Edge between them, one custom Label placed in the City Tier.
#[derive(Clone)]
struct Fixture {
    _dir: Arc<TempDir>,
    dir: PathBuf,
    path: PathBuf,
    a: i64,
    b: i64,
    label: i64,
    edge: i64,
    session: i64,
    event: i64,
    /// A Node with the Secret Label that nobody knows (ADR 0034).
    cult: i64,
}

fn tier_named(path: &Path, name: &str) -> i64 {
    list_tiers(path)
        .unwrap()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no Tier called {name}"))
        .id
}

fn era_input(name: &str) -> EraInput {
    EraInput {
        name: name.to_string(),
        start: None,
        epoch: None,
        primary: NotationKind::After,
        hook: None,
        secret: false,
        dm_secret: None,
    }
}

fn fixture() -> Fixture {
    let dir = tempdir().unwrap();
    let dir_path = dir.path().to_path_buf();
    let path = dir_path.join("campaign.world");
    create_world(&path, "Eldermarch").unwrap();
    save_calendar(&path, calendar_preset(CalendarPreset::Simple12x30)).unwrap();
    add_calendar_rename(
        &path,
        RenameInput {
            kind: RenameKind::Month,
            number: 2,
            name: "Thawmonth".to_string(),
            effective: CalendarDate {
                year: 1,
                month: 1,
                day: 1,
            },
            note: None,
        },
    )
    .unwrap();
    save_eras(
        &path,
        vec![
            era_input("Age of Ash"),
            EraInput {
                name: "Reign of Iron".to_string(),
                start: Some(EraStart {
                    year: 5,
                    month: None,
                    day: None,
                }),
                epoch: None,
                primary: NotationKind::After,
                hook: None,
                secret: false,
                dm_secret: None,
            },
        ],
    )
    .unwrap();
    let a = create_node(&path, "Harasia").unwrap().id;
    let b = create_node(&path, "The Sapphire Empire").unwrap().id;
    update_node(
        &path,
        a,
        NodeContent {
            title: "Harasia".into(),
            secrets: vec![SecretContent {
                text: "It is sinking.".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let label = create_label(&path, "Ruin").unwrap().id;
    let edge = create_edge(&path, a, b, "located in", false).unwrap().id;
    assign_label_to_tier(&path, label, tier_named(&path, "City")).unwrap();
    let session = create_node(&path, "Session 1").unwrap().id;
    let session_label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Session Log")
        .unwrap()
        .id;
    set_node_labels(&path, session, &[session_label]).unwrap();
    set_node_text(
        &path,
        session,
        TextField::Trait(0),
        &format!("@[Harasia](node:{a}) and @[Sapphire](node:{b})"),
        None,
    )
    .unwrap();
    let event = create_node(&path, "Coronation").unwrap().id;
    let event_label = list_labels(&path)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "Event")
        .unwrap()
        .id;
    set_node_labels(&path, event, &[event_label]).unwrap();
    set_node_dates(
        &path,
        event,
        Some(DateEntry::Exact {
            year: Some(1),
            month: Some(1),
            day: Some(1),
            precision: DatePrecision::Day,
            about: false,
        }),
        None,
    )
    .unwrap();
    let cult = create_node(&path, "The Cult").unwrap().id;
    Fixture {
        _dir: Arc::new(dir),
        dir: dir_path,
        path,
        a,
        b,
        label,
        edge,
        session,
        event,
        cult,
    }
}

/// A copy of `template`'s World file in a folder of its own. Building a fixture takes some twenty commits, so
/// each table test builds one and copies it per command. A copy has the rows and ids, but no undo history.
fn copy_of(template: &Fixture) -> Fixture {
    let dir = tempdir().unwrap();
    let dir_path = dir.path().to_path_buf();
    let path = dir_path.join("campaign.world");
    std::fs::copy(&template.path, &path).unwrap();
    Fixture {
        _dir: Arc::new(dir),
        dir: dir_path,
        path,
        ..template.clone()
    }
}

/// A saved assistant conversation for the conversation commands (ADR 0023).
fn conversation() -> ConversationRecord {
    ConversationRecord {
        kind: ConversationKind::Assistant,
        title: "Who rules Harasia?".into(),
        turns: 1,
        body: "{}".into(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Changes World data: the revision goes up by exactly one.
    Writes,
    /// Reads World data: the revision stays where it was.
    Reads,
    /// Does not touch World content (view preferences, saved assistant conversations, the recent list,
    /// opening or making files): the revision stays where it was and no undo step is recorded.
    NoWorldData,
    /// Undo and redo: each moves the World to an earlier or later step. tests/undo.rs checks their effect.
    History,
    /// Stores derived data (embedding vectors): the World's content is unchanged, so the revision stays and
    /// no undo step is recorded. tests/embeddings.rs checks the undo side.
    Derived,
    /// Restores a Checkpoint: the revision goes up by exactly one (the restored World is numbered one
    /// above the state it replaced). Undo is cleared rather than recorded, so tests/undo.rs skips it;
    /// tests/checkpoints.rs checks the restore itself.
    Restores,
}

struct Command {
    name: &'static str,
    kind: Kind,
    run: fn(&Fixture),
}

/// Every public engine function that takes a file path, with a call that exercises it.
/// The scan test below fails when a public function with a path parameter is missing here.
fn commands() -> Vec<Command> {
    use Kind::*;
    vec![
        Command {
            name: "pinned_context",
            kind: Reads,
            run: |f| {
                pinned_context(&f.path, 384).unwrap();
            },
        },
        Command {
            name: "pinned_context_without_secret_texts",
            kind: Reads,
            run: |f| {
                pinned_context_without_secret_texts(&f.path, 384).unwrap();
            },
        },
        Command {
            name: "stale_embeddings",
            kind: Reads,
            run: |f| {
                stale_embeddings(&f.path, "model").unwrap();
            },
        },
        Command {
            name: "embedding_progress",
            kind: Reads,
            run: |f| {
                embedding_progress(&f.path, "model").unwrap();
            },
        },
        Command {
            name: "store_embedding",
            kind: Derived,
            run: |f| {
                let job = stale_embeddings(&f.path, "model").unwrap().remove(0);
                let stored = store_embedding(
                    &f.path,
                    job.node_id,
                    "model",
                    &job.content_hash,
                    &[0.5; EMBEDDING_DIMENSIONS],
                )
                .unwrap();
                assert!(stored);
            },
        },
        Command {
            name: "semantic_search",
            kind: Reads,
            run: |f| {
                semantic_search(&f.path, "model", &[0.5; EMBEDDING_DIMENSIONS], 5).unwrap();
            },
        },
        Command {
            name: "keyword_search",
            kind: Reads,
            run: |f| {
                keyword_search(&f.path, "Harasia", 5).unwrap();
            },
        },
        Command {
            name: "session_proposals",
            kind: Reads,
            run: |f| {
                session_proposals(&f.path, f.session).unwrap();
            },
        },
        Command {
            name: "session_ai_request",
            kind: Reads,
            run: |f| {
                session_ai_request(&f.path, f.session).unwrap();
            },
        },
        // A method of the request: it reads who knows the ends once the model has answered.
        Command {
            name: "suggestions",
            kind: Reads,
            run: |f| {
                let request = session_ai_request(&f.path, f.session).unwrap().unwrap();
                let nothing = world_engine::AiSessionReply {
                    edges: vec![],
                    flips: vec![],
                };
                request.suggestions(&f.path, &nothing).unwrap();
            },
        },
        Command {
            name: "dismiss_proposal",
            kind: Writes,
            run: |f| {
                dismiss_proposal(&f.path, f.session, "new:0000000000000000:1:2").unwrap();
            },
        },
        Command {
            name: "dismiss_proposals",
            kind: Writes,
            run: |f| {
                dismiss_proposals(
                    &f.path,
                    f.session,
                    &[
                        "new:0000000000000000:1:2".to_string(),
                        "convert:0".to_string(),
                    ],
                )
                .unwrap();
            },
        },
        Command {
            name: "create_historical_event",
            kind: Writes,
            run: |f| {
                create_historical_event(&f.path, f.session, None, false).unwrap();
            },
        },
        Command {
            name: "read_calendar",
            kind: Reads,
            run: |f| {
                read_calendar(&f.path).unwrap();
            },
        },
        Command {
            name: "save_calendar",
            kind: Writes,
            run: |f| {
                save_calendar(&f.path, calendar_preset(CalendarPreset::EarthStyle)).unwrap();
            },
        },
        Command {
            name: "set_node_dates",
            kind: Writes,
            run: |f| {
                set_node_dates(
                    &f.path,
                    f.event,
                    Some(DateEntry::Exact {
                        year: Some(1),
                        month: Some(1),
                        day: Some(2),
                        precision: DatePrecision::Day,
                        about: false,
                    }),
                    None,
                )
                .unwrap();
            },
        },
        Command {
            name: "node_dates",
            kind: Reads,
            run: |f| {
                node_dates(&f.path, f.event).unwrap();
            },
        },
        Command {
            name: "set_node_repeat",
            kind: Writes,
            run: |f| {
                set_node_repeat(
                    &f.path,
                    f.event,
                    Some(Repeat {
                        every_years: 1,
                        until: None,
                    }),
                )
                .unwrap();
            },
        },
        Command {
            name: "repeat_occurrences",
            kind: Reads,
            run: |f| {
                let day = CalendarDate {
                    year: 1,
                    month: 1,
                    day: 1,
                };
                repeat_occurrences(&f.path, f.event, day, day).unwrap();
            },
        },
        Command {
            name: "repeat_occurrences_in_range",
            kind: Reads,
            run: |f| {
                let day = CalendarDate {
                    year: 1,
                    month: 1,
                    day: 1,
                };
                repeat_occurrences_in_range(&f.path, day, day).unwrap();
            },
        },
        Command {
            name: "set_edge_dates",
            kind: Writes,
            run: |f| {
                set_edge_dates(
                    &f.path,
                    f.edge,
                    Some(DateEntry::Exact {
                        year: Some(1),
                        month: Some(1),
                        day: Some(2),
                        precision: DatePrecision::Day,
                        about: false,
                    }),
                    None,
                )
                .unwrap();
            },
        },
        Command {
            name: "hidden_in_view",
            kind: Reads,
            run: |f| {
                world_engine::hidden_in_view(
                    &f.path,
                    world_engine::EdgeFilter {
                        as_of: Some(CalendarDate {
                            year: 1,
                            month: 1,
                            day: 1,
                        }),
                        audience: None,
                        ..world_engine::EdgeFilter::default()
                    },
                )
                .unwrap();
            },
        },
        Command {
            name: "edge_dates",
            kind: Reads,
            run: |f| {
                edge_dates(&f.path, f.edge).unwrap();
            },
        },
        Command {
            name: "edge_dates_of_node",
            kind: Reads,
            run: |f| {
                edge_dates_of_node(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "list_dated",
            kind: Reads,
            run: |f| {
                list_dated(&f.path).unwrap();
            },
        },
        Command {
            name: "list_eras",
            kind: Reads,
            run: |f| {
                list_eras(&f.path).unwrap();
            },
        },
        Command {
            name: "timeline_summary",
            kind: Reads,
            run: |f| {
                timeline_summary(&f.path, 192).unwrap();
            },
        },
        Command {
            name: "save_eras",
            kind: Writes,
            run: |f| {
                save_eras(&f.path, vec![era_input("Age of Ash")]).unwrap();
            },
        },
        Command {
            name: "delete_era",
            kind: Writes,
            run: |f| {
                delete_era(&f.path, 2).unwrap();
            },
        },
        Command {
            name: "era_of",
            kind: Reads,
            run: |f| {
                era_of(
                    &f.path,
                    CalendarDate {
                        year: 1,
                        month: 1,
                        day: 1,
                    },
                )
                .unwrap();
            },
        },
        Command {
            name: "notations_for_date",
            kind: Reads,
            run: |f| {
                notations_for_date(
                    &f.path,
                    CalendarDate {
                        year: 1,
                        month: 1,
                        day: 1,
                    },
                )
                .unwrap();
            },
        },
        Command {
            name: "list_calendar_renames",
            kind: Reads,
            run: |f| {
                list_calendar_renames(&f.path).unwrap();
            },
        },
        Command {
            name: "add_calendar_rename",
            kind: Writes,
            run: |f| {
                add_calendar_rename(
                    &f.path,
                    RenameInput {
                        kind: RenameKind::Month,
                        number: 1,
                        name: "Frostmonth".to_string(),
                        effective: CalendarDate {
                            year: 1,
                            month: 1,
                            day: 1,
                        },
                        note: None,
                    },
                )
                .unwrap();
            },
        },
        Command {
            name: "delete_calendar_rename",
            kind: Writes,
            run: |f| {
                let id = list_calendar_renames(&f.path).unwrap()[0].id;
                delete_calendar_rename(&f.path, id).unwrap();
            },
        },
        Command {
            // The fixture has Eras and dated Nodes; turning the calendar off is always allowed (ticket 15).
            name: "turn_off_calendar",
            kind: Writes,
            run: |f| {
                turn_off_calendar(&f.path).unwrap();
            },
        },
        Command {
            // The fixture's calendar is on, so this changes nothing (ticket 15). Turning it on from off is
            // checked with its undo in tests/calendar_off.rs.
            name: "turn_on_calendar",
            kind: Reads,
            run: |f| {
                turn_on_calendar(&f.path).unwrap();
            },
        },
        Command {
            name: "calendar_is_off",
            kind: Reads,
            run: |f| {
                assert!(!calendar_is_off(&f.path).unwrap());
            },
        },
        Command {
            name: "graph_cache_loads",
            kind: NoWorldData,
            run: |f| {
                world_engine::graph_cache_loads(&f.path);
            },
        },
        Command {
            name: "create_world",
            kind: NoWorldData,
            run: |f| {
                create_world(&f.dir.join("second.world"), "Second").unwrap();
            },
        },
        Command {
            name: "open_world",
            kind: NoWorldData,
            run: |f| {
                open_world(&f.path).unwrap();
            },
        },
        Command {
            name: "default_world_path",
            kind: NoWorldData,
            run: |f| {
                default_world_path(&f.dir, "Second").unwrap();
            },
        },
        Command {
            name: "recent_worlds",
            kind: NoWorldData,
            run: |f| {
                recent_worlds(&f.dir.join("recent.json")).unwrap();
            },
        },
        Command {
            name: "record_recent_world",
            kind: NoWorldData,
            run: |f| {
                let info = open_world(&f.path).unwrap();
                record_recent_world(&f.dir.join("recent.json"), &info).unwrap();
            },
        },
        Command {
            name: "add_hop_button",
            kind: NoWorldData,
            run: |f| {
                add_hop_button(&f.path, 3).unwrap();
            },
        },
        Command {
            name: "remove_hop_button",
            kind: NoWorldData,
            run: |f| {
                add_hop_button(&f.path, 3).unwrap();
                remove_hop_button(&f.path, 3).unwrap();
            },
        },
        Command {
            name: "save_conversation",
            kind: NoWorldData,
            run: |f| {
                save_conversation(&f.path, None, &conversation()).unwrap();
            },
        },
        Command {
            name: "list_conversations",
            kind: NoWorldData,
            run: |f| {
                list_conversations(&f.path, ConversationKind::Assistant).unwrap();
            },
        },
        Command {
            name: "load_conversation",
            kind: NoWorldData,
            run: |f| {
                let id = save_conversation(&f.path, None, &conversation())
                    .unwrap()
                    .id;
                load_conversation(&f.path, &id).unwrap();
            },
        },
        Command {
            name: "delete_conversation",
            kind: NoWorldData,
            run: |f| {
                let id = save_conversation(&f.path, None, &conversation())
                    .unwrap()
                    .id;
                delete_conversation(&f.path, &id).unwrap();
            },
        },
        Command {
            name: "undo",
            kind: History,
            run: |f| {
                create_node(&f.path, "Undone").unwrap();
                undo(&f.path).unwrap();
            },
        },
        Command {
            name: "redo",
            kind: History,
            run: |f| {
                create_node(&f.path, "Redone").unwrap();
                undo(&f.path).unwrap();
                redo(&f.path).unwrap();
            },
        },
        Command {
            name: "set_checkpoint_dir",
            kind: NoWorldData,
            run: |f| {
                set_checkpoint_dir(&f.dir.join("checkpoints"));
            },
        },
        Command {
            name: "checkpoint_on_open",
            kind: NoWorldData,
            run: |f| {
                set_checkpoint_dir(&f.dir.join("checkpoints"));
                checkpoint_on_open(&f.path);
            },
        },
        Command {
            name: "list_checkpoints",
            kind: Reads,
            run: |f| {
                set_checkpoint_dir(&f.dir.join("checkpoints"));
                checkpoint_on_open(&f.path);
                list_checkpoints(&f.path).unwrap();
            },
        },
        Command {
            name: "restore_checkpoint",
            kind: Restores,
            run: |f| {
                set_checkpoint_dir(&f.dir.join("checkpoints"));
                checkpoint_on_open(&f.path);
                let id = list_checkpoints(&f.path).unwrap()[0].id.clone();
                restore_checkpoint(&f.path, &id, RestoreChats::KeepCurrent).unwrap();
            },
        },
        Command {
            name: "history_labels",
            kind: NoWorldData,
            run: |f| {
                history_labels(&f.path).unwrap();
            },
        },
        Command {
            name: "close_world",
            kind: NoWorldData,
            run: |f| {
                close_world(&f.path);
            },
        },
        Command {
            name: "clear_undo_history",
            kind: NoWorldData,
            run: |f| {
                clear_undo_history(&f.path);
            },
        },
        Command {
            name: "world_revision",
            kind: Reads,
            run: |f| {
                world_revision(&f.path).unwrap();
            },
        },
        Command {
            name: "get_node",
            kind: Reads,
            run: |f| {
                get_node(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "secret_texts",
            kind: Reads,
            run: |f| {
                world_engine::secret_texts(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "node_known_by_count",
            kind: Reads,
            run: |f| {
                world_engine::node_known_by_count(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "facts_left_to_nobody",
            kind: Reads,
            run: |f| {
                world_engine::facts_left_to_nobody(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "node_deletion_impact",
            kind: Reads,
            run: |f| {
                node_deletion_impact(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "list_needs_detail",
            kind: Reads,
            run: |f| {
                list_needs_detail(&f.path).unwrap();
            },
        },
        Command {
            name: "list_stubs",
            kind: Reads,
            run: |f| {
                list_stubs(&f.path).unwrap();
            },
        },
        Command {
            name: "list_nodes",
            kind: Reads,
            run: |f| {
                list_nodes(&f.path).unwrap();
            },
        },
        Command {
            name: "list_nodes_with_label",
            kind: Reads,
            run: |f| {
                list_nodes_with_label(&f.path, f.label).unwrap();
            },
        },
        Command {
            name: "list_labels",
            kind: Reads,
            run: |f| {
                list_labels(&f.path).unwrap();
            },
        },
        Command {
            name: "get_edge",
            kind: Reads,
            run: |f| {
                get_edge(&f.path, f.edge).unwrap();
            },
        },
        Command {
            name: "edges_of_node",
            kind: Reads,
            run: |f| {
                edges_of_node(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "neighbourhood_uncapped",
            kind: Reads,
            run: |f| {
                neighbourhood_uncapped(
                    &f.path,
                    f.a,
                    HopLimit::All,
                    world_engine::EdgeFilter::default(),
                )
                .unwrap();
            },
        },
        Command {
            name: "neighbourhood_page",
            kind: Reads,
            run: |f| {
                neighbourhood_page(
                    &f.path,
                    f.a,
                    HopLimit::All,
                    0,
                    world_engine::EdgeFilter::default(),
                )
                .unwrap();
            },
        },
        Command {
            name: "neighbourhood",
            kind: Reads,
            run: |f| {
                neighbourhood(&f.path, f.a, 2).unwrap();
            },
        },
        Command {
            name: "search_nodes",
            kind: Reads,
            run: |f| {
                search_nodes(&f.path, "Harasia", None).unwrap();
            },
        },
        Command {
            name: "list_tiers",
            kind: Reads,
            run: |f| {
                list_tiers(&f.path).unwrap();
            },
        },
        Command {
            name: "resolve_tiers",
            kind: Reads,
            run: |f| {
                resolve_tiers(&f.path, world_engine::EdgeFilter::default()).unwrap();
            },
        },
        Command {
            name: "tree_view",
            kind: Reads,
            run: |f| {
                tree_view(
                    &f.path,
                    Some(f.a),
                    HopLimit::All,
                    0,
                    true,
                    world_engine::EdgeFilter::default(),
                )
                .unwrap();
            },
        },
        Command {
            name: "list_unplaced",
            kind: Reads,
            run: |f| {
                list_unplaced(&f.path, 0, world_engine::EdgeFilter::default()).unwrap();
            },
        },
        Command {
            name: "list_hop_buttons",
            kind: Reads,
            run: |f| {
                list_hop_buttons(&f.path).unwrap();
            },
        },
        Command {
            name: "create_node",
            kind: Writes,
            run: |f| {
                create_node(&f.path, "A new Node").unwrap();
            },
        },
        Command {
            name: "update_node",
            kind: Writes,
            run: |f| {
                update_node(
                    &f.path,
                    f.a,
                    NodeContent {
                        title: "Harasia".into(),
                        hook: "A changed hook".into(),
                        ..Default::default()
                    },
                    None,
                )
                .unwrap();
            },
        },
        Command {
            name: "save_card",
            kind: Writes,
            run: |f| {
                save_card(
                    &f.path,
                    f.a,
                    CardContent {
                        title: "Harasia".into(),
                        hook: "A changed hook".into(),
                        traits: vec![],
                        secrets: vec![
                            SecretEntry {
                                id: None,
                                text: "It is built on bones.".into(),
                                known_by: KnownByContent {
                                    scope: KnownByScope::Some,
                                    being_hidden: true,
                                    knower_ids: vec![f.b],
                                },
                            },
                            SecretEntry {
                                id: None,
                                text: "The gate is never shut.".into(),
                                known_by: KnownByContent {
                                    scope: KnownByScope::Everyone,
                                    being_hidden: false,
                                    knower_ids: vec![],
                                },
                            },
                        ],
                    },
                    None,
                )
                .unwrap();
            },
        },
        Command {
            name: "set_node_text",
            kind: Writes,
            run: |f| {
                set_node_text(&f.path, f.a, TextField::Hook, "A changed hook", None).unwrap();
            },
        },
        Command {
            name: "delete_node",
            kind: Writes,
            run: |f| {
                delete_node(&f.path, f.b).unwrap();
            },
        },
        Command {
            name: "create_label",
            kind: Writes,
            run: |f| {
                create_label(&f.path, "Shrine").unwrap();
            },
        },
        Command {
            name: "rename_label",
            kind: Writes,
            run: |f| {
                rename_label(&f.path, f.label, "Ruined").unwrap();
            },
        },
        Command {
            name: "delete_label",
            kind: Writes,
            run: |f| {
                delete_label(&f.path, f.label).unwrap();
            },
        },
        Command {
            name: "set_node_labels",
            kind: Writes,
            run: |f| {
                set_node_labels(&f.path, f.a, &[f.label]).unwrap();
            },
        },
        Command {
            name: "create_edge",
            kind: Writes,
            run: |f| {
                create_edge(&f.path, f.b, f.a, "rules", false).unwrap();
            },
        },
        Command {
            name: "create_child_node",
            kind: Writes,
            run: |f| {
                create_child_node(&f.path, f.b, "A child", "located in", true).unwrap();
            },
        },
        Command {
            name: "rename_edge",
            kind: Writes,
            run: |f| {
                rename_edge(&f.path, f.edge, "borders").unwrap();
            },
        },
        Command {
            name: "set_edge_containment",
            kind: Writes,
            run: |f| {
                set_edge_containment(&f.path, f.edge, true).unwrap();
            },
        },
        Command {
            name: "reverse_edge",
            kind: Writes,
            run: |f| {
                reverse_edge(&f.path, f.edge).unwrap();
            },
        },
        Command {
            name: "set_edge_audiences",
            kind: Writes,
            run: |f| {
                world_engine::set_edge_audiences(&f.path, f.edge, &[f.a]).unwrap();
            },
        },
        Command {
            name: "set_edge_known_by",
            kind: Writes,
            run: |f| {
                let hidden_by_a = world_engine::KnownByContent {
                    scope: world_engine::KnownByScope::Some,
                    being_hidden: true,
                    knower_ids: vec![f.a],
                };
                world_engine::set_edge_known_by(&f.path, f.edge, hidden_by_a).unwrap();
            },
        },
        Command {
            name: "set_node_known_by",
            kind: Writes,
            run: |f| {
                let hidden_by_a = world_engine::KnownByContent {
                    scope: world_engine::KnownByScope::Some,
                    being_hidden: true,
                    knower_ids: vec![f.a],
                };
                world_engine::set_node_known_by(&f.path, f.cult, hidden_by_a).unwrap();
            },
        },
        Command {
            name: "accept_session_edge",
            kind: Writes,
            run: |f| {
                world_engine::accept_session_edge(&f.path, f.b, f.a, "rules", Some("Harasia"))
                    .unwrap();
            },
        },
        Command {
            name: "accept_session_edge_known_by",
            kind: Writes,
            run: |f| {
                world_engine::accept_session_edge_known_by(
                    &f.path,
                    f.b,
                    f.cult,
                    "rules",
                    world_engine::KnownByContent {
                        scope: world_engine::KnownByScope::Some,
                        being_hidden: true,
                        knower_ids: vec![f.a],
                    },
                    Some("Ashen Cult"),
                )
                .unwrap();
            },
        },
        Command {
            name: "edge_known_by_of_node",
            kind: Reads,
            run: |f| {
                world_engine::edge_known_by_of_node(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "edge_audiences_of_node",
            kind: Reads,
            run: |f| {
                world_engine::edge_audiences_of_node(&f.path, f.a).unwrap();
            },
        },
        Command {
            name: "set_edge_time_state",
            kind: Writes,
            run: |f| {
                world_engine::set_edge_time_state(&f.path, f.edge, world_engine::TimeState::Past)
                    .unwrap();
            },
        },
        Command {
            name: "set_edge_certainty",
            kind: Writes,
            run: |f| {
                world_engine::set_edge_certainty(&f.path, f.edge, world_engine::Certainty::Rumor)
                    .unwrap();
            },
        },
        Command {
            name: "set_edges_time_state",
            kind: Writes,
            run: |f| {
                world_engine::set_edges_time_state(
                    &f.path,
                    &[f.edge],
                    world_engine::TimeState::Past,
                )
                .unwrap();
            },
        },
        Command {
            name: "set_edges_certainty",
            kind: Writes,
            run: |f| {
                world_engine::set_edges_certainty(
                    &f.path,
                    &[f.edge],
                    world_engine::Certainty::Rumor,
                )
                .unwrap();
            },
        },
        Command {
            name: "delete_edge",
            kind: Writes,
            run: |f| {
                delete_edge(&f.path, f.edge).unwrap();
            },
        },
        Command {
            name: "assign_label_to_tier",
            kind: Writes,
            run: |f| {
                assign_label_to_tier(&f.path, f.label, tier_named(&f.path, "Town/Village"))
                    .unwrap();
            },
        },
        Command {
            name: "unassign_label_from_tier",
            kind: Writes,
            run: |f| {
                unassign_label_from_tier(&f.path, f.label).unwrap();
            },
        },
    ]
}

// The engine sources, embedded at compile time so the scan needs no file system lookups.
const ENGINE_SOURCES: [&str; 20] = [
    include_str!("../src/audiences.rs"),
    include_str!("../src/calendar.rs"),
    include_str!("../src/dates.rs"),
    include_str!("../src/eras.rs"),
    include_str!("../src/hop_buttons.rs"),
    include_str!("../src/tiers.rs"),
    include_str!("../src/conversations.rs"),
    include_str!("../src/embeddings.rs"),
    include_str!("../src/checkpoint.rs"),
    include_str!("../src/undo.rs"),
    include_str!("../src/edge_states.rs"),
    include_str!("../src/lib.rs"),
    include_str!("../src/graph.rs"),
    include_str!("../src/known_by.rs"),
    include_str!("../src/mentions.rs"),
    include_str!("../src/search.rs"),
    include_str!("../src/secrets.rs"),
    include_str!("../src/proposals.rs"),
    include_str!("../src/session_ai.rs"),
    include_str!("../src/world_rules.rs"),
];

/// The names of every `pub fn` in the engine whose parameter list takes a `&Path`.
fn public_path_functions() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for source in ENGINE_SOURCES {
        let mut rest = source;
        while let Some(i) = rest.find("pub fn ") {
            let after = &rest[i + "pub fn ".len()..];
            let name_end = after
                .find(|c: char| !(c.is_alphanumeric() || c == '_'))
                .expect("function name ends");
            let name = &after[..name_end];
            let open = after.find('(').expect("parameter list opens");
            let close = after.find(')').expect("parameter list closes");
            if after[open + 1..close].contains("&Path") {
                names.insert(name.to_string());
            }
            rest = &after[name_end..];
        }
    }
    names
}

/// The public path functions missing from the registered names, and registered names with no such function.
fn registration_gaps(
    public: &BTreeSet<String>,
    registered: &BTreeSet<String>,
) -> (Vec<String>, Vec<String>) {
    (
        public.difference(registered).cloned().collect(),
        registered.difference(public).cloned().collect(),
    )
}

#[test]
fn every_public_engine_function_that_takes_a_path_is_registered_in_the_command_table() {
    let registered: BTreeSet<String> = commands().iter().map(|c| c.name.to_string()).collect();
    let (unregistered, stale) = registration_gaps(&public_path_functions(), &registered);

    assert!(
        unregistered.is_empty() && stale.is_empty(),
        "public engine functions with a path parameter that are not in the command table: {unregistered:?}; \
         table entries with no such public function: {stale:?}. \
         Add each new command to commands() in tests/revision.rs as Writes, Reads or NoWorldData."
    );
}

#[test]
fn the_command_table_check_fails_when_a_writing_command_is_missing() {
    // The scan above must not pass by accident: with one command taken out of the table, it reports that command.
    let public = public_path_functions();
    let mut registered: BTreeSet<String> = commands().iter().map(|c| c.name.to_string()).collect();
    assert_eq!(registration_gaps(&public, &registered), (vec![], vec![]));

    registered.remove("dismiss_proposal");

    let (unregistered, stale) = registration_gaps(&public, &registered);
    assert_eq!(unregistered, vec!["dismiss_proposal".to_string()]);
    assert!(stale.is_empty());
}

#[test]
fn a_new_world_is_at_revision_zero() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("fresh.world");
    create_world(&path, "Fresh").unwrap();

    assert_eq!(world_revision(&path).unwrap(), 0);
}

#[test]
fn every_registered_command_bumps_the_revision_only_if_it_writes_world_data() {
    let template = fixture();
    for command in commands() {
        // Undo and redo need the history that building a fixture leaves behind.
        let f = if command.kind == Kind::History {
            fixture()
        } else {
            copy_of(&template)
        };
        let before = world_revision(&f.path).unwrap();

        (command.run)(&f);

        let after = world_revision(&f.path).unwrap();
        match command.kind {
            Kind::Writes => assert_eq!(
                after,
                before + 1,
                "{} changes World data, so it must bump the revision by exactly one",
                command.name
            ),
            Kind::History => {}
            Kind::Restores => assert_eq!(
                after,
                before + 1,
                "{} numbers the restored World one above the replaced one",
                command.name
            ),
            Kind::Reads | Kind::NoWorldData | Kind::Derived => assert_eq!(
                after, before,
                "{} must not change the revision",
                command.name
            ),
        }
    }
}

#[test]
fn a_refused_write_leaves_the_revision_unchanged() {
    let f = fixture();
    let before = world_revision(&f.path).unwrap();

    let err = create_edge(&f.path, f.a, f.a, "is itself", false).unwrap_err();

    assert!(matches!(err, EngineError::SelfLoop), "got {err:?}");
    assert_eq!(world_revision(&f.path).unwrap(), before);
}

/// The World's content tables, as text, for comparing a World before and after a change.
/// Also checks the full-text index against the Nodes, which undo must keep in step.
fn snapshot(path: &Path) -> Vec<(String, Vec<String>)> {
    let conn = Connection::open(path).unwrap();
    conn.execute(
        "INSERT INTO node_fts (node_fts, rank) VALUES ('integrity-check', 1)",
        [],
    )
    .expect("the full-text index matches the Nodes");
    [
        "nodes",
        "labels",
        "node_labels",
        "edges",
        "edge_audiences",
        "tiers",
        "tier_labels",
        "dismissed_proposals",
        "calendar",
        "calendar_months",
        "calendar_weekdays",
        "calendar_renames",
        "eras",
        "node_dates",
        "secrets",
        "secret_knowers",
        "node_knowers",
        "secret_edges",
    ]
    .iter()
    .map(|table| {
        let mut stmt = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = stmt.column_count();
        let mut rows: Vec<String> = stmt
            .query_map([], |row| {
                let cells: Vec<String> = (0..columns)
                    .map(|i| format!("{:?}", row.get::<_, Value>(i).unwrap()))
                    .collect();
                Ok(cells.join("|"))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        rows.sort();
        (table.to_string(), rows)
    })
    .collect()
}

#[test]
fn every_writing_command_undoes_and_redoes_the_world_exactly() {
    let template = fixture();
    for command in commands().into_iter().filter(|c| c.kind == Kind::Writes) {
        // No history of its own, so the undo label below can only come from the command.
        let f = copy_of(&template);
        let before = snapshot(&f.path);

        (command.run)(&f);
        let after = snapshot(&f.path);
        assert_ne!(
            before, after,
            "{} changed nothing in the fixture, so its undo cannot be checked",
            command.name
        );
        let labels = history_labels(&f.path).unwrap();
        assert!(
            labels.undo_label.is_some(),
            "{} recorded no undo step, so it does not go through the shared write path",
            command.name
        );

        undo(&f.path).unwrap();
        assert_eq!(
            snapshot(&f.path),
            before,
            "undoing {} restores the World exactly",
            command.name
        );
        redo(&f.path).unwrap();
        assert_eq!(
            snapshot(&f.path),
            after,
            "redoing {} restores the World exactly",
            command.name
        );
        undo(&f.path).unwrap();
        assert_eq!(
            snapshot(&f.path),
            before,
            "undoing {} again restores the World exactly",
            command.name
        );
    }
}

#[test]
fn only_the_shared_write_path_moves_the_revision() {
    // The revision is bumped in the journaled write path (undo.rs) and nowhere else, so no writing
    // command can change the World without its change being recorded.
    let lib = include_str!("../src/lib.rs");
    let graph = include_str!("../src/graph.rs");
    let mentions = include_str!("../src/mentions.rs");
    let search = include_str!("../src/search.rs");
    let embeddings = include_str!("../src/embeddings.rs");
    let conversations = include_str!("../src/conversations.rs");
    for (name, source) in [
        ("conversations.rs", conversations),
        ("embeddings.rs", embeddings),
        ("lib.rs", lib),
        ("graph.rs", graph),
        ("mentions.rs", mentions),
        ("search.rs", search),
    ] {
        let calls = source.matches("bump_revision(").count();
        let definition = usize::from(name == "lib.rs");
        assert_eq!(
            calls, definition,
            "{name} bumps the revision outside the shared write path"
        );
    }
}
