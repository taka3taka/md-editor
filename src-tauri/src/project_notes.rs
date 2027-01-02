//! The note of the project a terminal works on. The user chooses a folder with notes; a note
//! belongs to the repositories that it names at its top, and a terminal to the folders it works
//! in:
//!
//! ```text
//! ---
//! repos:
//!   - md-editor
//! ---
//! ```

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

const FILE: &str = "notes.json";
/// For the window.
const CHANGED: &str = "project-notes-changed";
const KEYS: [&str; 3] = ["repos", "repo", "リポ"];
/// The names are looked for in so much of a note.
const HEAD: u64 = 16 * 1024;
const MAX_NOTES: usize = 2000;
#[cfg(target_os = "macos")]
const LOOK_EVERY: Duration = Duration::from_secs(10);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    folder: String,
}

/// Names of repositories, and the notes that name them.
type Notes = Vec<(String, PathBuf)>;

fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join(FILE))
}

fn folder(app: &AppHandle) -> String {
    let settings = file(app).ok().and_then(|file| std::fs::read(file).ok()).and_then(|json| serde_json::from_slice::<Settings>(&json).ok());
    settings.unwrap_or_default().folder
}

fn unquoted(text: &str) -> &str {
    text.trim().trim_matches(['"', '\'']).trim()
}

/// What a note says at its top.
fn repos(text: &str) -> Vec<String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let (mut found, mut inside) = (Vec::new(), false);
    for line in lines {
        if line.trim_end() == "---" {
            return found.into_iter().map(unquoted).filter(|name| !name.is_empty()).map(String::from).collect();
        }
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if inside {
                found.push(item);
            }
        } else if let Some((_, value)) = line.split_once(':').filter(|(key, _)| KEYS.contains(key)) {
            inside = true;
            let value = value.trim();
            found.extend(value.strip_prefix('[').and_then(|value| value.strip_suffix(']')).unwrap_or(value).split(','));
        } else {
            inside = false;
        }
    }
    // It has no end, so it was no such part
    Vec::new()
}

/// Files and folders that are really there, not links and nothing hidden.
fn children(folder: &Path) -> Vec<(PathBuf, bool)> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut children: Vec<_> = entries
        .filter(|entry| !entry.file_name().as_encoded_bytes().starts_with(b"."))
        .filter_map(|entry| entry.file_type().ok().filter(|kind| kind.is_file() || kind.is_dir()).map(|kind| (entry.path(), kind.is_dir())))
        .collect();
    children.sort();
    children
}

/// The notes in the folder, and in the folders right below it.
fn look(folder: &str) -> Notes {
    let folder = Path::new(folder);
    if !folder.is_absolute() {
        return Vec::new();
    }
    let (below, mut files): (Vec<_>, Vec<_>) = children(folder).into_iter().partition(|(_, is_dir)| *is_dir);
    files.extend(below.iter().flat_map(|(dir, _)| children(dir)).filter(|(_, is_dir)| !is_dir));
    let notes = files.into_iter().map(|(path, _)| path).filter(|path| path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("md")));
    notes.take(MAX_NOTES).flat_map(|path| {
        let mut head = Vec::new();
        let _ = std::fs::File::open(&path).and_then(|file| file.take(HEAD).read_to_end(&mut head));
        repos(&String::from_utf8_lossy(&head)).into_iter().map(move |name| (name, path.clone())).collect::<Vec<_>>()
    }).collect()
}

/// The first of `dirs` counts that is in a repository with a note.
fn find<'a>(notes: &'a Notes, dirs: impl IntoIterator<Item = impl AsRef<str>>) -> Option<&'a Path> {
    dirs.into_iter().find_map(|dir| {
        let mut names = Path::new(dir.as_ref().trim()).ancestors().filter_map(Path::file_name).map(|name| name.to_string_lossy());
        names.find_map(|name| notes.iter().find(|(other, _)| *other == name).map(|(_, path)| path.as_path()))
    })
}

/// When it was read only matters to `has`.
#[derive(Default)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Known {
    notes: Notes,
    looked: Option<Instant>,
    looking: bool,
}

fn known() -> MutexGuard<'static, Known> {
    static KNOWN: Mutex<Known> = Mutex::new(Known { notes: Vec::new(), looked: None, looking: false });
    KNOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// May wait for the disk.
fn refresh(app: &AppHandle) {
    let notes = look(&folder(app));
    *known() = Known { notes, looked: Some(Instant::now()), looking: false };
}

/// Whether there is a note, as of a moment ago. Does not wait for the disk.
#[cfg(target_os = "macos")]
pub fn has(app: &AppHandle, dirs: &[&str]) -> bool {
    if !crate::links::linked(app, crate::links::Kind::Notes) {
        return false;
    }
    let mut known = known();
    if !known.looking && known.looked.is_none_or(|at| at.elapsed() > LOOK_EVERY) {
        known.looking = true;
        let app = app.clone();
        std::thread::spawn(move || refresh(&app));
    }
    find(&known.notes, dirs).is_some()
}

/// The note as it is now. May wait for the disk.
#[cfg(target_os = "macos")]
pub fn of(app: &AppHandle, dirs: &[&str]) -> Option<PathBuf> {
    if !crate::links::linked(app, crate::links::Kind::Notes) {
        return None;
    }
    refresh(app);
    find(&known().notes, dirs).map(Path::to_path_buf)
}

/// For each terminal, with the folders it works in, where its note is.
#[tauri::command]
pub async fn project_notes(app: AppHandle, terminals: Vec<Vec<String>>) -> Vec<Option<String>> {
    refresh(&app);
    let known = known();
    terminals.iter().map(|dirs| find(&known.notes, dirs).and_then(Path::to_str).map(String::from)).collect()
}

#[derive(Serialize)]
pub struct NotesFolder {
    folder: String,
    /// The repositories with a note.
    repos: Vec<String>,
}

#[tauri::command]
pub async fn notes_folder(app: AppHandle) -> NotesFolder {
    refresh(&app);
    let repos = known().notes.iter().map(|(name, _)| name.clone()).collect();
    NotesFolder { folder: folder(&app), repos }
}

/// Nothing is shown when it is empty.
#[tauri::command]
pub async fn set_notes_folder(app: AppHandle, folder: String) -> Result<(), String> {
    let file = file(&app)?;
    std::fs::create_dir_all(file.parent().ok_or("No data folder")?).map_err(|e| e.to_string())?;
    std::fs::write(file, serde_json::to_vec_pretty(&Settings { folder }).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    refresh(&app);
    app.emit(CHANGED, ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_names_at_the_top() {
        assert_eq!(repos("---\n状態: 進行中\nリポ:\n  - md-editor\n  - \"md-editor-remote\"\ntags:\n  - 案件\n---\n- no"), ["md-editor", "md-editor-remote"]);
        assert_eq!(repos("---\r\nrepos: [a, 'b']\r\n---\r\n"), ["a", "b"]);
        assert_eq!(repos("---\nrepo: a\n---\n"), ["a"]);
        assert!(repos("# repo: a\n").is_empty() && repos("---\nrepo: a\n").is_empty() && repos("---\nrepo:\n---\n").is_empty());
    }

    #[test]
    fn finds_the_note_of_the_folders() {
        let dir = tempfile::tempdir().unwrap();
        let write = |path: &str, name: &str| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, format!("---\nrepo: {name}\n---\n")).unwrap();
            path
        };
        let editor = write("projects/editor.md", "editor");
        let home = write("home.md", "home");
        write(".hidden/a.md", "hidden");
        write("projects/old/a.md", "too-deep");
        write("projects/a.txt", "not-a-note");
        #[cfg(unix)]
        {
            let outside = tempfile::NamedTempFile::with_suffix(".md").unwrap();
            std::fs::write(outside.path(), "---\nrepo: outside\n---\n").unwrap();
            std::os::unix::fs::symlink(outside.path(), dir.path().join("link.md")).unwrap();
            assert_eq!(look(dir.path().to_str().unwrap()).len(), 2);
        }
        let notes = look(dir.path().to_str().unwrap());
        assert_eq!(notes.len(), 2);
        // The first folder counts, and the nearest name in it
        assert_eq!(find(&notes, ["/dev/editor/src", "/dev/home"]), Some(editor.as_path()));
        assert_eq!(find(&notes, ["/dev/other", "/dev/home"]), Some(home.as_path()));
        assert_eq!(find(&notes, ["/home/editor"]), Some(editor.as_path()));
        assert_eq!(find(&notes, ["", "/dev/editor-2"]), None);
        assert!(look("").is_empty() && look("projects").is_empty());
    }
}
