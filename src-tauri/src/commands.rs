//! # Commands Module
//!
//! This module defines all Tauri commands that can be called from the frontend.
//!
//! ## Command Categories
//!
//! ### Variable Management
//! - `set_global_variable`: Set a global variable for Markdown processing
//! - `get_global_variables`: Retrieve all global variables
//! - `load_variables_from_yaml`: Import variables from YAML content
//! - `export_variables_to_yaml`: Export current variables to YAML format
//!
//! ### Markdown Processing
//! - `process_markdown`: Process Markdown content with variable substitution
//! - `get_expanded_markdown`: Get expanded Markdown with variables resolved
//!
//! ### File Operations
//! - `read_file`: Read file content with validation (10MB limit, .md/.txt only)
//! - `save_file`: Save content to file with validation
//! - `get_file_hash`: Calculate file hash for change detection
//!
//! ### File Association
//! - `get_pending_file_paths_command`: Retrieve buffered file paths from file association
//! - `set_frontend_ready_command`: Notify that frontend is ready to receive events
//!
//! ### Utility
//! - `log_from_frontend`: Log messages from frontend to Rust console
//! - `list_system_fonts`: List installed font families for the font settings dropdowns
//!
//! ## Error Handling
//! All commands return `Result<T, String>` for proper error handling and user feedback.

use std::collections::HashMap;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use tauri::{Emitter, Manager};

use crate::variable_processor::VARIABLE_PROCESSOR;
use crate::file_operations::calculate_file_hash;
use crate::file_association::{get_pending_file_paths, set_frontend_ready};
use crate::types::{FileHashInfo, FontFamilyInfo};

// Tauri command: Set global variable
#[tauri::command]
pub fn set_global_variable(name: String, value: String) -> Result<(), String> {
    VARIABLE_PROCESSOR.set_global_variable(name, value);
    Ok(())
}

// Tauri command: Get global variables
#[tauri::command]
pub fn get_global_variables() -> Result<HashMap<String, String>, String> {
    Ok(VARIABLE_PROCESSOR.get_all_global_variables())
}

// Tauri command: Load variables from YAML
#[tauri::command]
pub fn load_variables_from_yaml(yaml_content: String) -> Result<(), String> {
    VARIABLE_PROCESSOR
        .load_variables_from_yaml(&yaml_content)
        .map_err(|e| e.to_string())
}

// Tauri command: Export variables to YAML format
#[tauri::command]
pub fn export_variables_to_yaml() -> Result<String, String> {
    VARIABLE_PROCESSOR
        .export_variables_to_yaml()
        .map_err(|e| e.to_string())
}

// Shared implementation for `process_markdown` and `get_expanded_markdown`.
// Both commands expand variables identically; they remain separate IPC entry
// points because the frontend calls them in different contexts (live preview
// vs. "save with variables applied"). `command_name` is only used in the
// panic error/log messages.
//
// Wrapped in catch_unwind because this is invoked on every keystroke in the
// editor — a panic here previously killed the whole Tauri main process. We
// would rather surface the panic as a command error and keep the editor alive
// than have the app exit in the middle of someone's edit.
fn expand_markdown_guarded(
    command_name: &str,
    content: String,
    global_variables: HashMap<String, String>,
) -> Result<String, String> {
    catch_unwind(AssertUnwindSafe(|| {
        for (name, value) in global_variables {
            VARIABLE_PROCESSOR.set_global_variable(name, value);
        }
        VARIABLE_PROCESSOR.process_variables(&content)
    }))
    .map_err(|panic_payload| {
        let msg = panic_message(&panic_payload);
        eprintln!("[{}] panic caught: {}", command_name, msg);
        format!("{} panicked: {}", command_name, msg)
    })
}

// Tauri command: Process Markdown (variable expansion)
#[tauri::command]
pub fn process_markdown(
    content: String,
    global_variables: HashMap<String, String>,
) -> Result<String, String> {
    expand_markdown_guarded("process_markdown", content, global_variables)
}

// Tauri command: Get expanded Markdown content
#[tauri::command]
pub fn get_expanded_markdown(
    content: String,
    global_variables: HashMap<String, String>,
) -> Result<String, String> {
    expand_markdown_guarded("get_expanded_markdown", content, global_variables)
}

// Extract a printable message from a panic payload. Panics carry their payload
// as `Box<dyn Any + Send>`; the standard library only formats &str and String
// variants, so we mirror that and fall back to a placeholder.
fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}

/// Extensions the app reads and saves as text documents. Windows shell script
/// types (bat, cmd, ps1, vbs) are deliberately left out so a compromised
/// webview cannot drop something that runs on double-click.
/// Keep in sync with src/utils/fileTypes.ts.
pub(crate) const TEXT_EXTENSIONS: &[&str] = &[
    "md", "markdown", "txt", "html", "htm", "css", "scss", "less", "js", "mjs", "cjs", "jsx",
    "ts", "tsx", "json", "jsonl", "yaml", "yml", "toml", "ini", "cfg", "conf", "properties",
    "xml", "svg", "csv", "tsv", "log", "py", "rs", "go", "java", "kt", "swift", "c", "h", "cpp",
    "hpp", "cs", "rb", "php", "sql",
];

/// Images are only shown, never read as text or saved.
pub(crate) const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico"];

pub(crate) fn is_image_extension(ext: &std::ffi::OsStr) -> bool {
    IMAGE_EXTENSIONS.contains(&ext.to_string_lossy().to_lowercase().as_str())
}

pub(crate) fn is_openable_extension(ext: &std::ffi::OsStr) -> bool {
    is_text_extension(ext) || is_image_extension(ext)
}

pub(crate) fn is_text_extension(ext: &std::ffi::OsStr) -> bool {
    let ext = ext.to_string_lossy().to_lowercase();
    TEXT_EXTENSIONS.contains(&ext.as_str())
}

/// Also combined, as in `.env.production.local`.
const ENV_NAMES: &[&str] = &[
    "local", "development", "dev", "production", "prod", "staging", "test", "example", "sample",
    "template", "defaults",
];

/// `.env`, `.env.local` and `server.env`. Not among the extensions above, so
/// that the search does not show the keys in them. What follows `.env.` is
/// checked, as `.env.bat` would run.
pub(crate) fn is_env_file(path: &Path) -> bool {
    let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let is_known = |part: &str| ENV_NAMES.contains(&part);
    name.ends_with(".env") || name.strip_prefix(".env.").is_some_and(|rest| rest.split('.').all(is_known))
}

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// Decode Shift_JIS (CP932) bytes, but only when the text survives being
/// encoded again, so that saving can never change a character. The bytes may
/// differ: CP932 has two codes for characters such as "髙", and saving uses
/// the one Windows writes. NUL bytes mean a binary file, not text.
fn decode_shift_jis(bytes: &[u8]) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    let text = encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(bytes)?;
    let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(&text);
    let again = encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(&encoded);
    (!had_errors && again.as_deref() == Some(&*text)).then(|| text.into_owned())
}

/// Lets the window load this one image, wherever it is.
#[tauri::command]
pub fn allow_image(app_handle: tauri::AppHandle, path: String) -> Result<(), String> {
    let file = Path::new(&path);
    if !file.extension().is_some_and(is_image_extension) {
        return Err("Unsupported file type".to_string());
    }
    if !file.is_file() {
        return Err("File not found".to_string());
    }
    app_handle.asset_protocol_scope().allow_file(file).map_err(|e| e.to_string())
}

// Tauri command: Read file
#[tauri::command]
pub async fn read_file(path: String) -> Result<String, String> {
    // File extension check
    if let Some(ext) = Path::new(&path).extension() {
        if !is_text_extension(ext) && !is_env_file(Path::new(&path)) {
            return Err("Unsupported file type".to_string());
        }
    }

    read_text(Path::new(&path))
}

/// UTF-8 first, then Shift_JIS. Anything else is refused rather than decoded
/// lossily, because saving it back would destroy the original.
pub(crate) fn read_text(path: &Path) -> Result<String, String> {
    decode_text(read_bytes(path)?)
}

/// Not more than 10MB.
pub(crate) fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    const MAX: u64 = 10 * 1024 * 1024;
    let metadata = fs::metadata(path).map_err(|_| "File not found".to_string())?;
    // Reading a pipe or a device, also through a link, might never end
    if !metadata.is_file() {
        return Err("Failed to read file".to_string());
    }
    // It can have grown since its size was read
    let mut bytes = Vec::new();
    let read = |bytes: &mut Vec<u8>| std::io::Read::read_to_end(&mut std::io::Read::take(fs::File::open(path)?, MAX + 1), bytes);
    if metadata.len() <= MAX {
        read(&mut bytes).map_err(|_| "Failed to read file".to_string())?;
    }
    if metadata.len() > MAX || bytes.len() as u64 > MAX {
        return Err("File too large (max 10MB)".to_string());
    }
    Ok(bytes)
}

pub(crate) fn decode_text(bytes: Vec<u8>) -> Result<String, String> {
    match String::from_utf8(bytes) {
        Ok(content) => Ok(content
            .strip_prefix('\u{feff}')
            .map(str::to_string)
            .unwrap_or(content)),
        Err(e) => decode_shift_jis(e.as_bytes()).ok_or_else(|| {
            "Failed to read file: only UTF-8 or Shift_JIS text is supported".to_string()
        }),
    }
}

fn check_saved_name(path_ref: &Path) -> Result<(), String> {
    if is_env_file(path_ref) {
        return Ok(());
    }
    // File extension check. Files with an extension must be .md/.txt.
    // Extension-less files are a legitimate case — the folder tree's
    // "all files" mode opens them via `read_file` (which deliberately allows
    // a missing extension, see R-CMD-07), and Ctrl+S on such a tab calls this
    // command — so they stay writable. Hidden dotfiles are the exception:
    // `Path::extension()` returns None for names like ".bashrc", which
    // previously bypassed the allowlist and let IPC calls write shell/config
    // files. Those are rejected. (`read_directory` never lists hidden files,
    // so no in-app flow opens them.)
    match path_ref.extension() {
        Some(ext) => {
            if !is_text_extension(ext) {
                return Err("Unsupported file type".to_string());
            }
        }
        None => {
            let is_hidden = path_ref
                .file_name()
                .map(|n| n.to_string_lossy().starts_with('.'))
                .unwrap_or(true);
            if is_hidden {
                return Err("Unsupported file type. Hidden files cannot be saved".to_string());
            }
        }
    }
    Ok(())
}

// Tauri command: Save file
#[tauri::command]
pub async fn save_file(path: String, content: String) -> Result<(), String> {
    save_text(&path, content)
}

pub(crate) fn save_text(path: &str, content: String) -> Result<(), String> {
    check_saved_name(Path::new(path))?;
    crate::bot::check_saved(Path::new(path))?;
    // A link must not lead to what could not be saved under its own name. One
    // to a file that is not there would make that file, wherever it is.
    if fs::symlink_metadata(path).is_ok_and(|data| data.is_symlink()) {
        let target = fs::canonicalize(path).map_err(|_| "Failed to save file: the link leads nowhere".to_string())?;
        check_saved_name(&target)?;
    }

    // Create directory
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent).map_err(|_| "Failed to create directory".to_string())?;
    }

    // Save file. Surface the OS-level error kind so the user sees the
    // underlying cause (PermissionDenied, sharing violation from a syncing
    // cloud drive, etc.) rather than a generic "Failed to save file".
    // Keep the existing file's encoding: Shift_JIS stays Shift_JIS, and a
    // UTF-8 BOM is preserved (Excel needs it to read Japanese CSV).
    let existing = fs::read(path).unwrap_or_default();
    let was_shift_jis =
        std::str::from_utf8(&existing).is_err() && decode_shift_jis(&existing).is_some();
    let bytes = if was_shift_jis {
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(&content);
        if had_errors {
            return Err(
                "Failed to save file: some characters cannot be written in Shift_JIS".to_string(),
            );
        }
        encoded.into_owned()
    } else {
        let mut bytes = content.into_bytes();
        if existing.starts_with(UTF8_BOM) && !bytes.starts_with(UTF8_BOM) {
            bytes.splice(0..0, UTF8_BOM.iter().copied());
        }
        bytes
    };

    // The folders above may have been made only now
    crate::bot::check_saved(Path::new(path))?;
    fs::write(path, &bytes)
        .map_err(|e| format!("Failed to save file: {} ({:?})", e, e.kind()))?;
    crate::bot::saved(Path::new(path), &existing, &bytes);
    Ok(())
}

// Tauri command: Save raw image bytes into a document-relative asset folder.
// Used when pasting a bitmap from the clipboard, where no source file exists.
// Mirrors `save_file`'s std::fs approach so images can be written next to
// documents anywhere on disk (bypassing the fs plugin's static scope). Returns
// the written file's path relative to `dest_dir`, forward-slashed for use in a
// Markdown link (e.g. "images/foo.png").
#[tauri::command]
pub async fn save_image_bytes(
    dest_dir: String,
    subdir: String,
    filename: String,
    bytes: Vec<u8>,
) -> Result<String, String> {
    validate_asset_subdir(&subdir)?;
    let dir = Path::new(&dest_dir).join(&subdir);
    crate::bot::check_saved(&dir)?;
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create image directory: {} ({:?})", e, e.kind()))?;
    let name = write_image_dedup(&dir, &filename, &bytes)?;
    Ok(format!("{}/{}", subdir.replace('\\', "/"), name))
}

// Tauri command: Copy an existing image file into a document-relative asset
// folder, preserving its file name. Used when an image dragged into the editor
// lives outside the document's own folder. Reads the source server-side so
// paths outside the fs plugin scope are reachable. Returns the copied file's
// path relative to `dest_dir`, forward-slashed.
#[tauri::command]
pub async fn copy_image_asset(
    src_path: String,
    dest_dir: String,
    subdir: String,
) -> Result<String, String> {
    validate_asset_subdir(&subdir)?;
    let bytes = fs::read(&src_path)
        .map_err(|e| format!("Failed to read image: {} ({:?})", e, e.kind()))?;
    let filename = Path::new(&src_path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| "Invalid source image path".to_string())?;
    let dir = Path::new(&dest_dir).join(&subdir);
    crate::bot::check_saved(&dir)?;
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create image directory: {} ({:?})", e, e.kind()))?;
    let name = write_image_dedup(&dir, &filename, &bytes)?;
    Ok(format!("{}/{}", subdir.replace('\\', "/"), name))
}

// The image commands join `subdir` onto the caller-chosen `dest_dir`.
// `write_image_dedup` already strips path components from the file name, but
// `subdir` would otherwise pass `..`/absolute segments straight into
// `Path::join`, letting an IPC call escape `dest_dir`. The frontend only ever
// sends a fixed relative folder ("images"), so anything else is rejected.
pub(crate) fn validate_asset_subdir(subdir: &str) -> Result<(), String> {
    let path = Path::new(subdir);
    let escapes = path.is_absolute()
        || path.components().any(|c| {
            !matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        });
    if escapes {
        return Err("Invalid image subdirectory".to_string());
    }
    Ok(())
}

// Write `bytes` into `dir` under `filename`, avoiding collisions. Only the file
// name component of `filename` is used (guards against path traversal). If a
// file with the same name already holds identical bytes it is reused with no
// write (dedup); otherwise a numeric suffix (`name-1.ext`, `name-2.ext`, …) is
// tried until a free / matching name is found. Returns the final file name.
pub(crate) fn write_image_dedup(dir: &Path, filename: &str, bytes: &[u8]) -> Result<String, String> {
    let base = Path::new(filename)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "image".to_string());
    let stem = Path::new(&base)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "image".to_string());
    let ext = Path::new(&base)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();

    for i in 0..1000 {
        let candidate = if i == 0 {
            format!("{}{}", stem, ext)
        } else {
            format!("{}-{}{}", stem, i, ext)
        };
        let target = dir.join(&candidate);
        if !target.exists() {
            // Fails for a link that leads nowhere, which only seems to be free
            let new = fs::OpenOptions::new().write(true).create_new(true).open(&target);
            match new.and_then(|mut file| std::io::Write::write_all(&mut file, bytes)) {
                Ok(()) => return Ok(candidate),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("Failed to write image: {} ({:?})", e, e.kind())),
            }
        }
        // Reuse an identical existing file instead of piling up duplicates.
        if let Ok(existing) = fs::read(&target) {
            if existing == bytes {
                return Ok(candidate);
            }
        }
    }
    Err("Too many image name collisions".to_string())
}

// Tauri command: Get file hash
#[tauri::command]
pub async fn get_file_hash(path: String) -> Result<FileHashInfo, String> {
    calculate_file_hash(&path)
}

// Tauri command: Get pending file paths
#[tauri::command]
pub fn get_pending_file_paths_command() -> Vec<crate::types::OpenFileEvent> {
    get_pending_file_paths()
}

// Log message from frontend to Rust console
#[tauri::command]
pub fn log_from_frontend(message: String) {
    println!("[FRONTEND] {}", message);
}

// Tauri command: Set frontend ready and emit any buffered file paths
#[tauri::command]
pub fn set_frontend_ready_command(app_handle: tauri::AppHandle) {
    set_frontend_ready();

    // Emit any buffered pending file paths immediately
    let pending = get_pending_file_paths();
    if !pending.is_empty() {
        println!("Emitting {} buffered file paths after frontend ready", pending.len());
        for event in pending {
            let _ = app_handle.emit("open-file", event);
        }
    }
}

// Tauri command: Read directory entries (for folder tree)
#[tauri::command]
pub async fn read_directory(path: String, show_all_files: bool) -> Result<Vec<crate::types::DirEntry>, String> {
    directory_entries(Path::new(&path), show_all_files, false)
}

/// What the tree lists: folders first, and hidden entries only when asked for.
pub(crate) fn directory_entries(dir_path: &Path, show_all_files: bool, hidden: bool) -> Result<Vec<crate::types::DirEntry>, String> {
    if !dir_path.is_dir() {
        return Err("Path is not a directory".to_string());
    }

    let entries = fs::read_dir(dir_path).map_err(|e| format!("Failed to read directory: {}", e))?;

    let mut dirs: Vec<crate::types::DirEntry> = Vec::new();
    let mut files: Vec<crate::types::DirEntry> = Vec::new();

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };

        let file_name = entry.file_name().to_string_lossy().to_string();

        // Skip hidden files (starting with '.')
        if !hidden && file_name.starts_with('.') {
            continue;
        }

        let file_path = entry.path().to_string_lossy().to_string();
        let is_dir = entry.path().is_dir();

        if is_dir {
            dirs.push(crate::types::DirEntry {
                name: file_name,
                path: file_path,
                is_directory: true,
            });
        } else {
            // Filter files based on show_all_files flag
            if !show_all_files {
                // The default filter lists what the app can open.
                let name = Path::new(&file_name);
                if !name.extension().is_some_and(is_openable_extension) && !is_env_file(name) {
                    continue;
                }
            }

            files.push(crate::types::DirEntry {
                name: file_name,
                path: file_path,
                is_directory: false,
            });
        }
    }

    // Sort: directories first (alphabetical), then files (alphabetical)
    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    dirs.append(&mut files);
    Ok(dirs)
}

/// Collapse per-face font entries into a sorted, deduplicated family list.
/// A family counts as monospaced when any of its faces is, so families whose
/// italic/bold faces report differently still show up under the monospace filter.
/// macOS system faces prefixed with '.' (e.g. ".SF NS") are not addressable from
/// CSS font-family and are dropped.
pub fn dedup_font_families(faces: impl Iterator<Item = (String, bool)>) -> Vec<FontFamilyInfo> {
    let mut families: HashMap<String, bool> = HashMap::new();
    for (name, monospaced) in faces {
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        let entry = families.entry(name).or_insert(false);
        *entry = *entry || monospaced;
    }
    let mut list: Vec<FontFamilyInfo> = families
        .into_iter()
        .map(|(name, monospaced)| FontFamilyInfo { name, monospaced })
        .collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    list
}

// Tauri command: List installed font families (for the font settings dropdowns)
#[tauri::command]
pub async fn list_system_fonts() -> Vec<FontFamilyInfo> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    dedup_font_families(db.faces().filter_map(|face| {
        face.families
            .first()
            .map(|(name, _)| (name.clone(), face.monospaced))
    }))
}

// Tauri command: Create an empty file or a folder. Never touches an existing one.
#[tauri::command]
pub async fn create_path(path: String, is_directory: bool) -> Result<(), String> {
    let target = Path::new(&path);
    // Same rule as rename_file: the app never lists hidden files, so it does not make them.
    if target.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.')) {
        return Err("Hidden files cannot be created".to_string());
    }
    let result = if is_directory {
        fs::create_dir(target)
    } else {
        fs::OpenOptions::new().write(true).create_new(true).open(target).map(|_| ())
    };
    result.map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => "already exists".to_string(),
        _ => format!("Failed to create: {}", e),
    })
}

// Tauri command: Move a file or folder to the Trash / Recycle Bin (never a permanent delete)
#[tauri::command]
pub async fn trash_path(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    // Same rule as rename_file: hidden files are never listed, so never removed either.
    if target.file_name().is_none_or(|n| n.to_string_lossy().starts_with('.')) {
        return Err("Hidden files cannot be removed".to_string());
    }
    #[allow(unused_mut)]
    let mut context = trash::TrashContext::default();
    // The default asks Finder over AppleScript, which needs an extra permission.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context.delete(target).map_err(|e| format!("Failed to move to the trash: {}", e))
}

// Tauri command: Rename file
#[tauri::command]
pub async fn rename_file(old_path: String, new_path: String) -> Result<(), String> {
    let old = Path::new(&old_path);
    let new = Path::new(&new_path);

    // Renames may target any visible file type — the folder tree's "all files"
    // mode legitimately renames images etc. — but a hidden dotfile target is
    // rejected, mirroring save_file's B-11 rule: read_directory never lists
    // hidden files, so no in-app flow renames onto one, while an IPC call
    // could otherwise route user-controlled .md content into shell/config
    // files (save evil.md, then rename it to ~/.zshenv).
    let hidden_target = new
        .file_name()
        .map(|n| n.to_string_lossy().starts_with('.'))
        .unwrap_or(true);
    if hidden_target {
        return Err("Hidden files cannot be a rename target".to_string());
    }

    if !old.exists() {
        return Err("Source file not found".to_string());
    }

    if new.exists() {
        return Err("A file with that name already exists".to_string());
    }

    fs::rename(old, new).map_err(|e| format!("Failed to rename file: {}", e))
}
