//! Terminals on a phone are only there on macOS so far. The same names as in
//! `remote`, doing nothing; the page with the settings is not shown.

use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::agent::AgentLaunch;

const UNSUPPORTED: &str = "Not supported on this system";

pub fn start(_app: &AppHandle) {}
pub fn watch_questions(_id: u32, _file: PathBuf) {}
pub fn opened(_id: u32, _cols: u16, _rows: u16, _agent: Option<&AgentLaunch>, _dir: Option<&Path>) {}
pub fn output(_id: u32, _data: &[u8]) {}
pub fn input(_id: u32) {}
pub fn resized(_id: u32, _cols: u16, _rows: u16) {}
/// Taken as it comes, and left.
pub type Place = serde_json::Value;
pub fn renamed(_id: u32, _name: String, _project: String, _place: Place) {}
pub fn closed(_id: u32) {}
pub fn shown(_path: &Path) {}

#[tauri::command]
pub async fn remote_status() -> Option<()> {
    None
}

#[tauri::command]
pub async fn remote_configure() -> Result<(), String> {
    Err(UNSUPPORTED.into())
}

#[tauri::command]
pub async fn remote_pair() -> Result<Vec<String>, String> {
    Err(UNSUPPORTED.into())
}

#[tauri::command]
pub async fn remote_cancel_pairing() {}

#[tauri::command]
pub async fn remote_answer() -> Result<(), String> {
    Err(UNSUPPORTED.into())
}

#[tauri::command]
pub async fn remote_revoke() -> Result<(), String> {
    Err(UNSUPPORTED.into())
}

#[tauri::command]
pub async fn remote_unfit() {}

#[tauri::command]
pub async fn remote_allow_typing() -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
pub fn answered(_id: u32, _data: &[u8]) {}

#[tauri::command]
pub async fn remote_account() -> Option<()> {
    None
}

#[tauri::command]
pub async fn remote_login() -> Result<String, String> {
    Err(UNSUPPORTED.into())
}

#[tauri::command]
pub async fn remote_logout() -> Result<(), String> {
    Err(UNSUPPORTED.into())
}
