//! Finds saved conversations by words in their title, their id, or what was said.
//!
//! Transcripts add up to gigabytes, so they are read by several threads, a line
//! at a time, and only the lines with a word in them are taken apart.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use regex::bytes::{Regex, RegexBuilder};
use serde_json::Value;

use crate::agent::{self, MAX_SESSIONS, SavedSession};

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

/// What a person or an agent said in a line of a transcript, of Claude Code or of Codex.
fn spoken(line: &Value) -> Option<String> {
    let message = [&line["message"], &line["payload"]].into_iter().find(|message| message.is_object())?;
    if line["isMeta"] == true || !matches!(message["role"].as_str(), Some("user" | "assistant")) {
        return None;
    }
    let is_said = |text: &&str| !text.trim_start().starts_with(['<', '#']) || message["role"] == "assistant";
    let text = match &message["content"] {
        Value::String(text) => Some(text.as_str()).filter(is_said)?.to_string(),
        Value::Array(parts) => parts.iter().filter_map(|part| part["text"].as_str()).filter(is_said).collect::<Vec<_>>().join("\n"),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// Whether all of the words were said, with an excerpt around one of them.
fn heard(path: &Path, mut words: Vec<&Word>, turn: &Turn) -> Option<String> {
    if words.iter().any(|word| word.line.is_none()) {
        return None;
    }
    let mut reader = BufReader::with_capacity(1 << 20, File::open(path).ok()?);
    let mut line = Vec::new();
    let mut found = None;
    while !turn.is_over() {
        line.clear();
        if reader.read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        if !words.iter().any(|word| word.line.as_ref().is_some_and(|regex| regex.is_match(&line))) {
            continue;
        }
        let Some(text) = serde_json::from_slice(&line).ok().as_ref().and_then(spoken) else { continue };
        let lower = text.to_lowercase();
        words.retain(|word| {
            let is_said = lower.contains(&word.text);
            if is_said && found.is_none() {
                found = Some(excerpt(&text, &word.text));
            }
            !is_said
        });
        if words.is_empty() {
            return found;
        }
    }
    None
}

/// The transcript of a conversation, of which the title may have to be read first.
pub struct Candidate {
    pub id: String,
    pub modified: u64,
    pub transcript: PathBuf,
    pub title: Option<String>,
}

/// Looks through the candidates, the newest first. `title` reads a missing title,
/// or tells that a person did not hold the conversation.
pub fn search(query: &Query, candidates: &[Candidate], title: impl Fn(&Path) -> Option<String> + Sync, turn: &Turn) -> Vec<SavedSession> {
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<(usize, SavedSession)>> = Mutex::default();
    let lock = || found.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let look = |candidate: &Candidate| {
        let title = candidate.title.clone().or_else(|| title(&candidate.transcript))?;
        let missing = query.missing(&[&title, &candidate.id]);
        let excerpt = if missing.is_empty() { None } else { Some(heard(&candidate.transcript, missing, turn)?) };
        Some(SavedSession { id: candidate.id.clone(), title, modified: candidate.modified, excerpt })
    };
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                // In order, so that the newest are there when there are enough
                while !turn.is_over() && lock().len() < MAX_SESSIONS {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(candidate) = candidates.get(index) else { break };
                    if let Some(session) = look(candidate) {
                        lock().push((index, session));
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    found.sort_by_key(|(index, _)| *index);
    found.truncate(MAX_SESSIONS);
    found.into_iter().map(|(_, session)| session).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The latest search is the same for all tests, so they take turns.
    static ONE: Mutex<()> = Mutex::new(());

    fn candidates(dir: &Path, transcripts: &[(&str, &str)]) -> Vec<Candidate> {
        let one = |(n, (title, lines)): (usize, &(&str, &str))| {
            let transcript = dir.join(n.to_string());
            std::fs::write(&transcript, lines).unwrap();
            Candidate { id: format!("{n}1234567-89ab"), modified: 0, transcript, title: Some(title.to_string()) }
        };
        transcripts.iter().enumerate().map(one).collect()
    }

    fn found(text: &str, transcripts: &[(&str, &str)]) -> Vec<(String, Option<String>)> {
        let _one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let query = Query::new(text).unwrap();
        search(&query, &candidates(dir.path(), transcripts), |_| None, &Turn::new()).into_iter().map(|session| (session.title, session.excerpt)).collect()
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
        assert!(search(&Query::new("a").unwrap(), &all, |_| None, &turn).is_empty());
        assert!(Query::new("  ").is_none());
    }

    #[test]
    fn shows_the_text_around_the_word() {
        let text = format!("{}ここが\n目印です", "あ".repeat(50));
        assert_eq!(excerpt(&text, "目印"), format!("…{}ここが 目印です", "あ".repeat(8)));
    }
}
