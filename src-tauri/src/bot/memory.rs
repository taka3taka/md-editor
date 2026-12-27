//! Guards the memory of a bot. A conversation that writes back an old copy of
//! `MEMORY.md` would drop what another one added, so facts that vanish while an
//! agent works come back. Facts are removed for good by the user, in the
//! editor, or with a command. Every change is kept, so that it can be undone.

use std::path::Path;

use rusqlite::{OptionalExtension, Result, params};
use serde::Serialize;

use super::Bot;
use super::context::missing;
use super::folder::Folder;
use super::store::Store;

const FILE: &str = "MEMORY.md";
/// A larger file is not touched, as it was not read to its end.
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_ENTRIES: u32 = 1000;
/// The editor saves by itself while the user types; that is one change.
const ONE_EDIT_SECONDS: i64 = 600;
const HIDDEN: &str = "- （秘密らしい内容のため、伏せています）";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cause {
    Bot,
    Run,
    Owner,
    Forget,
    Undo,
}

impl Cause {
    fn name(self) -> &'static str {
        match self {
            Self::Bot => "bot",
            Self::Run => "run",
            Self::Owner => "owner",
            Self::Forget => "forget",
            Self::Undo => "undo",
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: i64,
    pub cause: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Vanished, and brought back.
    pub restored: Vec<String>,
    /// Something in it looks like a password or key.
    pub secret: bool,
    pub at: i64,
}

fn read(home: &Path) -> Option<String> {
    let content = Folder::open(home, &[]).and_then(|folder| folder.read(FILE, MAX_BYTES)).unwrap_or_default();
    ((content.len() as u64) < MAX_BYTES).then(|| String::from_utf8_lossy(&content).into_owned())
}

fn write(home: &Path, text: &str) -> std::io::Result<()> {
    Folder::open(home, &[])?.write(FILE, format!("{}\n", text.trim_end()).as_bytes())
}

pub fn is_fact(line: &str) -> bool {
    line.starts_with("- ") && line.len() > 2
}

fn facts(lines: Vec<&str>) -> Vec<String> {
    lines.into_iter().filter(|line| is_fact(line)).map(str::to_string).collect()
}

/// What a fact says, without its date.
fn said(fact: &str) -> &str {
    let text = fact.trim().trim_start_matches("- ").trim();
    let dated = text.get(..10).is_some_and(|date| date.char_indices().all(|(at, c)| if matches!(at, 4 | 7) { c == '-' } else { c.is_ascii_digit() }));
    if dated { text[10..].trim() } else { text }
}

fn looks_secret(line: &str) -> bool {
    let lower = line.to_lowercase();
    let named = ["password", "passwd", "パスワード", "api key", "apikey", "api_key", "secret", "token", "トークン", "秘密鍵", "暗証番号"];
    // With a value, not only the word
    let valued = lower.contains([':', '=', '：', 'は']) && lower.split(|c: char| !c.is_ascii_graphic()).any(|word| {
        // Not a name such as 1Password
        word.len() >= 6 && word.chars().any(|c| c.is_ascii_digit()) && !named.iter().any(|name| word.contains(name))
    });
    let shaped = ["sk-", "ghp_", "github_pat_", "akia", "xoxb-", "xoxp-", "-----begin", "eyj"];
    (valued && named.iter().any(|name| lower.contains(name)))
        || lower.split(|c: char| c.is_whitespace() || "\"'`（）()「」:=".contains(c)).any(|word| word.len() >= 16 && shaped.iter().any(|start| word.starts_with(start)))
}

/// Put `lines` back where they were in `before`, next to the line that preceded them.
fn put_back(now: &str, before: &str, lines: &[String]) -> String {
    let mut result: Vec<&str> = now.lines().collect();
    let mut left: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut last: Option<&str> = None;
    for line in before.lines() {
        if let Some(at) = left.iter().position(|other| *other == line) {
            left.swap_remove(at);
            let after = last.and_then(|last| result.iter().position(|other| *other == last)).map(|at| at + 1);
            let at = after.or_else(|| result.iter().position(|line| is_fact(line))).unwrap_or(result.len());
            result.insert(at, line);
        }
        // Below a heading there is an empty line first
        if is_fact(line) {
            last = Some(line);
        }
    }
    // Not known where: on top, as the newest
    for line in left {
        let at = result.iter().position(|line| is_fact(line)).unwrap_or(result.len());
        result.insert(at, line);
    }
    result.join("\n")
}

fn without(text: &str, lines: &[String]) -> String {
    let mut left: Vec<&str> = lines.iter().map(String::as_str).collect();
    text.lines()
        .filter(|line| match left.iter().position(|other| other == line) {
            Some(at) => { left.swap_remove(at); false }
            None => true,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// An agent starts to work. `work` tells its conversation from its runs.
pub fn begin(store: &Store, bot: &Bot, home: &Path, work: &str) -> Result<()> {
    // One that was stopped told nothing at its end
    finish(store, bot, home, work, Cause::Bot)?;
    let Some(now) = read(home) else { return Ok(()) };
    store.db().execute("INSERT OR REPLACE INTO memory_bases (bot_id, work, content) VALUES (?1, ?2, ?3)", [&bot.id, work, &now])?;
    Ok(())
}

/// It is done: bring back what vanished, and remember what changed.
pub fn finish(store: &Store, bot: &Bot, home: &Path, work: &str, cause: Cause) -> Result<()> {
    let base: Option<String> =
        store.db().query_row("SELECT content FROM memory_bases WHERE bot_id = ?1 AND work = ?2", [&bot.id, work], |row| row.get(0)).optional()?;
    let (Some(base), Some(mut now)) = (base, read(home)) else { return Ok(()) };
    let lost = facts(missing(&now, &base));
    if !lost.is_empty() {
        let whole = put_back(&now, &base, &lost);
        if write(home, &whole).is_ok() {
            now = whole;
        }
    }
    store.db().execute("DELETE FROM memory_bases WHERE bot_id = ?1 AND work = ?2", [&bot.id, work])?;
    let added = facts(missing(&base, &now));
    // Others at work did not lose these, they never had them
    for_bases(store, bot, |content| put_back(content, "", &facts(missing(content, &added.join("\n")))))?;
    record(store, bot, cause, added, facts(missing(&now, &base)), lost)
}

/// The same for runs that were cut off together with the app.
pub fn finish_runs(store: &Store, bot: &Bot, home: &Path) -> Result<()> {
    let mut query = store.db().prepare("SELECT work FROM memory_bases WHERE bot_id = ?1 AND work LIKE 'run-%'")?;
    let works: Vec<String> = query.query_map([&bot.id], |row| row.get(0))?.collect::<Result<_>>()?;
    works.into_iter().try_for_each(|work| finish(store, bot, home, &work, Cause::Run))
}

fn for_bases(store: &Store, bot: &Bot, change: impl Fn(&str) -> String) -> Result<()> {
    let mut query = store.db().prepare("SELECT work, content FROM memory_bases WHERE bot_id = ?1")?;
    let bases: Vec<(String, String)> = query.query_map([&bot.id], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_>>()?;
    for (work, content) in bases {
        store.db().execute("UPDATE memory_bases SET content = ?3 WHERE bot_id = ?1 AND work = ?2", params![bot.id, work, change(&content)])?;
    }
    Ok(())
}

fn record(store: &Store, bot: &Bot, cause: Cause, added: Vec<String>, removed: Vec<String>, restored: Vec<String>) -> Result<()> {
    if added.is_empty() && removed.is_empty() && restored.is_empty() {
        return Ok(());
    }
    let secret = added.iter().any(|line| looks_secret(line));
    let kept = |lines: Vec<String>| -> String {
        let lines: Vec<String> = lines.into_iter().map(|line| if looks_secret(&line) { HIDDEN.into() } else { line }).collect();
        serde_json::json!(lines).to_string()
    };
    store.db().execute(
        "INSERT INTO memory_history (bot_id, cause, added, removed, restored, secret) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![bot.id, cause.name(), kept(added), kept(removed), kept(restored), secret],
    )?;
    store.db().execute(
        "DELETE FROM memory_history WHERE bot_id = ?1 AND id NOT IN (SELECT id FROM memory_history WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2)",
        params![bot.id, MAX_ENTRIES],
    )?;
    Ok(())
}

/// The user changed the file, in the editor.
pub fn saved_by_owner(store: &Store, bot: &Bot, before: &str, after: &str) -> Result<()> {
    let (mut added, mut removed) = (facts(missing(before, after)), facts(missing(after, before)));
    for_bases(store, bot, |content| {
        let content = without(content, &removed);
        let new = facts(missing(&content, &added.join("\n")));
        put_back(&content, "", &new)
    })?;
    // Goes on with the change that was just made
    let last: Option<(i64, String, String)> = store
        .db()
        .query_row(
            "SELECT id, added, removed FROM memory_history WHERE id = (SELECT max(id) FROM memory_history WHERE bot_id = ?1)
             AND cause = 'owner' AND secret = 0 AND at > unixepoch() - ?2",
            params![bot.id, ONE_EDIT_SECONDS],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((id, old_added, old_removed)) = last {
        let lines = |json: &str| serde_json::from_str::<Vec<String>>(json).unwrap_or_default();
        let (old_added, old_removed) = (lines(&old_added), lines(&old_removed));
        // What was typed halfway and changed again was never really there
        let text = |lines: &[String]| lines.join("\n");
        let still = facts(missing(&text(&removed), &text(&old_added)));
        let gone = facts(missing(&text(&added), &text(&old_removed)));
        let new_removed = facts(missing(&text(&old_added), &text(&removed)));
        let new_added = facts(missing(&text(&old_removed), &text(&added)));
        added = [still, new_added].concat();
        removed = [gone, new_removed].concat();
        store.db().execute("DELETE FROM memory_history WHERE id = ?1", [id])?;
    }
    record(store, bot, Cause::Owner, added, removed, Vec::new())
}

/// Remove the one fact that `words` name. Tells what it was.
pub fn forget(store: &Store, bot: &Bot, home: &Path, words: &str) -> std::result::Result<String, String> {
    let now = read(home).ok_or("MEMORY.md が大きすぎます。")?;
    let wanted = said(words);
    if wanted.is_empty() {
        return Err("--fact に、消したい行の言葉を書いてください。".into());
    }
    let all: Vec<&str> = now.lines().filter(|line| is_fact(line)).collect();
    let same: Vec<&str> = all.iter().copied().filter(|line| said(line) == wanted).collect();
    let found = if same.is_empty() { all.into_iter().filter(|line| line.contains(wanted)).collect() } else { same };
    let line = match found.as_slice() {
        [] => return Err("その言葉を含む行は MEMORY.md にありません。".into()),
        [line, rest @ ..] if rest.iter().all(|other| other == line) => line.to_string(),
        many => return Err(format!("{} 行が当てはまります。1 行に決まるように、行の言葉をそのまま書いてください。", many.len())),
    };
    let gone = [line.clone()];
    write(home, &without(&now, &gone)).map_err(|e| e.to_string())?;
    let done = for_bases(store, bot, |content| without(content, &gone)).and_then(|()| record(store, bot, Cause::Forget, Vec::new(), gone.to_vec(), Vec::new()));
    done.map_err(|e| e.to_string())?;
    Ok(line)
}

pub fn history(store: &Store, bot: &str, max: u32) -> Result<Vec<Change>> {
    let mut query = store.db().prepare("SELECT id, cause, added, removed, restored, secret, at FROM memory_history WHERE bot_id = ?1 ORDER BY id DESC LIMIT ?2")?;
    let lines = |row: &rusqlite::Row, at: usize| -> Result<Vec<String>> { Ok(serde_json::from_str(&row.get::<_, String>(at)?).unwrap_or_default()) };
    query
        .query_map(params![bot, max], |row| {
            Ok(Change { id: row.get(0)?, cause: row.get(1)?, added: lines(row, 2)?, removed: lines(row, 3)?, restored: lines(row, 4)?, secret: row.get(5)?, at: row.get(6)? })
        })?
        .collect()
}

/// Take back one change, as far as its lines were not changed since.
pub fn undo(store: &Store, bot: &Bot, home: &Path, id: i64) -> std::result::Result<(), String> {
    let change = history(store, &bot.id, MAX_ENTRIES).map_err(|e| e.to_string())?.into_iter().find(|change| change.id == id).ok_or("deleted")?;
    let now = read(home).ok_or("tooLarge")?;
    let hidden = |line: &String| line != HIDDEN;
    let gone: Vec<String> = change.added.into_iter().filter(hidden).filter(|line| now.lines().any(|other| other == line)).collect();
    let back: Vec<String> = change.removed.into_iter().filter(hidden).filter(|line| !now.lines().any(|other| other == line)).collect();
    if gone.is_empty() && back.is_empty() {
        return Err("nothingToUndo".into());
    }
    let turned = |text: &str| put_back(&without(text, &gone), "", &back);
    write(home, &turned(&now)).map_err(|e| e.to_string())?;
    for_bases(store, bot, turned).and_then(|()| record(store, bot, Cause::Undo, back.clone(), gone.clone(), Vec::new())).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(text: &str) -> (tempfile::TempDir, Store, Bot) {
        let dir = tempfile::tempdir().unwrap();
        let bot = Bot { id: "a".into(), ..Default::default() };
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.add(&bot).unwrap();
        std::fs::write(dir.path().join(FILE), text).unwrap();
        (dir, store, bot)
    }

    const START: &str = "# 記憶\n\n- 2026-12-02 b\n- 2026-12-01 a\n";

    #[test]
    fn what_vanishes_comes_back_to_its_place() {
        let (dir, store, bot) = setup(START);
        let file = dir.path().join(FILE);
        begin(&store, &bot, dir.path(), "chat").unwrap();
        std::fs::write(&file, "# 記憶\n\n- 2026-12-03 c\n- 2026-12-01 a\n").unwrap();
        finish(&store, &bot, dir.path(), "chat", Cause::Bot).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        for line in ["c", "b", "a"] {
            assert_eq!(text.matches(&format!(" {line}\n")).count(), 1, "{text}");
        }
        assert_eq!(text, "# 記憶\n\n- 2026-12-02 b\n- 2026-12-03 c\n- 2026-12-01 a\n");
        let [change] = history(&store, "a", 9).unwrap().try_into().unwrap();
        assert_eq!((change.added, change.removed, change.restored), (vec!["- 2026-12-03 c".to_string()], vec![], vec!["- 2026-12-02 b".to_string()]));

        // Even when the whole file is gone, or the answer was stopped
        begin(&store, &bot, dir.path(), "chat").unwrap();
        std::fs::remove_file(&file).unwrap();
        begin(&store, &bot, dir.path(), "chat").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().filter(|line| is_fact(line)).count(), 3);
    }

    #[test]
    fn what_is_removed_on_purpose_stays_away() {
        let (dir, store, bot) = setup(START);
        let file = dir.path().join(FILE);
        begin(&store, &bot, dir.path(), "chat").unwrap();
        assert_eq!(forget(&store, &bot, dir.path(), "b").unwrap(), "- 2026-12-02 b");
        let before = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, "# 記憶\n\n").unwrap();
        saved_by_owner(&store, &bot, &before, "# 記憶\n\n").unwrap();
        finish(&store, &bot, dir.path(), "chat", Cause::Bot).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("- 2026"));
        assert!(forget(&store, &bot, dir.path(), "b").is_err());
    }

    #[test]
    fn a_word_has_to_name_one_fact() {
        let (dir, store, bot) = setup("- 2026-12-02 猫が好き\n- 2026-12-01 猫\n- 犬\n");
        assert!(forget(&store, &bot, dir.path(), "きらい").is_err());
        assert!(forget(&store, &bot, dir.path(), " ").is_err());
        assert_eq!(forget(&store, &bot, dir.path(), "- 猫").unwrap(), "- 2026-12-01 猫");
        assert_eq!(forget(&store, &bot, dir.path(), "好き").unwrap(), "- 2026-12-02 猫が好き");
    }

    #[test]
    fn two_at_work_keep_what_the_other_added() {
        let (dir, store, bot) = setup(START);
        let file = dir.path().join(FILE);
        begin(&store, &bot, dir.path(), "chat").unwrap();
        begin(&store, &bot, dir.path(), "run").unwrap();
        std::fs::write(&file, format!("{START}- run\n")).unwrap();
        finish(&store, &bot, dir.path(), "run", Cause::Run).unwrap();
        // The conversation writes the copy it had read before
        std::fs::write(&file, format!("{START}- chat\n")).unwrap();
        finish(&store, &bot, dir.path(), "chat", Cause::Bot).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("- run\n") && text.contains("- chat\n"), "{text}");
    }

    #[test]
    fn a_run_that_was_cut_off_loses_nothing() {
        let (dir, store, bot) = setup(START);
        begin(&store, &bot, dir.path(), "run-1").unwrap();
        std::fs::write(dir.path().join(FILE), "# 記憶\n").unwrap();
        finish_runs(&store, &bot, dir.path()).unwrap();
        assert_eq!(history(&store, "a", 9).unwrap()[0].restored.len(), 2);
    }

    #[test]
    fn undoes_a_change_but_not_what_came_later() {
        let (dir, store, bot) = setup(START);
        let file = dir.path().join(FILE);
        saved_by_owner(&store, &bot, START, "- new\n- 2026-12-01 a\n").unwrap();
        std::fs::write(&file, "- later\n- new\n- 2026-12-01 a\n").unwrap();
        let id = history(&store, "a", 1).unwrap()[0].id;
        undo(&store, &bot, dir.path(), id).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("- later") && text.contains("b\n") && !text.contains("- new"), "{text}");
        assert_eq!(undo(&store, &bot, dir.path(), id).unwrap_err(), "nothingToUndo");
    }

    #[test]
    fn typing_is_one_change() {
        let (_dir, store, bot) = setup("");
        saved_by_owner(&store, &bot, "- a\n- b\n", "- a\n- b\n- ne\n").unwrap();
        saved_by_owner(&store, &bot, "- a\n- b\n- ne\n", "- a\n- new\n").unwrap();
        let [change] = history(&store, "a", 9).unwrap().try_into().unwrap();
        assert_eq!((change.added, change.removed), (vec!["- new".to_string()], vec!["- b".to_string()]));
    }

    #[test]
    fn secrets_are_not_kept_twice() {
        for line in ["- パスワードは hunter22", "- API key: abc123def", "- 鍵 sk-abcdefghijklmnop1234", "- ghp_0123456789abcdefghij"] {
            assert!(looks_secret(line), "{line}");
        }
        for line in ["- パスワードの管理は 1Password", "- トークン数を減らす", "- 2026-12-01 会議は 10:30 から", "- task-0123456789abcdef を直す"] {
            assert!(!looks_secret(line), "{line}");
        }
        let (_dir, store, bot) = setup("");
        saved_by_owner(&store, &bot, "", "- パスワードは hunter22\n").unwrap();
        let change = &history(&store, "a", 1).unwrap()[0];
        assert!(change.secret && change.added == [HIDDEN]);
    }
}
