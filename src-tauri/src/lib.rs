mod discovery;
mod handoff;
mod models;
mod transcripts;

use models::{HandoffRequest, HandoffResult, LaunchResult, ScanResult};
use std::path::{Path, PathBuf};
use tauri::Manager;

fn handoff_root(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|path| path.join("handoffs"))
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn scan_sessions() -> Result<ScanResult, String> {
    tauri::async_runtime::spawn_blocking(discovery::scan_all)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn create_handoff(
    app: tauri::AppHandle,
    request: HandoffRequest,
) -> Result<HandoffResult, String> {
    let root = handoff_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || handoff::create(request, &root))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn launch_handoff(
    app: tauri::AppHandle,
    launcher_path: String,
) -> Result<LaunchResult, String> {
    let root = handoff_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        handoff::launch(Path::new(&launcher_path), &root).map(|_| LaunchResult {
            opened: true,
            message: "目标 Agent 已在终端中打开".to_string(),
        })
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn reveal_handoff(app: tauri::AppHandle, markdown_path: String) -> Result<(), String> {
    let root = handoff_root(&app)?;
    tauri::async_runtime::spawn_blocking(move || handoff::reveal(Path::new(&markdown_path), &root))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            scan_sessions,
            create_handoff,
            launch_handoff,
            reveal_handoff
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
