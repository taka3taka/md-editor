//! Finds files below a folder by what is in their text, with the lines, or only
//! by their name.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::commands::{directory_entries, is_text_extension, read_text};

const THREADS: usize = 8;
const MAX_WORDS: usize = 8;
const MAX_FOUND: usize = 200;
/// Lines shown of a file.
const MAX_LINES: usize = 10;
/// What was found until then is shown.
const PATIENCE: Duration = Duration::from_secs(120);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Characters shown before the word that was found, and altogether.
const BEFORE: usize = 40;
const EXCERPT: usize = 200;
/// Installed packages, which are not the user's own files.
const SKIPPED: &str = "node_modules";

/// Counts the searches, so that one stops when the next begins.
static LATEST: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Serialize)]
pub struct FoundLine {
    /// From 1.
    pub number: usize,
    /// The text around what was found. Every second part is something that was found.
    pub parts: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct FoundText {
    pub path: String,
    /// The first ones. None when it was looked for only by name.
    pub lines: Vec<FoundLine>,
    /// How many lines there are altogether.
    pub count: usize,
}

#[derive(Debug, Serialize)]
pub struct Found {
    /// In the order of the tree.
    pub files: Vec<FoundText>,
    /// There are more, it took too long, or it was stopped.
    pub incomplete: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Every word is somewhere in the text.
    #[default]
    All,
    Any,
    /// The words as they are, with the spaces.
    Phrase,
    Pattern,
}

/// What to look for in the text of files, and where.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TextQuery {
    pub folder: String,
    pub words: String,
    pub mode: Mode,
    /// Files with one of these words are left out.
    pub exclude: String,
    pub match_case: bool,
    /// Words that are in the name.
    pub name: String,
    /// Such as `md, txt`. All when empty.
    pub extensions: String,
    /// Changed in the last days.
    pub days: Option<u32>,
    /// Only the folder itself.
    pub flat: bool,
    /// Also hidden files and installed packages.
    pub hidden: bool,
}

/// A line at a time, also where lines end as on Windows.
fn pattern(pattern: &str, match_case: bool) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern).case_insensitive(!match_case).multi_line(true).crlf(true).build()
}

/// File names of macOS can have their accents and voiced marks apart from the letters.
fn words(text: &str, match_case: bool) -> Vec<Regex> {
    text.nfc()
        .collect::<String>()
        .split_whitespace()
        .take(MAX_WORDS)
        .filter_map(|word| pattern(&regex::escape(word), match_case).ok())
        .collect()
}

fn one_pattern(text: &str, match_case: bool) -> Result<Vec<Regex>, String> {
    let text: String = text.nfc().collect();
    Ok(vec![pattern(&text, match_case).map_err(|_| "Invalid pattern")?])
}

fn has_name(name: &str, words: &[Regex]) -> bool {
    let name: String = name.nfc().collect();
    words.iter().all(|word| word.is_match(&name))
}

/// Where the words are in the line, without overlaps.
fn ranges(line: &str, words: &[Regex]) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> =
        words.iter().flat_map(|word| word.find_iter(line)).map(|found| (found.start(), found.end())).filter(|(from, to)| from < to).collect();
    all.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (from, to) in all {
        match merged.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => merged.push((from, to)),
        }
    }
    merged
}

/// `line` around the first of the `found` ranges, short enough for a list, taken apart where they begin and end.
fn parts(line: &str, found: &[(usize, usize)]) -> Vec<String> {
    let first = found.first().map_or(0, |range| range.0);
    let indent = (line.len() - line.trim_start().len()).min(first);
    let start = line[..first].char_indices().rev().nth(BEFORE - 1).map_or(0, |(at, _)| at).max(indent);
    let end = line[start..].char_indices().nth(EXCERPT).map_or(line.len(), |(at, _)| start + at);
    let mut parts = Vec::new();
    let mut plain = if start > indent { "…".to_string() } else { String::new() };
    let mut at = start;
    for &(from, to) in found.iter().filter(|range| range.0 < end) {
        plain.push_str(&line[at..from]);
        parts.push(std::mem::take(&mut plain));
        at = to.min(end);
        parts.push(line[from..at].to_string());
    }
    parts.push(plain + line[at..end].trim_end());
    parts
}

/// A `TextQuery` made ready.
struct TextSearch {
    words: Vec<Regex>,
    any: bool,
    exclude: Vec<Regex>,
    name: Vec<Regex>,
    extensions: Vec<String>,
    since: Option<SystemTime>,
}

impl TextSearch {
    fn new(query: &TextQuery) -> Result<Self, String> {
        let text = query.words.trim();
        let words_to_find = match query.mode {
            Mode::All | Mode::Any => words(text, query.match_case),
            _ if text.is_empty() => Vec::new(),
            Mode::Phrase => one_pattern(&regex::escape(text), query.match_case)?,
            Mode::Pattern => one_pattern(&query.words, query.match_case)?,
        };
        let extensions = query
            .extensions
            .split([',', '、', ' ', '\u{3000}'])
            .map(|extension| extension.trim_start_matches(['*', '.']).to_lowercase())
            .filter(|extension| !extension.is_empty())
            .collect();
        Ok(Self {
            words: words_to_find,
            any: query.mode == Mode::Any,
            exclude: words(&query.exclude, query.match_case),
            name: words(&query.name, false),
            extensions,
            since: query.days.and_then(|days| SystemTime::now().checked_sub(DAY * days)),
        })
    }

    /// Whether the file is one of those to look at. Those the app cannot open are not.
    fn covers(&self, path: &Path, name: &str) -> bool {
        let extension = path.extension();
        let wanted = self.extensions.is_empty()
            || extension.is_some_and(|extension| self.extensions.contains(&extension.to_string_lossy().to_lowercase()));
        let recent = |since| std::fs::metadata(path).and_then(|metadata| metadata.modified()).is_ok_and(|modified| modified >= since);
        wanted && extension.is_none_or(is_text_extension) && has_name(name, &self.name) && self.since.is_none_or(recent)
    }

    fn find(&self, path: &str, name: &str) -> Option<FoundText> {
        if !self.covers(Path::new(path), name) {
            return None;
        }
        let mut found = FoundText { path: path.into(), lines: Vec::new(), count: 0 };
        if self.words.is_empty() && self.exclude.is_empty() {
            return Some(found);
        }
        let text = read_text(Path::new(path)).ok()?;
        let has = |word: &Regex| word.is_match(&text);
        let wanted = if self.any && !self.words.is_empty() { self.words.iter().any(has) } else { self.words.iter().all(has) };
        if !wanted || self.exclude.iter().any(has) {
            return None;
        }
        for (index, line) in text.lines().enumerate() {
            let ranges = ranges(line, &self.words);
            if ranges.is_empty() {
                continue;
            }
            found.count += 1;
            if found.lines.len() < MAX_LINES {
                found.lines.push(FoundLine { number: index + 1, parts: parts(line, &ranges) });
            }
        }
        (found.count > 0 || self.words.is_empty()).then_some(found)
    }
}

/// Which files are looked at.
struct Scope {
    flat: bool,
    hidden: bool,
}

/// The files, without following links to folders, which could lead in circles.
fn list(dir: &Path, scope: &Scope, over: &dyn Fn() -> bool, files: &mut Vec<(String, String)>) {
    for entry in directory_entries(dir, true, scope.hidden).unwrap_or_default() {
        if over() {
            return;
        }
        if !entry.is_directory {
            files.push((entry.path, entry.name));
        } else if !scope.flat && (scope.hidden || entry.name != SKIPPED) && !Path::new(&entry.path).is_symlink() {
            list(Path::new(&entry.path), scope, over, files);
        }
    }
}

/// Files the app can open, and folders, with all words in their name. Those near `root` come
/// first. Returns whether there may be more as well.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn find_names(root: &Path, text: &str, patience: Duration, go_on: &dyn Fn() -> bool) -> (Vec<(String, bool)>, bool) {
    let (words, start) = (words(text, false), Instant::now());
    let mut found = Vec::new();
    let mut folders = std::collections::VecDeque::from([root.to_path_buf()]);
    while !words.is_empty() && let Some(folder) = folders.pop_front() {
        if start.elapsed() > patience || !go_on() {
            return (found, true);
        }
        for entry in directory_entries(&folder, false, false).unwrap_or_default() {
            if has_name(&entry.name, &words) {
                if found.len() == MAX_FOUND {
                    return (found, true);
                }
                found.push((entry.path.clone(), entry.is_directory));
            }
            if entry.is_directory && entry.name != SKIPPED && !Path::new(&entry.path).is_symlink() {
                folders.push_back(entry.path.into());
            }
        }
    }
    (found, false)
}

fn search(query: &TextQuery, turn: u64) -> Result<Found, String> {
    let wanted = TextSearch::new(query)?;
    let root = Path::new(&query.folder);
    if !root.is_dir() {
        return Err("Folder not found".into());
    }
    if wanted.words.is_empty() && wanted.name.is_empty() && wanted.extensions.is_empty() && wanted.since.is_none() {
        return Ok(Found { files: Vec::new(), incomplete: false });
    }
    let scope = Scope { flat: query.flat, hidden: query.hidden };
    let start = Instant::now();
    let late = AtomicBool::new(false);
    let over = || {
        if start.elapsed() > PATIENCE {
            late.store(true, Ordering::Relaxed);
        }
        late.load(Ordering::Relaxed) || LATEST.load(Ordering::Relaxed) != turn
    };
    let mut files = Vec::new();
    list(root, &scope, &over, &mut files);

    let (next, count) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let work = || {
        let mut found = Vec::new();
        while !over() && count.load(Ordering::Relaxed) <= MAX_FOUND {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some((path, name)) = files.get(index) else { break };
            if let Some(file) = wanted.find(path, name) {
                count.fetch_add(1, Ordering::Relaxed);
                found.push((index, file));
            }
        }
        found
    };
    let mut found: Vec<(usize, FoundText)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap_or_default()).collect()
    });
    found.sort_by_key(|(index, _)| *index);
    let incomplete = late.load(Ordering::Relaxed) || LATEST.load(Ordering::Relaxed) != turn || found.len() > MAX_FOUND;
    found.truncate(MAX_FOUND);
    Ok(Found { files: found.into_iter().map(|(_, file)| file).collect(), incomplete })
}

/// The files with what `query` asks for in their text.
#[tauri::command]
pub async fn search_file_texts(query: TextQuery) -> Result<Found, String> {
    let turn = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn_blocking(move || search(&query, turn)).await.map_err(|e| e.to_string())?
}

/// Ends `search_file_texts`, which then returns what it has found.
#[tauri::command]
pub async fn stop_search_file_texts() {
    LATEST.fetch_add(1, Ordering::SeqCst);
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

    fn relative(dir: &tempfile::TempDir, path: &str) -> String {
        Path::new(path).strip_prefix(dir.path()).unwrap().to_string_lossy().replace('\\', "/")
    }

    fn query(dir: &tempfile::TempDir, words: &str) -> TextQuery {
        TextQuery { folder: dir.path().to_string_lossy().into(), words: words.into(), ..Default::default() }
    }

    /// The found parts are in brackets. Nothing here starts a turn, so the first one lasts.
    fn texts(dir: &tempfile::TempDir, query: &TextQuery) -> Vec<(String, Vec<(usize, String)>)> {
        let found = search(query, 0).unwrap();
        assert!(!found.incomplete);
        let marked = |line: FoundLine| {
            let parts = line.parts.iter().enumerate().map(|(n, part)| if n % 2 == 1 { format!("[{part}]") } else { part.clone() });
            (line.number, parts.collect::<String>())
        };
        found.files.into_iter().map(|file| (relative(dir, &file.path), file.lines.into_iter().map(marked).collect())).collect()
    }

    fn files(dir: &tempfile::TempDir, query: TextQuery) -> Vec<String> {
        texts(dir, &query).into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn finds_only_by_name_without_words() {
        let dir = folder(&[("か\u{3099}ぞう plan.md", b"old"), ("b.md", b"plan"), ("sub/Plan.txt", b""), ("plan.png", b"")]);
        let named = |name: &str| TextQuery { name: name.into(), ..query(&dir, "") };
        assert_eq!(texts(&dir, &named("plan")).iter().map(|(name, lines)| (name.as_str(), lines.len())).collect::<Vec<_>>(), [("sub/Plan.txt", 0), ("か\u{3099}ぞう plan.md", 0)]);
        assert_eq!(files(&dir, named("がぞう PLAN")).len(), 1);
        assert_eq!(files(&dir, TextQuery { exclude: "old".into(), mode: Mode::Any, ..named("plan") }), ["sub/Plan.txt"]);
        assert!(files(&dir, named(" ")).is_empty());
    }

    #[test]
    fn finds_lines_by_all_or_any_words_a_phrase_or_a_pattern() {
        let dir = folder(&[
            ("a.md", "はじめに\r\n  次の PLAN を決める\r\n\r\n予算 plan\r\n".as_bytes()),
            ("plan.md", b"nothing"),
            ("z.txt", b"the plan. new plan"),
        ]);
        let with = |words: &str, mode| texts(&dir, &TextQuery { mode, ..query(&dir, words) });
        let a = |lines: &[(usize, &str)]| ("a.md".to_string(), lines.iter().map(|(n, line)| (*n, line.to_string())).collect::<Vec<_>>());
        let z = |line: &str| ("z.txt".to_string(), vec![(1, line.to_string())]);
        assert_eq!(with("plan 予算", Mode::All), [a(&[(2, "次の [PLAN] を決める"), (4, "[予算] [plan]")])]);
        assert_eq!(with("予算 new", Mode::Any), [a(&[(4, "[予算] plan")]), z("the plan. [new] plan")]);
        assert_eq!(with(" new plan ", Mode::Phrase), [z("the plan. [new plan]")]);
        assert_eq!(with("plan$", Mode::Pattern), [a(&[(4, "予算 [plan]")]), z("the plan. new [plan]")]);
        assert!(with("plan.*x", Mode::All).is_empty() && with("x*", Mode::Pattern).is_empty() && with(" ", Mode::Phrase).is_empty());
        assert_eq!(search(&TextQuery { mode: Mode::Pattern, ..query(&dir, "(") }, 0).unwrap_err(), "Invalid pattern");
    }

    #[test]
    fn keeps_to_the_conditions() {
        let dir = folder(&[
            ("a.md", b"Word old"),
            ("b.txt", b"word"),
            ("README", b"word"),
            ("sub/c.md", b"word"),
            (".claude/d.md", b"word"),
            ("node_modules/e.md", b"word"),
            ("f.png", b"word"),
        ]);
        let all = || query(&dir, "word");
        assert_eq!(files(&dir, all()), ["sub/c.md", "a.md", "b.txt", "README"]);
        assert_eq!(files(&dir, TextQuery { hidden: true, ..all() }).len(), 6);
        assert_eq!(files(&dir, TextQuery { flat: true, ..all() }), ["a.md", "b.txt", "README"]);
        assert_eq!(files(&dir, TextQuery { extensions: ".MD、*.csv".into(), ..all() }), ["sub/c.md", "a.md"]);
        assert_eq!(files(&dir, TextQuery { name: "read".into(), ..all() }), ["README"]);
        assert_eq!(files(&dir, TextQuery { match_case: true, ..query(&dir, "Word") }), ["a.md"]);
        assert_eq!(files(&dir, TextQuery { exclude: "old none".into(), flat: true, ..all() }), ["b.txt", "README"]);
        std::fs::File::options().write(true).open(dir.path().join("a.md")).unwrap().set_modified(SystemTime::now() - DAY * 10).unwrap();
        assert_eq!(files(&dir, TextQuery { days: Some(7), flat: true, ..all() }), ["b.txt", "README"]);
        assert_eq!(files(&dir, TextQuery { days: Some(30), flat: true, ..all() }).len(), 3);
        assert!(search(&TextQuery { folder: "/no/such/folder".into(), ..all() }, 0).is_err());
    }

    #[test]
    fn reads_shift_jis_and_counts_the_lines_that_are_not_shown() {
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode("売上の一覧");
        let dir = folder(&[("old.txt", &sjis), ("many.md", "word\n".repeat(MAX_LINES + 5).as_bytes())]);
        assert_eq!(texts(&dir, &query(&dir, "売上")), [("old.txt".into(), vec![(1, "[売上]の一覧".into())])]);
        let found = search(&query(&dir, "word"), 0).unwrap();
        assert_eq!((found.files[0].lines.len(), found.files[0].count), (MAX_LINES, MAX_LINES + 5));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_go_in_circles_or_read_pipes_and_devices() {
        use std::os::unix::fs::symlink;
        let dir = folder(&[("sub/word.md", b"word")]);
        symlink(dir.path(), dir.path().join("sub/up")).unwrap();
        symlink("/dev/zero", dir.path().join("zero.md")).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(dir.path().join("pipe.md")).status().unwrap().success());
        symlink(dir.path().join("sub/word.md"), dir.path().join("link.md")).unwrap();
        assert_eq!(files(&dir, query(&dir, "word")), ["sub/word.md", "link.md"]);
    }

    #[test]
    fn says_when_there_are_more_and_stops_for_the_next_search() {
        let names: Vec<String> = (0..=MAX_FOUND).map(|n| format!("word{n}.md")).collect();
        let dir = folder(&names.iter().map(|name| (name.as_str(), &b"word"[..])).collect::<Vec<_>>());
        let stopped = search(&query(&dir, "word"), u64::MAX).unwrap();
        assert!(stopped.files.is_empty() && stopped.incomplete);
        let found = search(&query(&dir, "word"), 0).unwrap();
        assert_eq!((found.incomplete, found.files.len()), (true, MAX_FOUND));
    }

    #[test]
    fn shows_the_word_in_a_long_line() {
        let line = format!("{}目印{}目印", "前".repeat(90), "後".repeat(500));
        let shown = parts(&line, &ranges(&line, &words("目印 印", false)));
        assert_eq!(shown[..2], [format!("…{}", "前".repeat(BEFORE)), "目印".into()]);
        assert_eq!((shown.len(), shown.concat().chars().count()), (3, EXCERPT + 1));
        assert_eq!(parts("  a b", &[(2, 3)]), ["", "a", " b"]);
        assert_eq!(parts("  a", &[(0, 3)]), ["", "  a", ""]);
    }
}
