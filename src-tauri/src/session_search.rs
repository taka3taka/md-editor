//! Finds saved conversations by words in their title, their id, or what was said.
//!
//! Transcripts add up to gigabytes, so they are read by several threads, a line
//! at a time, and only the lines with a word in them are taken apart.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use regex::bytes::{Regex, RegexBuilder};
use serde_json::Value;

use crate::agent::{self, MAX_SESSIONS, SavedSession};
use crate::transcript::{self, Item};

const THREADS: usize = 8;
const MAX_WORDS: usize = 8;
/// Shorter words are only looked for in titles and ids.
const MIN_SPOKEN: usize = 2;
/// Characters shown before the word that was found.
const BEFORE: usize = 12;

/// Counts the searches, so that one stops when the next begins.
static LATEST: AtomicU64 = AtomicU64::new(0);

/// Belongs to the latest search until there is another one.
pub struct Turn(u64);

impl Turn {
    pub fn new() -> Self {
        Self(LATEST.fetch_add(1, Ordering::SeqCst) + 1)
    }

    fn is_over(&self) -> bool {
        LATEST.load(Ordering::Relaxed) != self.0
    }
}

struct Word {
    text: String,
    /// The word as it is in a line of JSON, unless it is too short for that.
    line: Option<Regex>,
}

pub struct Query(Vec<Word>);

impl Query {
    /// Nothing when there is no word to look for.
    pub fn new(text: &str) -> Option<Self> {
        let words: Vec<Word> = text
            .split_whitespace()
            .take(MAX_WORDS)
            .map(|word| {
                let json = Value::from(word).to_string();
                let inner = &json[1..json.len() - 1];
                let line = (word.chars().count() >= MIN_SPOKEN)
                    .then(|| RegexBuilder::new(&regex::escape(inner)).case_insensitive(true).build().ok())
                    .flatten();
                Word { text: word.to_lowercase(), line }
            })
            .collect();
        (!words.is_empty()).then_some(Self(words))
    }

    /// The words that are not in any of the texts.
    fn missing(&self, texts: &[&str]) -> Vec<&Word> {
        let texts: Vec<String> = texts.iter().map(|text| text.to_lowercase()).collect();
        self.0.iter().filter(|word| !texts.iter().any(|text| text.contains(&word.text))).collect()
    }

    pub fn matches(&self, texts: &[&str]) -> bool {
        self.missing(texts).is_empty()
    }
}

/// The part of `text` around `word`, on one line.
fn excerpt(text: &str, word: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = line.to_lowercase();
    // Lower case can have another length, so count characters rather than bytes
    let at = lower.find(word).map_or(0, |at| lower[..at].chars().count());
    let start = at.saturating_sub(BEFORE);
    let rest: String = line.chars().skip(start).collect();
    format!("{}{}", if start > 0 { "…" } else { "" }, agent::shorten(&rest))
}

/// Calls `visit` with the messages that may have one of the words in them.
fn messages(path: &Path, words: &[&Word], turn: &Turn, mut visit: impl FnMut(u64, &str) -> bool) -> Option<()> {
    let may_have = |line: &[u8]| line.is_empty() || words.iter().any(|word| word.line.as_ref().is_some_and(|regex| regex.is_match(line)));
    let said = |items: Vec<Item>| items.into_iter().filter(Item::is_said).map(|item| item.text).collect::<Vec<_>>().join("\n");
    // The first line after the next search began ends this one
    let wanted = |line: &[u8]| turn.is_over() || may_have(line);
    transcript::each(path, wanted, |at, items| !turn.is_over() && visit(at, &said(items)))
}

/// Whether all of the words were said, with the first place and an excerpt from there.
fn heard(path: &Path, words: &[&Word], turn: &Turn) -> Option<(u64, String)> {
    if words.iter().any(|word| word.line.is_none()) {
        return None;
    }
    let mut missing = words.to_vec();
    let mut found = None;
    messages(path, words, turn, |at, text| {
        let lower = text.to_lowercase();
        missing.retain(|word| {
            let is_said = lower.contains(&word.text);
            if is_said && found.is_none() {
                found = Some((at, excerpt(text, &word.text)));
            }
            !is_said
        });
        !missing.is_empty()
    });
    found.filter(|_| missing.is_empty())
}

/// The messages with all of the words in them.
pub fn places(query: &Query, path: &Path, turn: &Turn, max: usize) -> Vec<(u64, String)> {
    let words: Vec<&Word> = query.0.iter().collect();
    let mut found = Vec::new();
    messages(path, &words, turn, |at, text| {
        if query.matches(&[text]) {
            found.push((at, excerpt(text, &words[0].text)));
        }
        found.len() < max
    });
    found
}

/// A saved conversation, of which the title may have to be read first.
#[derive(Clone)]
pub struct Candidate {
    pub id: String,
    pub cwd: String,
    pub modified: u64,
    pub transcript: PathBuf,
    pub title: Option<String>,
    /// Started by a program, as far as that is known without the title.
    pub automatic: bool,
}

pub struct Found {
    /// Of the candidate.
    pub index: usize,
    pub title: String,
    /// What was said and where, when that is why it was found.
    pub excerpt: Option<String>,
    pub at: Option<u64>,
}

/// `work` on each of `all`, by several threads.
pub fn in_parallel<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();
        while let Some((index, one)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|index| Some((index, all.get(index)?))) {
            done.push((index, work(one)));
        }
        done
    };
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..THREADS.min(all.len())).map(|_| scope.spawn(run)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
    });
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Looks through the candidates, the newest first. `title` tells the title, or
/// None for a conversation that is not wanted.
pub fn search(query: &Query, candidates: &[Candidate], title: impl Fn(&Candidate) -> Option<String> + Sync, turn: &Turn, max: usize) -> Vec<Found> {
    let count = AtomicUsize::new(0);
    let look = |index: usize| {
        // In order, so that the newest are there when there are enough
        if turn.is_over() || count.load(Ordering::Relaxed) >= max {
            return None;
        }
        let candidate = &candidates[index];
        let title = title(candidate)?;
        let missing = query.missing(&[&title, &candidate.id]);
        let (at, excerpt) = if missing.is_empty() { (None, None) } else { heard(&candidate.transcript, &missing, turn).map(|(at, text)| (Some(at), Some(text)))? };
        count.fetch_add(1, Ordering::Relaxed);
        Some(Found { index, title, excerpt, at })
    };
    let indices: Vec<usize> = (0..candidates.len()).collect();
    let mut found: Vec<Found> = in_parallel(&indices, |index| look(*index)).into_iter().flatten().collect();
    found.truncate(max);
    found
}

/// The same for the choice of a conversation to go on with.
pub fn saved(query: &Query, candidates: &[Candidate], title: impl Fn(&Candidate) -> Option<String> + Sync, turn: &Turn) -> Vec<SavedSession> {
    search(query, candidates, title, turn, MAX_SESSIONS)
        .into_iter()
        .map(|Found { index, title, excerpt, .. }| SavedSession { id: candidates[index].id.clone(), title, modified: candidates[index].modified, excerpt })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The latest search is the same for all tests, so they take turns.
    static ONE: Mutex<()> = Mutex::new(());

    fn candidates(dir: &Path, transcripts: &[(&str, &str)]) -> Vec<Candidate> {
        let one = |(n, (title, lines)): (usize, &(&str, &str))| {
            let transcript = dir.join(n.to_string());
            std::fs::write(&transcript, lines).unwrap();
            Candidate { id: format!("{n}1234567-89ab"), cwd: String::new(), modified: 0, transcript, title: Some(title.to_string()), automatic: false }
        };
        transcripts.iter().enumerate().map(one).collect()
    }

    fn found(text: &str, transcripts: &[(&str, &str)]) -> Vec<(String, Option<String>)> {
        let _one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let query = Query::new(text).unwrap();
        search(&query, &candidates(dir.path(), transcripts), |one| one.title.clone(), &Turn::new(), 9).into_iter().map(|session| (session.title, session.excerpt)).collect()
    }

    const CLAUDE: &str = r#"{"type":"user","message":{"role":"user","content":"中継サーバーの \"設計\" を書いて"}}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Noise で暗号化します"},{"type":"tool_use","input":{"command":"grep 秘密"}}]}}
{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"道具の出力"}]}}
{"type":"user","isMeta":true,"message":{"role":"user","content":"覚え書き"}}"#;
    const CODEX: &str = r##"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md 規約"},{"type":"input_text","text":"在庫を数えて"}]}}
{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"内部の指示"}]}}"##;

    #[test]
    fn finds_titles_ids_and_what_was_said() {
        let all = [("題名 A", CLAUDE), ("Title B", CODEX)];
        assert_eq!(found("title", &all), [("Title B".into(), None)]);
        assert_eq!(found("01234567-89", &all), [("題名 A".into(), None)]);
        assert_eq!(found("noise", &all), [("題名 A".into(), Some("Noise で暗号化します".into()))]);
        assert_eq!(found("在庫", &all), [("Title B".into(), Some("在庫を数えて".into()))]);
        assert_eq!(found("\"設計\"", &all).len(), 1);
        // All of the words, wherever they are
        assert_eq!(found("題名 中継 NOISE", &all).len(), 1);
        assert!(found("中継 在庫", &all).is_empty());
    }

    #[test]
    fn leaves_out_what_nobody_said() {
        let all = [("a", CLAUDE), ("b", CODEX)];
        for text in ["秘密", "道具", "覚え書き", "規約", "内部", "tool_use"] {
            assert!(found(text, &all).is_empty(), "{text}");
        }
    }

    #[test]
    fn stops_for_the_next_search() {
        let _one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let all = candidates(dir.path(), &[("a", CLAUDE)]);
        let turn = Turn::new();
        let _next = Turn::new();
        assert!(search(&Query::new("a").unwrap(), &all, |one| one.title.clone(), &turn, 9).is_empty());
        assert!(places(&Query::new("noise").unwrap(), &all[0].transcript, &turn, 9).is_empty());
        assert_eq!(places(&Query::new("NOISE 暗号").unwrap(), &all[0].transcript, &Turn::new(), 9).len(), 1);
        assert!(Query::new("  ").is_none());
    }

    #[test]
    fn shows_the_text_around_the_word() {
        let text = format!("{}ここが\n目印です", "あ".repeat(50));
        assert_eq!(excerpt(&text, "目印"), format!("…{}ここが 目印です", "あ".repeat(8)));
    }
}
