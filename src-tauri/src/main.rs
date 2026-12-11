#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod delivery;
mod diag;
mod lore;
mod onboarding;

#[cfg(test)]
mod golden_tests;
#[cfg(test)]
#[path = "../../crates/world-engine/tests/golden/world.rs"]
mod golden_world;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use world_engine::{
    Certainty, Edge, EdgeDirection, Label, NeighbourNode, Neighbourhood, Node, NodeContent,
    NodeEdge, NodePage, NodeTier, RecentWorld, SearchHit, TextChange, TextField, Tier, TierRef,
    TimeState, TreeNode, TreeView, WorldInfo,
};

/// Tauri layer: converts types and errors. Rules live in the World Engine.

#[derive(Serialize)]
struct WorldInfoDto {
    path: String,
    name: String,
    schema_version: u32,
    upgrade_notes: Vec<String>,
}

impl From<WorldInfo> for WorldInfoDto {
    fn from(info: WorldInfo) -> Self {
        WorldInfoDto {
            path: info.path.to_string_lossy().into_owned(),
            name: info.name,
            schema_version: info.schema_version,
            upgrade_notes: info.upgrade_notes,
        }
    }
}

#[derive(Serialize)]
struct RecentWorldDto {
    path: String,
    name: String,
}

impl From<RecentWorld> for RecentWorldDto {
    fn from(w: RecentWorld) -> Self {
        RecentWorldDto {
            path: w.path.to_string_lossy().into_owned(),
            name: w.name,
        }
    }
}

#[derive(Serialize)]
struct LabelDto {
    id: i64,
    name: String,
    builtin: bool,
}

impl From<Label> for LabelDto {
    fn from(l: Label) -> Self {
        LabelDto {
            id: l.id,
            name: l.name,
            builtin: l.builtin,
        }
    }
}

#[derive(Serialize)]
struct NodeDto {
    id: i64,
    title: String,
    hook: String,
    labels: Vec<LabelDto>,
    traits: Vec<String>,
    secrets: String,
    stub: bool,
    over_trait_nudge: bool,
}

impl From<Node> for NodeDto {
    fn from(n: Node) -> Self {
        NodeDto {
            id: n.id,
            title: n.title,
            hook: n.hook,
            labels: n.labels.into_iter().map(Into::into).collect(),
            traits: n.traits,
            secrets: n.secrets,
            stub: n.stub,
            over_trait_nudge: n.over_trait_nudge,
        }
    }
}

#[derive(Deserialize)]
struct NodeContentDto {
    title: String,
    hook: String,
    traits: Vec<String>,
    secrets: String,
}

impl From<NodeContentDto> for NodeContent {
    fn from(c: NodeContentDto) -> Self {
        NodeContent {
            title: c.title,
            hook: c.hook,
            traits: c.traits,
            secrets: c.secrets,
        }
    }
}

#[derive(Serialize)]
struct SearchHitDto {
    id: i64,
    title: String,
    hook: String,
    labels: Vec<LabelDto>,
}

impl From<SearchHit> for SearchHitDto {
    fn from(h: SearchHit) -> Self {
        SearchHitDto {
            id: h.id,
            title: h.title,
            hook: h.hook,
            labels: h.labels.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize)]
struct TextChangeDto {
    node: NodeDto,
    mention_edges: Vec<EdgeDto>,
    created: Vec<EdgeDto>,
    removed: Vec<i64>,
}

impl From<TextChange> for TextChangeDto {
    fn from(c: TextChange) -> Self {
        TextChangeDto {
            node: c.node.into(),
            mention_edges: c.mention_edges.into_iter().map(Into::into).collect(),
            created: c.created.into_iter().map(Into::into).collect(),
            removed: c.removed,
        }
    }
}

#[derive(Serialize)]
struct EdgeDto {
    id: i64,
    source: i64,
    target: i64,
    predicate: String,
    time_state: TimeState,
    certainty: Certainty,
    containment: bool,
}

impl From<Edge> for EdgeDto {
    fn from(e: Edge) -> Self {
        EdgeDto {
            id: e.id,
            source: e.source,
            target: e.target,
            predicate: e.predicate,
            time_state: e.time_state,
            certainty: e.certainty,
            containment: e.containment,
        }
    }
}

#[derive(Serialize)]
struct HookLengthDto {
    length: usize,
    limit: usize,
}

#[derive(Serialize)]
struct NodeEdgeDto {
    id: i64,
    source: i64,
    target: i64,
    predicate: String,
    time_state: TimeState,
    certainty: Certainty,
    containment: bool,
    direction: EdgeDirection,
    other_id: i64,
    other_title: String,
}

impl From<NodeEdge> for NodeEdgeDto {
    fn from(n: NodeEdge) -> Self {
        NodeEdgeDto {
            id: n.edge.id,
            source: n.edge.source,
            target: n.edge.target,
            predicate: n.edge.predicate,
            time_state: n.edge.time_state,
            certainty: n.edge.certainty,
            containment: n.edge.containment,
            direction: n.direction,
            other_id: n.other_id,
            other_title: n.other_title,
        }
    }
}

/// The hop range as the UI sends it: a number of hops, or the word "all".
#[derive(Deserialize)]
#[serde(untagged)]
enum HopsArg {
    Count(u32),
    Word(String),
}

impl HopsArg {
    fn into_limit(self) -> Result<world_engine::HopLimit, String> {
        match self {
            HopsArg::Count(n) => Ok(world_engine::HopLimit::Hops(n)),
            HopsArg::Word(w) if w.eq_ignore_ascii_case("all") => Ok(world_engine::HopLimit::All),
            HopsArg::Word(w) => Err(format!("Hops must be a number or \"all\", not \"{w}\".")),
        }
    }
}

/// How the range is echoed back: a number, or "all".
#[derive(Serialize)]
#[serde(untagged)]
enum HopsDto {
    Count(u32),
    Word(&'static str),
}

#[derive(Serialize)]
struct NeighbourNodeDto {
    node: NodeDto,
    hops: u32,
}

impl From<NeighbourNode> for NeighbourNodeDto {
    fn from(n: NeighbourNode) -> Self {
        NeighbourNodeDto {
            node: n.node.into(),
            hops: n.hops,
        }
    }
}

#[derive(Serialize)]
struct NeighbourhoodDto {
    focus_id: i64,
    hops: HopsDto,
    /// Nodes within range in all, the focus included.
    total: usize,
    /// Where this batch starts in the nearest-first order.
    offset: usize,
    /// Nodes in this batch (at most 500).
    returned: usize,
    /// True when more Nodes follow; ask again with offset + returned.
    truncated: bool,
    nodes: Vec<NeighbourNodeDto>,
    edges: Vec<EdgeDto>,
}

impl From<Neighbourhood> for NeighbourhoodDto {
    fn from(h: Neighbourhood) -> Self {
        let hops = match h.hops {
            world_engine::HopLimit::Hops(n) => HopsDto::Count(n),
            world_engine::HopLimit::All => HopsDto::Word("all"),
        };
        NeighbourhoodDto {
            focus_id: h.focus_id,
            hops,
            total: h.total,
            offset: h.offset,
            returned: h.returned,
            truncated: h.truncated,
            nodes: h.nodes.into_iter().map(Into::into).collect(),
            edges: h.edges.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize)]
struct TreeNodeDto {
    node: NodeDto,
    depth: u32,
    tier: Option<TierRefDto>,
    inferred: bool,
    parent_id: Option<i64>,
    mismatch: bool,
    /// Every containment child of this Node in the World, oldest Edge first.
    child_ids: Vec<i64>,
}

impl From<TreeNode> for TreeNodeDto {
    fn from(n: TreeNode) -> Self {
        TreeNodeDto {
            node: n.node.into(),
            depth: n.depth,
            tier: n.tier.map(Into::into),
            inferred: n.inferred,
            parent_id: n.parent_id,
            mismatch: n.mismatch,
            child_ids: n.child_ids,
        }
    }
}

#[derive(Serialize)]
struct TreeViewDto {
    focus_id: Option<i64>,
    levels: HopsDto,
    /// Nodes the levels reach in all, before the cap.
    total: usize,
    offset: usize,
    returned: usize,
    truncated: bool,
    /// Nodes in no containment relationship, over the whole World.
    unplaced_count: usize,
    nodes: Vec<TreeNodeDto>,
    edges: Vec<EdgeDto>,
}

impl From<TreeView> for TreeViewDto {
    fn from(v: TreeView) -> Self {
        let levels = match v.levels {
            world_engine::HopLimit::Hops(n) => HopsDto::Count(n),
            world_engine::HopLimit::All => HopsDto::Word("all"),
        };
        TreeViewDto {
            focus_id: v.focus_id,
            levels,
            total: v.total,
            offset: v.offset,
            returned: v.returned,
            truncated: v.truncated,
            unplaced_count: v.unplaced_count,
            nodes: v.nodes.into_iter().map(Into::into).collect(),
            edges: v.edges.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize)]
struct NodePageDto {
    total: usize,
    offset: usize,
    returned: usize,
    truncated: bool,
    nodes: Vec<NodeDto>,
}

impl From<NodePage> for NodePageDto {
    fn from(p: NodePage) -> Self {
        NodePageDto {
            total: p.total,
            offset: p.offset,
            returned: p.returned,
            truncated: p.truncated,
            nodes: p.nodes.into_iter().map(Into::into).collect(),
        }
    }
}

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

fn log_close_checkpoint(outcome: world_engine::CheckpointOutcome) {
    if let world_engine::CheckpointOutcome::Failed(reason) = outcome {
        eprintln!("Checkpoint at close failed: {reason}");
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
        Err(_) => eprintln!(
            "Checkpoint at close did not finish within {} seconds; closing anyway.",
            CHECKPOINT_WAIT.as_secs()
        ),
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
fn create_world(app: AppHandle, name: String) -> Result<WorldInfoDto, String> {
    let path = world_engine::default_world_path(&data_dir(&app)?, &name).map_err(to_message)?;
    let info = world_engine::create_world(&path, &name).map_err(to_message)?;
    world_engine::checkpoint_on_open(&path);
    remember(&app, &info)?;
    let dto: WorldInfoDto = info.into();
    set_open_world(&app, &dto.path);
    lore::world_opened(&app, &dto.path);
    Ok(dto)
}

#[tauri::command]
fn open_world(app: AppHandle, path: String) -> Result<WorldInfoDto, String> {
    let info = world_engine::open_world(Path::new(&path)).map_err(to_message)?;
    // Checkpoints are invisible: a changed World is protected on open; a failure never blocks opening.
    world_engine::checkpoint_on_open(Path::new(&path));
    remember(&app, &info)?;
    let dto: WorldInfoDto = info.into();
    set_open_world(&app, &dto.path);
    lore::world_opened(&app, &dto.path);
    Ok(dto)
}

#[tauri::command]
fn recent_worlds(app: AppHandle) -> Result<Vec<RecentWorldDto>, String> {
    let list = world_engine::recent_worlds(&recent_list_file(&app)?).map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn list_nodes(world_path: String) -> Result<Vec<NodeDto>, String> {
    let list = world_engine::list_nodes(Path::new(&world_path)).map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn create_node(world_path: String, title: String) -> Result<NodeDto, String> {
    let node = world_engine::create_node(Path::new(&world_path), &title).map_err(to_message)?;
    Ok(node.into())
}

#[tauri::command]
fn update_node(
    world_path: String,
    id: i64,
    content: NodeContentDto,
    group: Option<String>,
) -> Result<NodeDto, String> {
    let node =
        world_engine::update_node(Path::new(&world_path), id, content.into(), group.as_deref())
            .map_err(to_message)?;
    Ok(node.into())
}

#[tauri::command]
fn set_node_text(
    world_path: String,
    id: i64,
    field: TextField,
    text: String,
    group: Option<String>,
) -> Result<TextChangeDto, String> {
    let change =
        world_engine::set_node_text(Path::new(&world_path), id, field, &text, group.as_deref())
            .map_err(to_message)?;
    Ok(change.into())
}

#[tauri::command]
fn list_stubs(world_path: String) -> Result<Vec<NodeDto>, String> {
    let list = world_engine::list_stubs(Path::new(&world_path)).map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn list_labels(world_path: String) -> Result<Vec<LabelDto>, String> {
    let list = world_engine::list_labels(Path::new(&world_path)).map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn create_label(world_path: String, name: String) -> Result<LabelDto, String> {
    let label = world_engine::create_label(Path::new(&world_path), &name).map_err(to_message)?;
    Ok(label.into())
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
fn rename_label(world_path: String, id: i64, name: String) -> Result<LabelDto, String> {
    let label =
        world_engine::rename_label(Path::new(&world_path), id, &name).map_err(to_message)?;
    Ok(label.into())
}

#[tauri::command]
fn set_node_labels(world_path: String, id: i64, label_ids: Vec<i64>) -> Result<NodeDto, String> {
    let node = world_engine::set_node_labels(Path::new(&world_path), id, &label_ids)
        .map_err(to_message)?;
    Ok(node.into())
}

#[tauri::command]
fn list_nodes_with_label(world_path: String, label_id: i64) -> Result<Vec<NodeDto>, String> {
    let list = world_engine::list_nodes_with_label(Path::new(&world_path), label_id)
        .map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[derive(Serialize)]
struct ChildNodeDto {
    node: NodeDto,
    edge: EdgeDto,
}

/// Tab child creation: the Node and its Edge are saved in one engine transaction.
#[tauri::command]
fn create_child_node(
    world_path: String,
    parent_id: i64,
    title: String,
    predicate: String,
    containment: bool,
) -> Result<ChildNodeDto, String> {
    let child = world_engine::create_child_node(
        Path::new(&world_path),
        parent_id,
        &title,
        &predicate,
        containment,
    )
    .map_err(to_message)?;
    Ok(ChildNodeDto {
        node: child.node.into(),
        edge: child.edge.into(),
    })
}

#[tauri::command]
fn create_edge(
    world_path: String,
    source: i64,
    target: i64,
    predicate: String,
    containment: bool,
) -> Result<EdgeDto, String> {
    let edge = world_engine::create_edge(
        Path::new(&world_path),
        source,
        target,
        &predicate,
        containment,
    )
    .map_err(to_message)?;
    Ok(edge.into())
}

#[tauri::command]
fn rename_edge(world_path: String, id: i64, predicate: String) -> Result<EdgeDto, String> {
    let edge =
        world_engine::rename_edge(Path::new(&world_path), id, &predicate).map_err(to_message)?;
    Ok(edge.into())
}

#[tauri::command]
fn set_edge_containment(world_path: String, id: i64, containment: bool) -> Result<EdgeDto, String> {
    let edge = world_engine::set_edge_containment(Path::new(&world_path), id, containment)
        .map_err(to_message)?;
    Ok(edge.into())
}

#[tauri::command]
fn reverse_edge(world_path: String, id: i64) -> Result<EdgeDto, String> {
    let edge = world_engine::reverse_edge(Path::new(&world_path), id).map_err(to_message)?;
    Ok(edge.into())
}

#[tauri::command]
fn delete_edge(world_path: String, id: i64) -> Result<(), String> {
    world_engine::delete_edge(Path::new(&world_path), id).map_err(to_message)
}

#[tauri::command]
fn node_edges(world_path: String, node_id: i64) -> Result<Vec<NodeEdgeDto>, String> {
    let list = world_engine::edges_of_node(Path::new(&world_path), node_id).map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn neighbourhood(
    world_path: String,
    focus_id: i64,
    hops: HopsArg,
    offset: Option<usize>,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
) -> Result<NeighbourhoodDto, String> {
    let range = hops.into_limit()?;
    let hood = world_engine::neighbourhood_page(
        Path::new(&world_path),
        focus_id,
        range,
        offset.unwrap_or(0),
        edge_filter(include_past, include_rumors),
    )
    .map_err(to_message)?;
    Ok(hood.into())
}

/// The tree under a focus (or the forest's top levels when focus_id is absent), one batch at a time.
#[tauri::command]
fn tree_view(
    world_path: String,
    focus_id: Option<i64>,
    levels: HopsArg,
    offset: Option<usize>,
    include_other_links: Option<bool>,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
) -> Result<TreeViewDto, String> {
    let range = levels.into_limit()?;
    let view = world_engine::tree_view(
        Path::new(&world_path),
        focus_id,
        range,
        offset.unwrap_or(0),
        include_other_links.unwrap_or(false),
        edge_filter(include_past, include_rumors),
    )
    .map_err(to_message)?;
    Ok(view.into())
}

/// The Nodes in no containment relationship, one page at a time.
#[tauri::command]
fn list_unplaced(
    world_path: String,
    offset: Option<usize>,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
) -> Result<NodePageDto, String> {
    let page = world_engine::list_unplaced(
        Path::new(&world_path),
        offset.unwrap_or(0),
        edge_filter(include_past, include_rumors),
    )
    .map_err(to_message)?;
    Ok(page.into())
}

/// The query filter from the optional UI flags. Absent flags take the engine default: past Edges
/// hidden, rumored Edges shown.
fn edge_filter(
    include_past: Option<bool>,
    include_rumors: Option<bool>,
) -> world_engine::EdgeFilter {
    let default = world_engine::EdgeFilter::default();
    world_engine::EdgeFilter {
        include_past: include_past.unwrap_or(default.include_past),
        include_rumors: include_rumors.unwrap_or(default.include_rumors),
    }
}

fn time_state_arg(state: &str) -> Result<world_engine::TimeState, String> {
    match state {
        "current" => Ok(world_engine::TimeState::Current),
        "past" => Ok(world_engine::TimeState::Past),
        other => Err(format!("Unknown Time State {other}: use current or past.")),
    }
}

fn certainty_arg(state: &str) -> Result<world_engine::Certainty, String> {
    match state {
        "canon" => Ok(world_engine::Certainty::Canon),
        "rumor" => Ok(world_engine::Certainty::Rumor),
        other => Err(format!("Unknown Certainty {other}: use canon or rumor.")),
    }
}

#[tauri::command]
fn set_edge_time_state(world_path: String, id: i64, state: String) -> Result<EdgeDto, String> {
    let edge =
        world_engine::set_edge_time_state(Path::new(&world_path), id, time_state_arg(&state)?)
            .map_err(to_message)?;
    Ok(edge.into())
}

#[tauri::command]
fn set_edge_certainty(world_path: String, id: i64, state: String) -> Result<EdgeDto, String> {
    let edge = world_engine::set_edge_certainty(Path::new(&world_path), id, certainty_arg(&state)?)
        .map_err(to_message)?;
    Ok(edge.into())
}

#[tauri::command]
fn set_edges_time_state(
    world_path: String,
    ids: Vec<i64>,
    state: String,
) -> Result<Vec<EdgeDto>, String> {
    let edges =
        world_engine::set_edges_time_state(Path::new(&world_path), &ids, time_state_arg(&state)?)
            .map_err(to_message)?;
    Ok(edges.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn set_edges_certainty(
    world_path: String,
    ids: Vec<i64>,
    state: String,
) -> Result<Vec<EdgeDto>, String> {
    let edges =
        world_engine::set_edges_certainty(Path::new(&world_path), &ids, certainty_arg(&state)?)
            .map_err(to_message)?;
    Ok(edges.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn search_nodes(
    world_path: String,
    query: String,
    label_id: Option<i64>,
) -> Result<Vec<SearchHitDto>, String> {
    let hits =
        world_engine::search_nodes(Path::new(&world_path), &query, label_id).map_err(to_message)?;
    Ok(hits.into_iter().map(Into::into).collect())
}

/// The visible length of a hook being typed, and the limit the engine enforces.
#[tauri::command]
fn hook_length(text: String) -> HookLengthDto {
    HookLengthDto {
        length: world_engine::visible_hook_length(&text),
        limit: world_engine::HOOK_LIMIT,
    }
}

#[tauri::command]
fn node_deletion_impact(world_path: String, id: i64) -> Result<usize, String> {
    world_engine::node_deletion_impact(Path::new(&world_path), id).map_err(to_message)
}

#[tauri::command]
fn delete_node(world_path: String, id: i64) -> Result<usize, String> {
    world_engine::delete_node(Path::new(&world_path), id).map_err(to_message)
}

#[derive(Serialize)]
struct TierDto {
    id: i64,
    name: String,
    position: u8,
    colour_slot: u8,
    labels: Vec<LabelDto>,
}

impl From<Tier> for TierDto {
    fn from(t: Tier) -> Self {
        TierDto {
            id: t.id,
            name: t.name,
            position: t.position,
            colour_slot: t.colour_slot,
            labels: t.labels.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Serialize)]
struct TierRefDto {
    id: i64,
    name: String,
    position: u8,
    colour_slot: u8,
}

impl From<TierRef> for TierRefDto {
    fn from(t: TierRef) -> Self {
        TierRefDto {
            id: t.id,
            name: t.name,
            position: t.position,
            colour_slot: t.colour_slot,
        }
    }
}

#[derive(Serialize)]
struct NodeTierDto {
    node_id: i64,
    tier: Option<TierRefDto>,
    inferred: bool,
    container_id: Option<i64>,
    mismatch: bool,
}

impl From<NodeTier> for NodeTierDto {
    fn from(n: NodeTier) -> Self {
        NodeTierDto {
            node_id: n.node_id,
            tier: n.tier.map(Into::into),
            inferred: n.inferred,
            container_id: n.container_id,
            mismatch: n.mismatch,
        }
    }
}

#[tauri::command]
fn list_tiers(world_path: String) -> Result<Vec<TierDto>, String> {
    let list = world_engine::list_tiers(Path::new(&world_path)).map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn assign_label_to_tier(
    world_path: String,
    label_id: i64,
    tier_id: i64,
) -> Result<Vec<TierDto>, String> {
    let list = world_engine::assign_label_to_tier(Path::new(&world_path), label_id, tier_id)
        .map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn unassign_label_from_tier(world_path: String, label_id: i64) -> Result<Vec<TierDto>, String> {
    let list = world_engine::unassign_label_from_tier(Path::new(&world_path), label_id)
        .map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
fn resolve_tiers(
    world_path: String,
    include_past: Option<bool>,
    include_rumors: Option<bool>,
) -> Result<Vec<NodeTierDto>, String> {
    let list = world_engine::resolve_tiers(
        Path::new(&world_path),
        edge_filter(include_past, include_rumors),
    )
    .map_err(to_message)?;
    Ok(list.into_iter().map(Into::into).collect())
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
) -> Result<WorldInfoDto, String> {
    let info =
        world_engine::restore_checkpoint(Path::new(&world_path), &id, chats).map_err(to_message)?;
    lore::world_opened(&app, &world_path);
    Ok(info.into())
}

#[derive(Serialize)]
struct HistoricalEventDto {
    node: NodeDto,
    edges: Vec<EdgeDto>,
}

impl From<world_engine::HistoricalEvent> for HistoricalEventDto {
    fn from(e: world_engine::HistoricalEvent) -> Self {
        HistoricalEventDto {
            node: e.node.into(),
            edges: e.edges.into_iter().map(Into::into).collect(),
        }
    }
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
) -> Result<HistoricalEventDto, String> {
    let event = world_engine::create_historical_event(
        Path::new(&world_path),
        session_node_id,
        title.as_deref(),
    )
    .map_err(to_message)?;
    Ok(event.into())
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
            onboarding::onboarding_modes,
            onboarding::onboarding_turn,
            onboarding::onboarding_redo,
            onboarding::accept_node_proposal,
            onboarding::onboarding_created_nodes,
            onboarding::onboarding_summary,
            onboarding::save_onboarding_summary,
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
            update_node,
            list_labels,
            create_label,
            rename_label,
            delete_label,
            set_node_labels,
            list_nodes_with_label,
            create_edge,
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
            tree_view,
            list_unplaced,
            search_nodes,
            node_deletion_impact,
            hook_length,
            delete_node,
            set_node_text,
            list_stubs,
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
