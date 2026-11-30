#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;

use serde::Serialize;

#[derive(Serialize)]
struct WorldInfoDto {
    schema_version: u32,
}

/// Tauri command: the UI calls this by name. Logic lives in the World Engine.
#[tauri::command]
fn init_world(path: String) -> Result<WorldInfoDto, String> {
    world_engine::init_world(Path::new(&path))
        .map(|info| WorldInfoDto {
            schema_version: info.schema_version,
        })
        .map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![init_world])
        .run(tauri::generate_context!())
        .expect("error while running DM World Knowledge Graph");
}
