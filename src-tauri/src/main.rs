#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use world_engine::{RecentWorld, WorldInfo};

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

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![create_world, open_world, recent_worlds])
        .run(tauri::generate_context!())
        .expect("error while running DM World Knowledge Graph");
}
