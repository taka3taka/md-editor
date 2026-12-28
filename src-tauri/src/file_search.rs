//! Finds files below a folder by words in their name or their text, for the
//! folder panel.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use regex::{Regex, RegexBuilder};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::commands::{directory_entries, is_text_extension, read_text};

const THREADS: usize = 8;
const MAX_WORDS: usize = 8;
const MAX_FOUND: usize = 500;
/// What was found until then is shown.
const PATIENCE: Duration = Duration::from_secs(10);
/// Characters shown before the word that was found, and altogether.
const BEFORE: usize = 12;
const EXCERPT: usize = 120;
/// Installed packages, which are not the user's own files.
const SKIPPED: &str = "node_modules";

/// Counts the searches, so that one stops when the next begins.
static LATEST: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Serialize)]
pub struct FoundFile {
    pub path: String,
    /// The line with the word, when the name does not have all of them.
    pub excerpt: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct FoundFiles {
    /// In the order of the tree.
    pub files: Vec<FoundFile>,
    /// There are more, or it took too long.
    pub incomplete: bool,
}

/// Nothing when there is no word to look for. File names of macOS can have
/// their accents and voiced marks apart from the letters.
fn words(query: &str) -> Option<Vec<Regex>> {
    let words: Vec<Regex> = query
        .nfc()
        .collect::<String>()
        .split_whitespace()
        .take(MAX_WORDS)
        .filter_map(|word| RegexBuilder::new(&regex::escape(word)).case_insensitive(true).build().ok())
        .collect();
    (!words.is_empty()).then_some(words)
}

/// The line around the byte `at`, on one line and short enough for a list.
fn excerpt(text: &str, at: usize) -> String {
    let start = text[..at].rfind('\n').map_or(0, |end| end + 1);
    let before: Vec<char> = text[start..at].trim_start().chars().collect();
    let cut = before.len().saturating_sub(BEFORE);
    let after = text[at..].lines().next().unwrap_or_default();
    let line: String = before[cut..].iter().copied().chain(after.chars()).take(EXCERPT).collect();
    format!("{}{}", if cut > 0 { "…" } else { "" }, line.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Every word is in the name or the text.
fn check(path: &str, name: &str, words: &[Regex]) -> Option<FoundFile> {
    let name: String = name.nfc().collect();
    let missing: Vec<&Regex> = words.iter().filter(|word| !word.is_match(&name)).collect();
    if missing.is_empty() {
        return Some(FoundFile { path: path.into(), excerpt: None });
    }
    if !Path::new(path).extension().is_none_or(is_text_extension) {
        return None;
    }
    let text = read_text(Path::new(path)).ok()?;
    let first = missing[0].find(&text)?.start();
    missing[1..].iter().all(|word| word.is_match(&text)).then(|| FoundFile { path: path.into(), excerpt: Some(excerpt(&text, first)) })
}

/// The files the tree would list, without following links to folders, which could lead in circles.
fn list(dir: &Path, show_all_files: bool, over: &dyn Fn() -> bool, files: &mut Vec<(String, String)>) {
    for entry in directory_entries(dir, show_all_files).unwrap_or_default() {
        if over() {
            return;
        }
        if !entry.is_directory {
            files.push((entry.path, entry.name));
        } else if entry.name != SKIPPED && !Path::new(&entry.path).is_symlink() {
            list(Path::new(&entry.path), show_all_files, over, files);
        }
    }
}

fn search(root: &Path, query: &str, show_all_files: bool, turn: u64) -> FoundFiles {
    let Some(words) = words(query) else { return FoundFiles { files: Vec::new(), incomplete: false } };
    let start = Instant::now();
    let late = AtomicBool::new(false);
    let over = || {
        if start.elapsed() > PATIENCE {
            late.store(true, Ordering::Relaxed);
        }
        late.load(Ordering::Relaxed) || LATEST.load(Ordering::Relaxed) != turn
    };
    let mut files = Vec::new();
    list(root, show_all_files, &over, &mut files);

    let (next, count) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let work = || {
        let mut found = Vec::new();
        while !over() && count.load(Ordering::Relaxed) <= MAX_FOUND {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some((path, name)) = files.get(index) else { break };
            if let Some(file) = check(path, name, &words) {
                count.fetch_add(1, Ordering::Relaxed);
                found.push((index, file));
            }
        }
        found
    };
    let mut found: Vec<(usize, FoundFile)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap_or_default()).collect()
    });
    found.sort_by_key(|(index, _)| *index);
    let incomplete = late.load(Ordering::Relaxed) || found.len() > MAX_FOUND;
    found.truncate(MAX_FOUND);
    FoundFiles { files: found.into_iter().map(|(_, file)| file).collect(), incomplete }
}

/// Look for files below `path` that have every word of `query`.
#[tauri::command]
pub async fn search_files(path: String, query: String, show_all_files: bool) -> Result<FoundFiles, String> {
    let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    let found = tauri::async_runtime::spawn_blocking(move || search(Path::new(&path), &query, show_all_files, turn));
    found.await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &[u8])]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, content) in files {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        dir
    }

    /// Names and excerpts. The tests share the count of the searches, so each keeps its own turn.
    fn find(dir: &tempfile::TempDir, query: &str, show_all_files: bool) -> Vec<(String, Option<String>)> {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let found = search(dir.path(), query, show_all_files, LATEST.load(Ordering::SeqCst));
        assert!(!found.incomplete);
        let relative = |path: &str| Path::new(path).strip_prefix(dir.path()).unwrap().to_string_lossy().replace('\\', "/");
        found.files.into_iter().map(|file| (relative(&file.path), file.excerpt)).collect()
    }

    fn names(found: Vec<(String, Option<String>)>) -> Vec<String> {
        found.into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn finds_names_and_text_in_the_order_of_the_tree() {
        let dir = folder(&[("b.md", b"nothing"), ("Plan.md", b""), ("sub/a.md", "はじめに\n  次の PLAN を決める\n".as_bytes()), ("z.txt", b"plan")]);
        assert_eq!(find(&dir, "plan", false), [("sub/a.md".into(), Some("次の PLAN を決める".into())), ("Plan.md".into(), None), ("z.txt".into(), Some("plan".into()))]);
        assert!(find(&dir, "  ", false).is_empty());
    }

    #[test]
    fn every_word_must_be_in_the_name_or_the_text() {
        let dir = folder(&[("report.md", b"sales in june"), ("other.md", b"sales in may")]);
        assert_eq!(names(find(&dir, "report june", false)), ["report.md"]);
        assert_eq!(names(find(&dir, "sales", false)), ["other.md", "report.md"]);
        assert!(find(&dir, "report may", false).is_empty());
        // Not a pattern
        assert!(find(&dir, "s.les", false).is_empty());
    }

    #[test]
    fn finds_names_with_separate_marks_and_shift_jis() {
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode("売上の一覧");
        let dir = folder(&[("か\u{3099}ぞう.md", b""), ("old.txt", &sjis)]);
        assert_eq!(names(find(&dir, "がぞう", false)).len(), 1);
        assert_eq!(names(find(&dir, "売上", false)), ["old.txt"]);
    }

    #[test]
    fn leaves_out_what_the_tree_leaves_out() {
        let dir = folder(&[("word.png", b"word"), ("a.png", b"word"), (".word.md", b""), (".git/word.md", b""), ("node_modules/word.md", b"")]);
        assert!(find(&dir, "word", false).is_empty());
        assert_eq!(names(find(&dir, "word", true)), ["word.png"]);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_go_in_circles() {
        let dir = folder(&[("sub/word.md", b"")]);
        std::os::unix::fs::symlink(dir.path(), dir.path().join("sub/up")).unwrap();
        assert_eq!(names(find(&dir, "word", false)), ["sub/word.md"]);
    }

    #[test]
    fn says_when_there_are_more_and_stops_for_the_next_search() {
        let files: Vec<String> = (0..=MAX_FOUND).map(|n| format!("word{n}.md")).collect();
        let dir = folder(&files.iter().map(|name| (name.as_str(), &b""[..])).collect::<Vec<_>>());
        let found = search(dir.path(), "word", false, u64::MAX);
        assert!(found.files.is_empty() && !found.incomplete);
        let found = search(dir.path(), "word", false, LATEST.load(Ordering::SeqCst));
        assert!(found.incomplete);
        assert_eq!(found.files.len(), MAX_FOUND);
    }

    #[test]
    fn shows_the_word_in_a_long_line() {
        let text = format!("一行目\n{}目印{}", "前".repeat(50), "後".repeat(500));
        let shown = excerpt(&text, text.find("目印").unwrap());
        assert!(shown.starts_with(&format!("…{}目印後", "前".repeat(BEFORE))));
        assert_eq!(shown.chars().count(), EXCERPT + 1);
    }
}
