#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod delivery;
mod diag;
mod licences;
mod lore;
mod onboarding;
mod world_rules;

#[cfg(test)]
mod golden_tests;
#[cfg(test)]
#[path = "../../crates/world-engine/tests/golden/world.rs"]
mod golden_world;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use diagnostics::{log, Level, Origin};
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use world_engine::{
    Calendar, CalendarDate, CalendarInput, CalendarPreset, CardContent, ChildNode, DateEntry,
    DatedNode, DatedRename, Edge, EdgeDates, Era, EraInput, HistoricalEvent, HopLimit, Label,
    Neighbourhood, Node, NodeDates, NodeOccurrences, NodePage, NodeTier, Occurrence, RecentWorld,
    RenameInput, Repeat, SearchHit, TextChange, TextField, Tier, TreeView, WorldInfo,
};

// Tauri layer: passes engine types through, converts errors, and holds the window and desktop concerns.
// Rules live in the World Engine.

fn to_message<E: std::fmt::Display + 'static>(e: E) -> String {
    diag::record_failure(&e);
    e.to_string()
}

/// Environment variable that replaces the app-data folder (Worlds, the recent list and Checkpoints).
/// The end-to-end harness sets it so tests never touch a person's real data.
const DATA_DIR_ENV: &str = "DM_WORLD_DATA_DIR";

/// The override when one is set and not empty, else the app-data folder.
fn resolve_data_dir(override_dir: Option<OsString>, app_data: PathBuf) -> PathBuf {
    match override_dir {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => app_data,
    }
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let app_data = app.path().app_data_dir().map_err(to_message)?;
    Ok(resolve_data_dir(std::env::var_os(DATA_DIR_ENV), app_data))
}

fn recent_list_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_dir(app)?.join("recent-worlds.json"))
}

fn remember(app: &AppHandle, info: &WorldInfo) -> Result<(), String> {
    world_engine::record_recent_world(&recent_list_file(app)?, info).map_err(to_message)
}

/// Window close (ticket 30). The shell tracks the World the window has open (set by create_world and
/// open_world, cleared by close_world). With a World open, the close request is held: the shell emits
/// "app-closing" so the front end saves pending card typing and answers through close_flush_done (waited
/// for up to FLUSH_WAIT). Then the engine takes the close Checkpoint on a worker thread, bounded by
/// CHECKPOINT_WAIT. The window is destroyed whatever happened, so a failed or slow Checkpoint never traps
/// the DM: the failure is logged with eprintln, and no UI remains to show it. With no World open, the
/// window closes at once.
const FLUSH_WAIT: Duration = Duration::from_secs(2);
const CHECKPOINT_WAIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct OpenWorld(Mutex<Option<String>>);

#[derive(Default)]
struct FlushAck(Mutex<Option<mpsc::Sender<()>>>);

fn set_open_world(app: &AppHandle, path: &str) {
    *app.state::<OpenWorld>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(path.to_string());
}

fn clear_open_world(app: &AppHandle) {
    *app.state::<OpenWorld>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
}

/// The close-time Checkpoint's failure: the text goes to stderr, and the app log keeps the reason code
/// only (ADR 0021), never the text, which can quote a path.
fn log_close_checkpoint(outcome: world_engine::CheckpointOutcome) {
    if let world_engine::CheckpointOutcome::Failed(failure) = outcome {
        eprintln!("Checkpoint at close failed: {}", failure.reason);
        log(
            Level::Warn,
            Origin::Engine,
            "close.checkpoint_failed",
            json!({ "reason": failure.code.as_str() }),
        );
    }
}

fn finish_close(app: AppHandle, window: tauri::Window, path: String) {
    let (ack_tx, ack_rx) = mpsc::channel();
    *app.state::<FlushAck>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(ack_tx);
    let _ = app.emit("app-closing", ());
    if ack_rx.recv_timeout(FLUSH_WAIT).is_err() {
        eprintln!(
            "Pending edits were not confirmed saved within {} seconds; closing anyway.",
            FLUSH_WAIT.as_secs()
        );
        log(
            Level::Warn,
            Origin::Engine,
            "close.flush_timeout",
            json!({ "seconds": FLUSH_WAIT.as_secs() }),
        );
    }
    *app.state::<FlushAck>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;

    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done_tx.send(world_engine::close_world(Path::new(&path)));
    });
    match done_rx.recv_timeout(CHECKPOINT_WAIT) {
        Ok(outcome) => log_close_checkpoint(outcome),
        Err(_) => {
            eprintln!(
                "Checkpoint at close did not finish within {} seconds; closing anyway.",
                CHECKPOINT_WAIT.as_secs()
            );
            log(
                Level::Warn,
                Origin::Engine,
                "close.checkpoint_timeout",
                json!({ "seconds": CHECKPOINT_WAIT.as_secs() }),
            );
        }
    }
    clear_open_world(&app);
    let _ = window.destroy();
}

#[tauri::command]
fn close_flush_done(app: AppHandle) {
    if let Some(tx) = app
        .state::<FlushAck>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        let _ = tx.send(());
    }
}

#[tauri::command]
fn create_world(app: AppHandle, name: String) -> Result<WorldInfo, String> {
    let path = world_engine::default_world_path(&data_dir(&app)?, &name).map_err(to_message)?;
    let info = world_engine::create_world(&path, &name).map_err(to_message)?;
    world_engine::checkpoint_on_open(&path);
    remember(&app, &info)?;
    let path_text = info.path.to_string_lossy().into_owned();
    set_open_world(&app, &path_text);
    lore::world_opened(&app, &path_text);
    Ok(info)
}

#[tauri::command]
fn open_world(app: AppHandle, path: String) -> Result<WorldInfo, String> {
    let info = world_engine::open_world(Path::new(&path)).map_err(to_message)?;
    // Checkpoints are invisible: a changed World is protected on open; a failure never blocks opening.
    world_engine::checkpoint_on_open(Path::new(&path));
    remember(&app, &info)?;
    let path_text = info.path.to_string_lossy().into_owned();
    set_open_world(&app, &path_text);
    lore::world_opened(&app, &path_text);
    Ok(info)
}

#[tauri::command]
fn recent_worlds(app: AppHandle) -> Result<Vec<RecentWorld>, String> {
    let list = world_engine::recent_worlds(&recent_list_file(&app)?).map_err(to_message)?;
    Ok(list)
}

#[tauri::command]
fn list_nodes(world_path: String) -> Result<Vec<Node>, String> {
    let list = world_engine::list_nodes(Path::new(&world_path)).map_err(to_message)?;
    Ok(list)
}

#[tauri::command]
fn create_node(world_path: String, title: String) -> Result<Node, String> {
    let node = world_engine::create_node(Path::new(&world_path), &title).map_err(to_message)?;
    Ok(node)
}

#[tauri::command]
fn save_card(
    world_path: String,
    id: i64,
    content: CardContent,
    group: Option<String>,
) -> Result<Node, String> {
    let node = world_engine::save_card(Path::new(&world_path), id, content, group.as_deref())
        .map_err(to_message)?;
    Ok(node)
}

#[tauri::command]
fn set_node_text(
    world_path: String,
    id: i64,
    field: TextField,
    text: String,
    group: Option<String>,
) -> Result<TextChange, String> {
    let change =
        world_engine::set_node_text(Path::new(&world_path), id, field, &text, group.as_deref())
            .map_err(to_message)?;
    Ok(change)
}

#[tauri::command]
fn list_stubs(world_path: String) -> Result<Vec<Node>, String> {
    let list = world_engine::list_stubs(Path::new(&world_path)).map_err(to_message)?;
    Ok(list)
}

/// Every Node marked Needs detail (ADR 0030), the provisional list beside the Stubs list.
#[tauri::command]
fn list_needs_detail(world_path: String) -> Result<Vec<Node>, String> {
    let list = world_engine::list_needs_detail(Path::new(&world_path)).map_err(to_message)?;
    Ok(list)
}

/// The World's calendar (ADR 0026), or nothing when the World has none.
#[tauri::command]
fn read_calendar(world_path: String) -> Result<Option<Calendar>, String> {
    let calendar = world_engine::read_calendar(Path::new(&world_path)).map_err(to_message)?;
    Ok(calendar)
}

/// Saves the whole calendar. A refused edit carries the Nodes, Edges and Eras it would break (ticket 08).
#[tauri::command]
fn save_calendar(
    world_path: String,
    input: CalendarInput,
) -> Result<Calendar, world_engine::CalendarWriteError> {
    world_engine::save_calendar(Path::new(&world_path), input).map_err(calendar_write_failure)
}

/// Records a failed calendar command for diagnostics, then sends the engine's wire form of it.
fn calendar_write_failure(e: world_engine::EngineError) -> world_engine::CalendarWriteError {
    diag::record_failure(&e);
    world_engine::calendar_write_error(e)
}

/// The dated renames of month and weekday names, in order (ADR 0026, ticket 07).
#[tauri::command]
fn list_calendar_renames(world_path: String) -> Result<Vec<DatedRename>, String> {
    let renames =
        world_engine::list_calendar_renames(Path::new(&world_path)).map_err(to_message)?;
    Ok(renames)
}

/// Records a dated rename; a refused rename is returned as the engine's message.
#[tauri::command]
fn add_calendar_rename(world_path: String, input: RenameInput) -> Result<DatedRename, String> {
    let saved =
        world_engine::add_calendar_rename(Path::new(&world_path), input).map_err(to_message)?;
    Ok(saved)
}

/// Removes a dated rename. Stored dates are unaffected.
#[tauri::command]
fn delete_calendar_rename(world_path: String, id: i64) -> Result<(), String> {
    world_engine::delete_calendar_rename(Path::new(&world_path), id).map_err(to_message)?;
    Ok(())
}

#[tauri::command]
fn turn_off_calendar(world_path: String) -> Result<(), world_engine::CalendarWriteError> {
    world_engine::turn_off_calendar(Path::new(&world_path)).map_err(calendar_write_failure)?;
    Ok(())
}

/// Turns a switched-off calendar back on, with its Eras and dates (ticket 15).
#[tauri::command]
fn turn_on_calendar(
    world_path: String,
) -> Result<world_engine::Calendar, world_engine::CalendarWriteError> {
    world_engine::turn_on_calendar(Path::new(&world_path)).map_err(calendar_write_failure)
}

/// Whether the World's calendar is switched off and kept (ticket 15).
#[tauri::command]
fn calendar_is_off(world_path: String) -> Result<bool, String> {
    world_engine::calendar_is_off(Path::new(&world_path)).map_err(to_message)
}

/// The Eras in order (ADR 0026, ticket 02).
#[tauri::command]
fn list_eras(world_path: String) -> Result<Vec<Era>, String> {
    let eras = world_engine::list_eras(Path::new(&world_path)).map_err(to_message)?;
    Ok(eras)
}

/// Saves the whole Era list; a refused list is returned as the engine's message.
#[tauri::command]
fn save_eras(world_path: String, eras: Vec<EraInput>) -> Result<Vec<Era>, String> {
    let saved = world_engine::save_eras(Path::new(&world_path), eras).map_err(to_message)?;
    Ok(saved)
}

/// Deletes the Era at `position`; its span goes to the Era before it.
#[tauri::command]
fn delete_era(world_path: String, position: u32) -> Result<Vec<Era>, String> {
    let remaining =
        world_engine::delete_era(Path::new(&world_path), position).map_err(to_message)?;
    Ok(remaining)
}

/// The dates of an Event or Period Node (ADR 0026, ticket 03), with their display text.
#[tauri::command]
fn node_dates(world_path: String, node_id: i64) -> Result<NodeDates, String> {
    let dates = world_engine::node_dates(Path::new(&world_path), node_id).map_err(to_message)?;
    Ok(dates)
}

/// Sets the dates of an Event or Period Node; a refused date is returned as the engine's message.
#[tauri::command]
fn set_node_dates(
    world_path: String,
    node_id: i64,
    start: Option<DateEntry>,
    end: Option<DateEntry>,
) -> Result<NodeDates, String> {
    let dates = world_engine::set_node_dates(Path::new(&world_path), node_id, start, end)
        .map_err(to_message)?;
    Ok(dates)
}

/// The since and until dates of an Edge (ADR 0026, ticket 06), with their display text and the Time State warning.
#[tauri::command]
fn edge_dates(world_path: String, edge_id: i64) -> Result<EdgeDates, String> {
    let dates = world_engine::edge_dates(Path::new(&world_path), edge_id).map_err(to_message)?;
    Ok(dates)
}

/// The dates of every Edge of a Node, in one read, for the Edges list (ticket 06 follow-up).
#[tauri::command]
fn edge_dates_of_node(world_path: String, node_id: i64) -> Result<Vec<EdgeDates>, String> {
    let dates =
        world_engine::edge_dates_of_node(Path::new(&world_path), node_id).map_err(to_message)?;
    Ok(dates)
}

/// The Known by of every Edge of a Node, whatever its level, in one read for the Edges list (ADR 0034).
#[tauri::command]
fn edge_known_by_of_node(
    world_path: String,
    node_id: i64,
) -> Result<Vec<world_engine::EdgeKnownBy>, String> {
    world_engine::edge_known_by_of_node(Path::new(&world_path), node_id).map_err(to_message)
}

/// Sets who knows an Edge: Everyone, Only these (with a being-hidden switch) or Nobody (ADR 0034).
#[tauri::command]
fn set_edge_known_by(
    world_path: String,
    edge_id: i64,
    known_by: world_engine::KnownByContent,
) -> Result<world_engine::KnownBy, String> {
    world_engine::set_edge_known_by(Path::new(&world_path), edge_id, known_by).map_err(to_message)
}

/// Sets the since and until dates of an Edge; a refused date is returned as the engine's message.
#[tauri::command]
fn set_edge_dates(
    world_path: String,
    edge_id: i64,
    since: Option<DateEntry>,
    until: Option<DateEntry>,
) -> Result<EdgeDates, String> {
    let dates = world_engine::set_edge_dates(Path::new(&world_path), edge_id, since, until)
        .map_err(to_message)?;
    Ok(dates)
}

/// Sets how an Event or Period Node repeats, or stops it with `None`; a refused repeat is the engine's message.
#[tauri::command]
fn set_node_repeat(
    world_path: String,
    node_id: i64,
    repeat: Option<Repeat>,
) -> Result<NodeDates, String> {
    let dates = world_engine::set_node_repeat(Path::new(&world_path), node_id, repeat)
        .map_err(to_message)?;
    Ok(dates)
}

/// Every dated Event and Period in calendar order, for the lists and, later, the timeline.
#[tauri::command]
fn list_dated(world_path: String) -> Result<Vec<DatedNode>, String> {
    let nodes = world_engine::list_dated(Path::new(&world_path)).map_err(to_message)?;
    Ok(nodes)
}

/// The occurrences of a dated Node that overlap the days from `from` to `to` (ADR 0026, ticket 04). Computed on
/// demand; the Timeline asks for them at day and month zoom.
#[tauri::command]
fn repeat_occurrences(
    world_path: String,
    node_id: i64,
    from: CalendarDate,
    to: CalendarDate,
) -> Result<Vec<Occurrence>, String> {
    let found = world_engine::repeat_occurrences(Path::new(&world_path), node_id, from, to)
        .map_err(to_message)?;
    Ok(found)
}

/// The occurrences of every repeating dated Node that overlap the days from `from` to `to`, in one call (the Timeline
/// asks for them all at once at day and month zoom).
#[tauri::command]
fn repeat_occurrences_in_range(
    world_path: String,
    from: CalendarDate,
    to: CalendarDate,
) -> Result<Vec<NodeOccurrences>, String> {
    let found = world_engine::repeat_occurrences_in_range(Path::new(&world_path), from, to)
        .map_err(to_message)?;
    Ok(found)
}

/// The starting calendar for a preset, for the Settings editor to fill in.
#[tauri::command]
fn calendar_preset(preset: CalendarPreset) -> CalendarInput {
    world_engine::calendar_preset(preset)
}

#[tauri::command]
fn list_labels(world_path: String) -> Result<Vec<Label>, String> {
    let list = world_engine::list_labels(Path::new(&world_path)).map_err(to_message)?;
    Ok(list)
}

#[tauri::command]
fn create_label(world_path: String, name: String) -> Result<Label, String> {
    let label = world_engine::create_label(Path::new(&world_path), &name).map_err(to_message)?;
    Ok(label)
}

/// What a refused delete_label call sends the UI: the in-use refusal with the blocking Nodes, or a message.
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum DeleteLabelError {
    LabelInUse {
        name: String,
        count: usize,
        node_ids: Vec<i64>,
    },
    Message {
        message: String,
    },
}

fn delete_label_refusal(e: world_engine::EngineError) -> DeleteLabelError {
    match e {
        world_engine::EngineError::LabelInUse {
            name,
            count,
            node_ids,
        } => DeleteLabelError::LabelInUse {
            name,
            count,
            node_ids,
        },
        other => DeleteLabelError::Message {
            message: to_message(other),
        },
    }
}

#[tauri::command]
fn delete_label(world_path: String, id: i64) -> Result<(), DeleteLabelError> {
    world_engine::delete_label(Path::new(&world_path), id).map_err(delete_label_refusal)
}

#[tauri::command]
fn rename_label(world_path: String, id: i64, name: String) -> Result<Label, String> {
    let label =
        world_engine::rename_label(Path::new(&world_path), id, &name).map_err(to_message)?;
    Ok(label)
}

#[tauri::command]
fn set_node_labels(world_path: String, id: i64, label_ids: Vec<i64>) -> Result<Node, String> {
    let node = world_engine::set_node_labels(Path::new(&world_path), id, &label_ids)
        .map_err(to_message)?;
    Ok(node)
}

/// Sets who knows a Node: Everyone, Only these (and whether they hide it) or Nobody (ADR 0034).
#[tauri::command]
fn set_node_known_by(
    world_path: String,
    id: i64,
    known_by: world_engine::KnownByContent,
) -> Result<world_engine::KnownBy, String> {
    let known = world_engine::set_node_known_by(Path::new(&world_path), id, known_by)
        .map_err(to_message)?;
    Ok(known)
}

#[tauri::command]
fn list_nodes_with_label(world_path: String, label_id: i64) -> Result<Vec<Node>, String> {
    let list = world_engine::list_nodes_with_label(Path::new(&world_path), label_id)
        .map_err(to_message)?;
    Ok(list)
}

/// Tab child creation: the Node and its Edge are saved in one engine transaction.
#[tauri::command]
fn create_child_node(
    world_path: String,
    parent_id: i64,
    title: String,
    predicate: String,
    containment: bool,
) -> Result<ChildNode, String> {
    let child = world_engine::create_child_node(
        Path::new(&world_path),
        parent_id,
        &title,
        &predicate,
        containment,
    )
    .map_err(to_message)?;
    Ok(child)
}

#[tauri::command]
fn create_edge(
    world_path: String,
    source: i64,
    target: i64,
    predicate: String,
    containment: bool,
) -> Result<Edge, String> {
    let edge = world_engine::create_edge(
        Path::new(&world_path),
        source,
        target,
        &predicate,
        containment,
    )
    .map_err(to_message)?;
    Ok(edge)
}

/// Accepts a session Proposal's new Edge, naming its Audience when the DM kept one (ticket 03).
#[tauri::command]
fn accept_session_edge(
    world_path: String,
    source: i64,
    target: i64,
    predicate: String,
    audience: Option<String>,
) -> Result<Edge, String> {
    let edge = world_engine::accept_session_edge(
        Path::new(&world_path),
        source,
        target,
        &predicate,
        audience.as_deref(),
    )
    .map_err(to_message)?;
    Ok(edge)
}

/// Accepts a session Proposal's new Edge with the Known by the DM reviewed, and a title for a new knower (ADR 0034).
#[tauri::command]
fn accept_session_edge_known_by(
    world_path: String,
    source: i64,
    target: i64,
    predicate: String,
    known_by: world_engine::KnownByContent,
    new_knower: Option<String>,
) -> Result<Edge, String> {
    let edge = world_engine::accept_session_edge_known_by(
        Path::new(&world_path),
        source,
        target,
        &predicate,
        known_by,
        new_knower.as_deref(),
    )
    .map_err(to_message)?;
    Ok(edge)
}

#[tauri::command]
fn rename_edge(world_path: String, id: i64, predicate: String) -> Result<Edge, String> {
    let edge =
        world_engine::rename_edge(Path::new(&world_path), id, &predicate).map_err(to_message)?;
    Ok(edge)
}

#[tauri::command]
fn set_edge_containment(world_path: String, id: i64, containment: bool) -> Result<Edge, String> {
    let edge = world_engine::set_edge_containment(Path::new(&world_path), id, containment)
        .map_err(to_message)?;
    Ok(edge)
}

#[tauri::command]
fn reverse_edge(world_path: String, id: i64) -> Result<Edge, String> {
    let edge = world_engine::reverse_edge(Path::new(&world_path), id).map_err(to_message)?;
    Ok(edge)
}

#[tauri::command]
fn delete_edge(world_path: String, id: i64) -> Result<(), String> {
    world_engine::delete_edge(Path::new(&world_path), id).map_err(to_message)
}

#[tauri::command]
fn node_edges(world_path: String, node_id: i64) -> Result<Vec<world_engine::NodeEdge>, String> {
    world_engine::edges_of_node(Path::new(&world_path), node_id).map_err(to_message)
}

#[tauri::command]
// The Tauri command takes the UI's arguments by name; splitting them would change the contract the UI calls.
#[allow(clippy::too_many_arguments)]
fn neighbourhood(
    world_path: String,
    focus_id: i64,
    hops: HopLimit,
    offset: Option<usize>,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
    as_of: Option<world_engine::CalendarDate>,
    audience: Option<i64>,
) -> Result<Neighbourhood, String> {
    let hood = world_engine::neighbourhood_page(
        Path::new(&world_path),
        focus_id,
        hops,
        offset.unwrap_or(0),
        world_engine::EdgeFilter {
            as_of,
            audience,
            ..world_engine::EdgeFilter::from_flags(include_past, include_rumors)
        },
    )
    .map_err(to_message)?;
    Ok(hood)
}

/// The tree under a focus (or the forest's top levels when focus_id is absent), one batch at a time.
#[tauri::command]
// The Tauri command takes the UI's arguments by name; splitting them would change the contract the UI calls.
#[allow(clippy::too_many_arguments)]
fn tree_view(
    world_path: String,
    focus_id: Option<i64>,
    levels: HopLimit,
    offset: Option<usize>,
    include_other_links: Option<bool>,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
    as_of: Option<world_engine::CalendarDate>,
    audience: Option<i64>,
) -> Result<TreeView, String> {
    let view = world_engine::tree_view(
        Path::new(&world_path),
        focus_id,
        levels,
        offset.unwrap_or(0),
        include_other_links.unwrap_or(false),
        world_engine::EdgeFilter {
            as_of,
            audience,
            ..world_engine::EdgeFilter::from_flags(include_past, include_rumors)
        },
    )
    .map_err(to_message)?;
    Ok(view)
}

/// The Nodes in no containment relationship, one page at a time.
#[tauri::command]
fn list_unplaced(
    world_path: String,
    offset: Option<usize>,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
    as_of: Option<world_engine::CalendarDate>,
    audience: Option<i64>,
) -> Result<NodePage, String> {
    let page = world_engine::list_unplaced(
        Path::new(&world_path),
        offset.unwrap_or(0),
        world_engine::EdgeFilter {
            as_of,
            audience,
            ..world_engine::EdgeFilter::from_flags(include_past, include_rumors)
        },
    )
    .map_err(to_message)?;
    Ok(page)
}

/// The Nodes and Edges the "View as" audience and the "as of a date" view leave out, for ghosting them instead of
/// hiding them (ADR 0028, ADR 0031). Both filters go in one set, so the ghosts match what the queries drop.
#[tauri::command]
fn hidden_in_view(
    world_path: String,
    as_of: Option<world_engine::CalendarDate>,
    audience: Option<i64>,
) -> Result<world_engine::AsOfHidden, String> {
    world_engine::hidden_in_view(
        Path::new(&world_path),
        world_engine::EdgeFilter {
            as_of,
            audience,
            ..world_engine::EdgeFilter::default()
        },
    )
    .map_err(to_message)
}

#[tauri::command]
fn set_edge_time_state(world_path: String, id: i64, state: String) -> Result<Edge, String> {
    let edge = world_engine::set_edge_time_state(
        Path::new(&world_path),
        id,
        world_engine::TimeState::from_word(&state).map_err(to_message)?,
    )
    .map_err(to_message)?;
    Ok(edge)
}

#[tauri::command]
fn set_edge_certainty(world_path: String, id: i64, state: String) -> Result<Edge, String> {
    let edge = world_engine::set_edge_certainty(
        Path::new(&world_path),
        id,
        world_engine::Certainty::from_word(&state).map_err(to_message)?,
    )
    .map_err(to_message)?;
    Ok(edge)
}

#[tauri::command]
fn set_edges_time_state(
    world_path: String,
    ids: Vec<i64>,
    state: String,
) -> Result<Vec<Edge>, String> {
    let edges = world_engine::set_edges_time_state(
        Path::new(&world_path),
        &ids,
        world_engine::TimeState::from_word(&state).map_err(to_message)?,
    )
    .map_err(to_message)?;
    Ok(edges)
}

#[tauri::command]
fn set_edges_certainty(
    world_path: String,
    ids: Vec<i64>,
    state: String,
) -> Result<Vec<Edge>, String> {
    let edges = world_engine::set_edges_certainty(
        Path::new(&world_path),
        &ids,
        world_engine::Certainty::from_word(&state).map_err(to_message)?,
    )
    .map_err(to_message)?;
    Ok(edges)
}

#[tauri::command]
fn search_nodes(
    world_path: String,
    query: String,
    label_id: Option<i64>,
) -> Result<Vec<SearchHit>, String> {
    let hits =
        world_engine::search_nodes(Path::new(&world_path), &query, label_id).map_err(to_message)?;
    Ok(hits)
}

/// The visible length of a hook being typed, and the limit the engine enforces.
#[tauri::command]
fn hook_length(text: String) -> world_engine::HookLength {
    world_engine::hook_length(&text)
}

#[tauri::command]
fn node_deletion_impact(world_path: String, id: i64) -> Result<usize, String> {
    world_engine::node_deletion_impact(Path::new(&world_path), id).map_err(to_message)
}

#[tauri::command]
fn node_known_by_count(world_path: String, id: i64) -> Result<usize, String> {
    world_engine::node_known_by_count(Path::new(&world_path), id).map_err(to_message)
}

#[tauri::command]
fn facts_left_to_nobody(world_path: String, id: i64) -> Result<usize, String> {
    world_engine::facts_left_to_nobody(Path::new(&world_path), id).map_err(to_message)
}

#[tauri::command]
fn delete_node(world_path: String, id: i64) -> Result<usize, String> {
    world_engine::delete_node(Path::new(&world_path), id).map_err(to_message)
}

#[tauri::command]
fn list_tiers(world_path: String) -> Result<Vec<Tier>, String> {
    let list = world_engine::list_tiers(Path::new(&world_path)).map_err(to_message)?;
    Ok(list)
}

#[tauri::command]
fn assign_label_to_tier(
    world_path: String,
    label_id: i64,
    tier_id: i64,
) -> Result<Vec<Tier>, String> {
    let list = world_engine::assign_label_to_tier(Path::new(&world_path), label_id, tier_id)
        .map_err(to_message)?;
    Ok(list)
}

#[tauri::command]
fn unassign_label_from_tier(world_path: String, label_id: i64) -> Result<Vec<Tier>, String> {
    let list = world_engine::unassign_label_from_tier(Path::new(&world_path), label_id)
        .map_err(to_message)?;
    Ok(list)
}

#[tauri::command]
fn resolve_tiers(
    world_path: String,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
    as_of: Option<world_engine::CalendarDate>,
    audience: Option<i64>,
) -> Result<Vec<NodeTier>, String> {
    let list = world_engine::resolve_tiers(
        Path::new(&world_path),
        world_engine::EdgeFilter {
            as_of,
            audience,
            ..world_engine::EdgeFilter::from_flags(include_past, include_rumors)
        },
    )
    .map_err(to_message)?;
    Ok(list)
}

#[tauri::command]
fn list_hop_buttons(world_path: String) -> Result<Vec<u8>, String> {
    world_engine::list_hop_buttons(Path::new(&world_path)).map_err(to_message)
}

#[tauri::command]
fn add_hop_button(world_path: String, number: i64) -> Result<Vec<u8>, String> {
    world_engine::add_hop_button(Path::new(&world_path), number).map_err(to_message)
}

#[tauri::command]
fn remove_hop_button(world_path: String, number: i64) -> Result<Vec<u8>, String> {
    world_engine::remove_hop_button(Path::new(&world_path), number).map_err(to_message)
}

#[tauri::command]
fn world_revision(world_path: String) -> Result<u64, String> {
    world_engine::world_revision(Path::new(&world_path)).map_err(to_message)
}

#[tauri::command]
fn undo(world_path: String) -> Result<world_engine::History, String> {
    world_engine::undo(Path::new(&world_path)).map_err(to_message)
}

#[tauri::command]
fn redo(world_path: String) -> Result<world_engine::History, String> {
    world_engine::redo(Path::new(&world_path)).map_err(to_message)
}

#[tauri::command]
fn history_labels(world_path: String) -> Result<world_engine::History, String> {
    world_engine::history_labels(Path::new(&world_path)).map_err(to_message)
}

#[tauri::command]
fn close_world(app: AppHandle, world_path: String) {
    log_close_checkpoint(world_engine::close_world(Path::new(&world_path)));
    clear_open_world(&app);
    lore::world_closed(&app);
}

#[tauri::command]
fn list_checkpoints(world_path: String) -> Result<Vec<world_engine::Checkpoint>, String> {
    world_engine::list_checkpoints(Path::new(&world_path)).map_err(to_message)
}

#[tauri::command]
fn restore_checkpoint(
    app: AppHandle,
    world_path: String,
    id: String,
    chats: world_engine::RestoreChats,
) -> Result<WorldInfo, String> {
    let info =
        world_engine::restore_checkpoint(Path::new(&world_path), &id, chats).map_err(to_message)?;
    lore::world_opened(&app, &world_path);
    Ok(info)
}

/// The session proposals are returned as the engine's camelCase shape (see SessionProposals).
#[tauri::command]
fn session_proposals(
    world_path: String,
    session_node_id: i64,
) -> Result<world_engine::SessionProposals, String> {
    world_engine::session_proposals(Path::new(&world_path), session_node_id).map_err(to_message)
}

#[tauri::command]
fn dismiss_proposal(
    world_path: String,
    session_node_id: i64,
    fingerprint: String,
) -> Result<(), String> {
    world_engine::dismiss_proposal(Path::new(&world_path), session_node_id, &fingerprint)
        .map_err(to_message)
}

/// Several fingerprints at once, as one undo step (an Edge row that several bullets raised).
#[tauri::command]
fn dismiss_proposals(
    world_path: String,
    session_node_id: i64,
    fingerprints: Vec<String>,
) -> Result<(), String> {
    world_engine::dismiss_proposals(Path::new(&world_path), session_node_id, &fingerprints)
        .map_err(to_message)
}

#[tauri::command]
fn create_historical_event(
    world_path: String,
    session_node_id: i64,
    title: Option<String>,
    keep_known_by: bool,
) -> Result<HistoricalEvent, String> {
    let event = world_engine::create_historical_event(
        Path::new(&world_path),
        session_node_id,
        title.as_deref(),
        keep_known_by,
    )
    .map_err(to_message)?;
    Ok(event)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(OpenWorld::default())
        .manage(FlushAck::default())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle().clone();
                let open = app
                    .state::<OpenWorld>()
                    .0
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if let Some(path) = open {
                    api.prevent_close();
                    let window = window.clone();
                    std::thread::spawn(move || finish_close(app, window, path));
                }
            }
        })
        .setup(|app| {
            let data = data_dir(app.handle())?;
            diag::init(app.handle(), &data)?;
            ai::init(app.handle(), &data)?;
            lore::init(app.handle())?;
            delivery::init(app.handle(), &data);
            world_engine::set_checkpoint_dir(&data.join("checkpoints"));
            Ok(())
        })
        .invoke_handler(diag::logged(tauri::generate_handler![
            diag::log_ui,
            diag::diagnostic_settings,
            diag::set_diagnostic_settings,
            diag::previous_exit,
            diag::export_diagnostic_bundle,
            ai::ai_status,
            ai::gpu_picker,
            ai::choose_gpu,
            ai::recheck_ai,
            ai::ai_generate,
            ai::ai_cancel,
            lore::embedding_status,
            lore::search_lore,
            lore::ask_lore,
            lore::cancel_lore_answer,
            lore::save_conversation,
            lore::list_conversations,
            lore::load_conversation,
            lore::delete_conversation,
            delivery::model_download_plan,
            delivery::download_models,
            delivery::cancel_model_download,
            world_rules::world_rules_status,
            licences::licence_screen,
            licences::licence_text,
            licences::end_user_terms,
            onboarding::list_onboarding_summaries,
            onboarding::load_onboarding_summary,
            onboarding::delete_onboarding_summary,
            ai::ai_session_proposals,
            create_world,
            open_world,
            world_revision,
            recent_worlds,
            list_nodes,
            create_node,
            save_card,
            list_labels,
            create_label,
            rename_label,
            delete_label,
            set_node_labels,
            set_node_known_by,
            list_nodes_with_label,
            create_edge,
            accept_session_edge,
            accept_session_edge_known_by,
            create_child_node,
            rename_edge,
            set_edge_containment,
            reverse_edge,
            set_edge_time_state,
            set_edge_certainty,
            set_edges_time_state,
            set_edges_certainty,
            delete_edge,
            node_edges,
            neighbourhood,
            hidden_in_view,
            tree_view,
            list_unplaced,
            search_nodes,
            node_deletion_impact,
            node_known_by_count,
            facts_left_to_nobody,
            hook_length,
            delete_node,
            set_node_text,
            list_stubs,
            list_needs_detail,
            read_calendar,
            save_calendar,
            turn_off_calendar,
            turn_on_calendar,
            calendar_is_off,
            list_calendar_renames,
            add_calendar_rename,
            delete_calendar_rename,
            list_eras,
            save_eras,
            delete_era,
            node_dates,
            set_node_dates,
            edge_dates,
            edge_dates_of_node,
            edge_known_by_of_node,
            set_edge_known_by,
            set_edge_dates,
            set_node_repeat,
            list_dated,
            repeat_occurrences,
            repeat_occurrences_in_range,
            calendar_preset,
            list_tiers,
            assign_label_to_tier,
            unassign_label_from_tier,
            resolve_tiers,
            list_hop_buttons,
            add_hop_button,
            remove_hop_button,
            undo,
            redo,
            history_labels,
            close_world,
            list_checkpoints,
            restore_checkpoint,
            session_proposals,
            dismiss_proposal,
            dismiss_proposals,
            create_historical_event,
            close_flush_done
        ]))
        .build(tauri::generate_context!())
        .expect("error while building DM World Knowledge Graph")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                ai::end(app);
                diag::end(app);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_in_use_refusal_reaches_the_ui_as_a_structured_payload_with_every_node_id() {
        let refusal = delete_label_refusal(world_engine::EngineError::LabelInUse {
            name: "Ruin".to_string(),
            count: 2,
            node_ids: vec![4, 9],
        });
        let json = serde_json::to_value(&refusal).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "kind": "label_in_use",
                "name": "Ruin",
                "count": 2,
                "node_ids": [4, 9]
            })
        );
    }

    #[test]
    fn other_delete_refusals_reach_the_ui_as_a_message() {
        let refusal = delete_label_refusal(world_engine::EngineError::LabelNotFound(7));
        let json = serde_json::to_value(&refusal).unwrap();
        assert_eq!(json["kind"], "message");
        assert_eq!(json["message"], "No Label with id 7 in this World.");
    }

    #[test]
    fn data_dir_is_the_app_data_folder_without_an_override() {
        let app = PathBuf::from("C:/app-data");
        assert_eq!(resolve_data_dir(None, app.clone()), app);
    }

    #[test]
    fn data_dir_override_replaces_the_app_data_folder() {
        let app = PathBuf::from("C:/app-data");
        assert_eq!(
            resolve_data_dir(Some(OsString::from("D:/e2e/run-1")), app),
            PathBuf::from("D:/e2e/run-1")
        );
    }

    #[test]
    fn an_empty_override_is_ignored() {
        let app = PathBuf::from("C:/app-data");
        assert_eq!(resolve_data_dir(Some(OsString::new()), app.clone()), app);
    }
}
