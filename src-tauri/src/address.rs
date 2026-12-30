//! What was typed into the address bar: a path in one of the forms it is copied in.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::agent;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Address {
    path: String,
    is_directory: bool,
    /// Of `file.rs:12`, as compilers and agents write it.
    line: Option<u32>,
}

/// Without `.` and `..`, so that a file that is open already is recognized. Links stay as they are.
fn tidy(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                tidy.pop();
            }
            part => tidy.push(part),
        }
    }
    tidy
}

/// `notes.md:12` or `notes.md:12:3`
fn split_line(text: &str) -> Option<(&str, u32)> {
    let number = |text: &str| text.parse::<u32>().ok().filter(|n| *n > 0);
    let (rest, last) = text.rsplit_once(':')?;
    let last = number(last)?;
    match rest.rsplit_once(':').and_then(|(path, line)| Some((path, number(line)?))) {
        Some(found) => Some(found),
        None => Some((rest, last)),
    }
}

/// `My\ File.md`, as a terminal writes it.
fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        out.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    out
}

fn find(text: &str, folders: &[PathBuf], home: Option<&Path>) -> Option<PathBuf> {
    let path = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => home?.join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(text),
    };
    if path.is_absolute() {
        return path.exists().then(|| tidy(&path));
    }
    folders.iter().map(|folder| folder.join(&path)).find(|path| path.exists()).map(|path| tidy(&path))
}

fn resolve(text: &str, folders: &[PathBuf], home: Option<&Path>) -> Option<Address> {
    let text = text.trim();
    let text = ['"', '\'', '`'].iter().find_map(|quote| text.strip_prefix(*quote)?.strip_suffix(*quote)).unwrap_or(text);
    if text.is_empty() {
        return None;
    }
    let from_url = text.starts_with("file://").then(|| tauri::Url::parse(text).ok()?.to_file_path().ok()).flatten();
    let text = from_url.and_then(|path| path.to_str().map(str::to_string)).unwrap_or_else(|| text.to_string());
    let look = |text: &str| find(text, folders, home).or_else(|| if cfg!(windows) { None } else { find(&unescape(text), folders, home) });
    // A name can end like a line number, so as it is first
    let (path, line) = match look(&text) {
        Some(path) => (path, None),
        None => {
            let (text, line) = split_line(&text)?;
            (look(text)?, Some(line))
        }
    };
    let is_directory = path.is_dir();
    Some(Address { path: path.to_str()?.to_string(), is_directory, line: line.filter(|_| !is_directory) })
}

/// Nothing when there is no such file or folder. Relative paths are looked for in `folders`, in that order.
#[tauri::command]
pub async fn resolve_address(text: String, folders: Vec<PathBuf>) -> Option<Address> {
    resolve(&text, &folders, agent::home_dir().as_deref())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn finds_a_path_in_the_forms_it_is_copied_in() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        std::fs::create_dir_all(home.join("work/日本 語")).unwrap();
        for file in ["work/a.md", "work/日本 語/b.md", "work/c.md:7"] {
            std::fs::write(home.join(file), "").unwrap();
        }
        let folders = [home.join("none"), home.join("work")];
        let at = |text: &str| resolve(text, &folders, Some(home)).map(|found| (found.path.strip_prefix(home.to_str().unwrap()).unwrap().to_string(), found.is_directory, found.line));
        let file = |path: &str, line| Some((path.to_string(), false, line));
        let full = home.join("work/a.md").display().to_string();
        for text in [&full, &format!("  {full}\n"), &format!("\"{full}\""), &format!("`{full}`"), "~/work/a.md", "a.md", "./a.md", "日本 語/../a.md", &format!("file://{full}")] {
            assert_eq!(at(text), file("/work/a.md", None), "{text}");
        }
        for text in ["~/work/日本 語/b.md", "日本\\ 語/b.md", &format!("file://{}/work/%E6%97%A5%E6%9C%AC%20%E8%AA%9E/b.md", home.display())] {
            assert_eq!(at(text), file("/work/日本 語/b.md", None), "{text}");
        }
        assert_eq!(at("a.md:12"), file("/work/a.md", Some(12)));
        assert_eq!(at("a.md:12:3"), file("/work/a.md", Some(12)));
        assert_eq!(at("c.md:7"), file("/work/c.md:7", None));
        assert_eq!(at("~/work/"), Some(("/work".into(), true, None)));
        for text in ["", "  ", "missing.md", "/missing/a.md", "a.md:0", "~other/a.md"] {
            assert_eq!(at(text), None, "{text}");
        }
    }
}
