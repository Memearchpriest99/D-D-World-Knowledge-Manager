#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use world_engine::{Node, NodeContent, RecentWorld, WorldInfo};

/// Tauri layer: converts types and errors. Rules live in the World Engine.

#[derive(Serialize)]
struct WorldInfoDto {
    path: String,
    name: String,
    schema_version: u32,
}

impl From<WorldInfo> for WorldInfoDto {
    fn from(info: WorldInfo) -> Self {
        WorldInfoDto {
            path: info.path.to_string_lossy().into_owned(),
            name: info.name,
            schema_version: info.schema_version,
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
struct NodeDto {
    id: i64,
    title: String,
    hook: String,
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

fn to_message<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(to_message)
}

fn recent_list_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_dir(app)?.join("recent-worlds.json"))
}

fn remember(app: &AppHandle, info: &WorldInfo) -> Result<(), String> {
    world_engine::record_recent_world(&recent_list_file(app)?, info).map_err(to_message)
}

#[tauri::command]
fn create_world(app: AppHandle, name: String) -> Result<WorldInfoDto, String> {
    let path = world_engine::default_world_path(&data_dir(&app)?, &name).map_err(to_message)?;
    let info = world_engine::create_world(&path, &name).map_err(to_message)?;
    remember(&app, &info)?;
    Ok(info.into())
}

#[tauri::command]
fn open_world(app: AppHandle, path: String) -> Result<WorldInfoDto, String> {
    let info = world_engine::open_world(Path::new(&path)).map_err(to_message)?;
    remember(&app, &info)?;
    Ok(info.into())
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
fn update_node(world_path: String, id: i64, content: NodeContentDto) -> Result<NodeDto, String> {
    let node = world_engine::update_node(Path::new(&world_path), id, content.into()).map_err(to_message)?;
    Ok(node.into())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            create_world,
            open_world,
            recent_worlds,
            list_nodes,
            create_node,
            update_node
        ])
        .run(tauri::generate_context!())
        .expect("error while running DM World Knowledge Graph");
}
