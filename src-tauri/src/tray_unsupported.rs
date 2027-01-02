//! The icon in the menu bar is only there on macOS. The same names as in `tray`, doing nothing.

#[tauri::command]
pub async fn tray_tell() {}

#[tauri::command]
pub async fn tray_leave() {}
