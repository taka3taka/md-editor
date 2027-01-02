//! # File Association Module
//!
//! This module handles file association functionality, allowing the application to open files
//! when they are double-clicked in the file system.
//!
//! ## Features
//! - **macOS File Association**: Handle `RunEvent::Opened` events from the macOS system
//! - **File Type Validation**: Only process `.md` and `.txt` files
//! - **Frontend State Management**: Track whether the frontend is ready to receive events
//! - **Event Buffering**: Buffer file open events when frontend is not ready
//! - **URL Processing**: Convert file URLs to file paths for processing
//!
//! ## Event Flow
//! 1. User double-clicks a `.md` or `.txt` file
//! 2. macOS sends `RunEvent::Opened` with file URLs
//! 3. URLs are converted to file paths
//! 4. If frontend is ready, emit `open-file` event immediately
//! 5. If frontend is not ready, buffer the file path for later retrieval
//!
//! ## Platform Support
//! Currently supports macOS file association. Other platforms can be added by implementing
//! similar event handling logic.

use std::path::Path;
use std::sync::Mutex;
use tauri::Emitter;

use crate::types::{OpenFileEvent, PENDING_FILE_PATHS, FRONTEND_READY};

// Check if frontend is ready
pub fn is_frontend_ready() -> bool {
    let ready = FRONTEND_READY.get_or_init(|| Mutex::new(false));
    if let Ok(is_ready) = ready.lock() {
        *is_ready
    } else {
        false
    }
}

// Get buffered file paths (for frontend to retrieve after initialization)
pub fn get_pending_file_paths() -> Vec<OpenFileEvent> {
    let pending_paths = PENDING_FILE_PATHS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut paths) = pending_paths.lock() {
        let result = paths.clone();
        paths.clear(); // Clear buffer after retrieving
        println!("Retrieved {} pending file paths: {:?}", result.len(), result);
        result
    } else {
        println!("Failed to lock pending file paths");
        Vec::new()
    }
}

// Set frontend ready state
pub fn set_frontend_ready() {
    let ready = FRONTEND_READY.get_or_init(|| Mutex::new(false));
    if let Ok(mut is_ready) = ready.lock() {
        *is_ready = true;
        println!("Frontend is now ready");
    }
}

/// Opens the file named after this flag in the preview, for scripts:
/// `MD-E --mde-show <file>`
pub const SHOW_FLAG: &str = "--mde-show";

/// The files on a command line, and whether each one is to be shown.
pub(crate) fn files_in_args(args: &[String]) -> Vec<OpenFileEvent> {
    let mut show = false;
    let mut files = Vec::new();
    for arg in args.iter().skip(1) {
        if arg == SHOW_FLAG {
            show = true;
        } else if !arg.starts_with('-') {
            files.push(OpenFileEvent { file_path: arg.clone(), show });
        }
    }
    files
}

// Handle file open events (cross-platform)
pub fn handle_open_file_event(app_handle: &tauri::AppHandle, event: OpenFileEvent) {
    let path = Path::new(&event.file_path);
    let supported = path.extension().is_some_and(crate::commands::is_openable_extension);
    if !path.is_file() || !supported {
        println!("Not a file this app opens: {}", event.file_path);
        return;
    }
    if event.show {
        crate::remote::shown(path);
    }
    if is_frontend_ready() {
        match app_handle.emit("open-file", event.clone()) {
            Ok(_) => return,
            Err(e) => println!("Failed to emit open-file event: {}", e),
        }
    }
    // Keep it for when the frontend is ready
    let pending_paths = PENDING_FILE_PATHS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut paths) = pending_paths.lock() {
        paths.push(event);
    }
}

// Handle RunEvent::Opened for macOS
#[cfg(target_os = "macos")]
pub fn handle_run_event_opened(app_handle: &tauri::AppHandle, urls: Vec<url::Url>) {
    println!("RunEvent::Opened received with {} URLs", urls.len());
    for url in urls {
        println!("Processing URL: {}", url);
        if let Ok(path_buf) = url.to_file_path() {
            let file_path = path_buf.to_string_lossy().to_string();
            println!("Converted to file path: {}", file_path);
            handle_open_file_event(app_handle, OpenFileEvent { file_path, show: false });
        } else {
            println!("Failed to convert URL to file path: {}", url);
        }
    }
}