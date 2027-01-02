//! Links need the keychain, so there are none here.

use tauri::AppHandle;

const NOT_HERE: &str = "notLinked";

#[tauri::command]
pub async fn links(_app: AppHandle) -> Vec<()> {
    Vec::new()
}

#[tauri::command]
pub async fn links_check(_app: AppHandle) {}

#[tauri::command]
pub async fn link_start(_app: AppHandle) -> Result<String, String> {
    Err(NOT_HERE.into())
}

#[tauri::command]
pub async fn link_poll(_app: AppHandle) -> Result<String, String> {
    Err(NOT_HERE.into())
}

#[tauri::command]
pub async fn link_remove(_app: AppHandle) -> Result<bool, String> {
    Err(NOT_HERE.into())
}

#[tauri::command]
pub async fn library_sites(_app: AppHandle) -> Result<(), String> {
    Err(NOT_HERE.into())
}

#[tauri::command]
pub async fn library_files(_app: AppHandle) -> Result<(), String> {
    Err(NOT_HERE.into())
}
