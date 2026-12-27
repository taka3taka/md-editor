//! What a run may use. Nobody is there to ask, so it only reads. The agent asks
//! before each tool, and what is not known to read is refused.

use std::path::Path;

use rusqlite::{Result, params};
use serde::{Deserialize, Serialize};

use super::store::Store;
use super::{Bot, check_saved_in};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Use {
    pub tool: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub file: String,
}

/// Neither changes nor sends anything, or only what the agent keeps for itself.
const TOOLS: [&str; 17] = [
    "Read", "Glob", "Grep", "LS", "NotebookRead", "WebSearch", "ToolSearch", "Skill", "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList",
    "TaskGet", "ListMcpResourcesTool", "ReadMcpResourceTool", "list_mcp_resources", "read_mcp_resource",
];
const EDITS: [&str; 3] = ["Edit", "Write", "MultiEdit"];
/// The user may allow these for all runs of a bot. Others could do anything.
const CAN_BE_ALLOWED: [&str; 1] = ["WebFetch"];

const READING: [&str; 13] = ["get", "list", "search", "read", "find", "lookup", "view", "show", "describe", "count", "check", "status", "browse"];
const CHANGING: [&str; 70] = [
    "send", "create", "update", "delete", "remove", "add", "set", "write", "post", "put", "patch", "move", "copy", "reply", "forward", "archive",
    "trash", "mark", "modify", "edit", "insert", "upload", "share", "invite", "accept", "decline", "respond", "execute", "exec", "run", "call",
    "start", "stop", "cancel", "publish", "approve", "merge", "close", "draft", "save", "import", "sync", "enable", "disable", "grant", "revoke",
    "rename", "replace", "clear", "reset", "submit", "subscribe", "unsubscribe", "book", "pay", "buy", "order", "apply", "deploy", "install",
    "click", "type", "navigate", "fetch", "download", "upsert", "append", "label", "assign", "transfer",
];

/// The words of a name like `gmail_searchMessages` or `list-events`.
fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && lower) {
            words.push(String::new());
        }
        lower = c.is_lowercase();
        if c.is_alphanumeric() {
            words.last_mut().expect("never empty").extend(c.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

fn mcp_reads(tool: &str) -> bool {
    let words = words(tool.rsplit("__").next().unwrap_or_default());
    words.iter().any(|word| READING.contains(&word.as_str())) && !words.iter().any(|word| CHANGING.contains(&word.as_str()))
}

/// The words of a command, or none when a shell would do more than run one program.
fn split(command: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in command.trim().chars() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some('"'), '$' | '`' | '\\' | '!') => return None,
            (Some(_), _) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, ' ' | '\t') => words.extend(word.take()),
            (None, ';' | '&' | '|' | '<' | '>' | '$' | '`' | '\\' | '(' | ')' | '{' | '}' | '#' | '!' | '=' | '\n' | '\r') if c != '=' => return None,
            (None, _) if c.is_control() => return None,
            (None, _) => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    words.extend(word);
    Some(words)
}

const PROGRAMS: [&str; 15] = ["ls", "cat", "head", "tail", "wc", "grep", "egrep", "fgrep", "pwd", "date", "stat", "du", "df", "which", "basename"];
const GIT: [&str; 8] = ["log", "show", "diff", "status", "ls-files", "rev-parse", "blame", "shortlog"];

fn command_reads(words: &[String], own: &Path) -> bool {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let [program, args @ ..] = words.as_slice() else { return false };
    let none = |starts: &[&str]| !args.iter().any(|arg| starts.iter().any(|start| arg.starts_with(start)));
    match *program {
        "mde-bot" | "~/.md-e/bin/mde-bot" => true,
        program if Path::new(program) == own => true,
        "date" => none(&["-s", "--set", "-f"]) && args.iter().all(|arg| arg.starts_with(['+', '-'])),
        program if PROGRAMS.contains(&program) => true,
        // It can run a program on each file
        "rg" => none(&["--pre", "--hostname-bin", "--search-zip", "-z"]),
        "find" => none(&["-exec", "-ok", "-delete", "-fprint", "-fls"]),
        "git" => args.first().is_some_and(|sub| GIT.contains(sub)) && none(&["--output", "--ext-diff", "--textconv", "-O"]),
        "gog" => none(&["-o", "--o", "--download", "--dest", "--force", "-y"]) && gog_reads(args),
        _ => false,
    }
}

/// The Google command line: `gog gmail search …`, `gog gmail thread get …`.
fn gog_reads(args: &[&str]) -> bool {
    const LISTS: [&str; 9] = ["search", "find", "query", "ls", "list", "get", "info", "show", "events"];
    let (service, rest) = match args {
        [service, rest @ ..] => (*service, rest),
        [] => return false,
    };
    let verb = rest.first().copied().unwrap_or_default();
    let deeper = rest.get(1).copied().unwrap_or_default();
    match service {
        "gmail" | "mail" => LISTS.contains(&verb) || (["thread", "threads", "messages", "message", "labels"].contains(&verb) && LISTS.contains(&deeper)),
        "calendar" | "cal" => LISTS.contains(&verb) || ["event", "calendars", "freebusy", "conflicts", "time"].contains(&verb),
        "drive" => LISTS.contains(&verb),
        "ls" | "search" => true,
        _ => false,
    }
}

/// Whether the agent may write the file: its character, its memory and its notes.
fn own_file(root: &Path, home: &Path, file: &str) -> bool {
    let path = Path::new(file);
    let below = path.strip_prefix(home).ok().or_else(|| path.strip_prefix(home.canonicalize().ok()?).ok()).map(|below| below.to_string_lossy().into_owned());
    let Some(below) = below else { return false };
    let known = below == "SOUL.md" || below == "MEMORY.md" || (below.starts_with("memory/") && below.ends_with(".md"));
    known && !below.contains("..") && check_saved_in(root, &home.join(below)).is_ok()
}

/// Whether a run may do this, or why not.
pub fn decide(store: &Store, root: &Path, bot: &Bot, own: &Path, wanted: &Use) -> std::result::Result<(), String> {
    let tool = wanted.tool.as_str();
    let home = root.join(&bot.folder);
    let fine = match tool {
        "Bash" => split(&wanted.command).is_some_and(|words| command_reads(&words, own)),
        // The sandbox of Codex keeps this in the folder of the bot
        "apply_patch" => bot.agent == crate::agent::AgentKind::Codex,
        _ if TOOLS.contains(&tool) => true,
        _ if EDITS.contains(&tool) => own_file(root, &home, &wanted.file),
        _ if tool.starts_with("mcp__") => mcp_reads(tool) || allowed(store, &bot.id, tool).unwrap_or_default(),
        _ if CAN_BE_ALLOWED.contains(&tool) => allowed(store, &bot.id, tool).unwrap_or_default(),
        _ => false,
    };
    if fine {
        return Ok(());
    }
    Err("予定の実行では、読む操作だけができます。やり直さず、必要なら結果に「何をしたかったか」を書いてください。".into())
}

fn allowed(store: &Store, bot: &str, tool: &str) -> Result<bool> {
    store.db().query_row("SELECT EXISTS (SELECT 1 FROM allowed WHERE bot_id = ?1 AND tool = ?2)", [bot, tool], |row| row.get(0))
}

pub fn can_be_allowed(tool: &str) -> bool {
    tool.starts_with("mcp__") || CAN_BE_ALLOWED.contains(&tool)
}

/// The user lets the runs of a bot use a tool, or not any more.
pub fn allow(store: &Store, bot: &str, tool: &str, allow: bool) -> std::result::Result<(), String> {
    if !can_be_allowed(tool) {
        return Err("cannotAllow".into());
    }
    let change = if allow { "INSERT OR IGNORE INTO allowed (bot_id, tool) VALUES (?1, ?2)" } else { "DELETE FROM allowed WHERE bot_id = ?1 AND tool = ?2" };
    store.db().execute(change, [bot, tool]).map(|_| ()).map_err(|e| e.to_string())
}

pub fn all_allowed(store: &Store, bot: &str) -> Result<Vec<String>> {
    store.db().prepare("SELECT tool FROM allowed WHERE bot_id = ?1 ORDER BY tool")?.query_map([bot], |row| row.get(0))?.collect()
}

/// No tool has this name. Asked for before a run, to see that it is refused.
pub const TEST: &str = "mde_test";

/// Kept for the user, who may want to allow it.
pub fn note_denied(store: &Store, bot: &str, wanted: &Use) -> Result<()> {
    if wanted.tool == TEST {
        return Ok(());
    }
    let detail = crate::agent::shorten(if wanted.command.is_empty() { &wanted.file } else { &wanted.command });
    store.db().execute(
        "INSERT OR IGNORE INTO denied (run_id, tool, detail) SELECT id, ?2, ?3 FROM runs WHERE bot_id = ?1 AND status = 'running'
         AND (SELECT count(*) FROM denied WHERE run_id = runs.id) < 50",
        params![bot, wanted.tool.chars().take(200).collect::<String>(), detail],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash(command: &str) -> bool {
        split(command).is_some_and(|words| command_reads(&words, Path::new("/h/.md-e/bin/mde-bot")))
    }

    #[test]
    fn commands_that_read() {
        for command in [
            "ls -la /tmp", "cat 'a b.md'", "rg -n foo src", "git log --oneline -5", "git diff HEAD~1", "find . -name '*.md'", "date +%F",
            "gog gmail search 'is:unread newer_than:1d' --json", "gog gmail thread get 123", "gog calendar events --from today", "gog cal list",
            "mde-bot item add --title 'A & B (1)'", "/h/.md-e/bin/mde-bot item list", "~/.md-e/bin/mde-bot item list", "grep -c 'a|b' x",
        ] {
            assert!(bash(command), "{command}");
        }
    }

    #[test]
    fn commands_that_could_do_more() {
        for command in [
            "", "rm a", "ls; rm a", "ls && rm a", "ls | sh", "cat a > b", "echo $(rm a)", "cat `rm a`", "ls\nrm a", "cat \"$(rm a)\"", "X=1 ls", "./ls", "/tmp/ls",
            "cat <(rm a)", "ls 'a", "git push", "git -c core.pager=x log", "git diff --output=x", "git log --ext-diff", "find . -delete", "find . -exec rm {} +",
            "rg --pre sh x", "date -s 1", "date 0101", "gog gmail send --to a", "gog send --to a", "gog gmail thread modify 1", "gog gmail drafts create", "gog calendar create x",
            "gog gmail attachment 1 2", "gog drive delete x", "gog gmail thread get 1 --download", "gog --force gmail search x", "curl x", "env ls", "xargs ls", "sh -c ls", "mde-botx a",
        ] {
            assert!(!bash(command), "{command}");
        }
    }

    #[test]
    fn mcp_tools_by_their_names() {
        for tool in ["mcp__gmail__search_threads", "mcp__cal__list-events", "mcp__x__getMessage", "mcp__claude_ai_Google_Calendar__list_calendars", "mcp__send_server__get_mail"] {
            assert!(mcp_reads(tool), "{tool}");
        }
        for tool in [
            "mcp__gmail__send_message", "mcp__gmail__create_draft", "mcp__cal__respond_to_event", "mcp__db__execute_sql", "mcp__db__query", "mcp__x__getAndDelete", "mcp__x__search_and_replace",
            "mcp__x__mark_read", "mcp__get__x", "mcp__web__fetch", "mcp__x__", "mcp__x__do",
        ] {
            assert!(!mcp_reads(tool), "{tool}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn writes_only_what_is_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("bots");
        let bot = Bot { id: "a".into(), folder: "a".into(), ..Default::default() };
        let home = root.join("a");
        std::fs::create_dir_all(home.join("memory")).unwrap();
        std::os::unix::fs::symlink(dir.path(), home.join("memory/out")).unwrap();
        let store = Store::open(Path::new(":memory:")).unwrap();
        store.add(&bot).unwrap();
        let may = |tool: &str, file: &str| decide(&store, &root, &bot, Path::new("/x"), &Use { tool: tool.into(), file: file.into(), ..Default::default() }).is_ok();
        let at = |file: &str| home.join(file).to_string_lossy().into_owned();
        assert!(may("Edit", &at("MEMORY.md")) && may("Write", &at("memory/a.md")) && may("Read", "/etc/hosts"));
        for file in ["skills/a/SKILL.md", ".claude/settings.json", "memory/../../b/SOUL.md", "memory/out/x.md", "memory/a.sh", "AGENTS.md"] {
            assert!(!may("Write", &at(file)), "{file}");
        }
        assert!(!may("Write", "/etc/hosts") && !may("Write", "MEMORY.md") && !may("apply_patch", "") && !may("Agent", "") && !may("NotebookEdit", &at("MEMORY.md")));

        // The user can allow some of the others
        assert!(!may("WebFetch", "") && !may("mcp__x__fetch", ""));
        for tool in ["WebFetch", "mcp__x__fetch"] {
            allow(&store, "a", tool, true).unwrap();
            assert!(may(tool, ""));
        }
        assert!(allow(&store, "a", "Bash", true).is_err() && allow(&store, "a", "Write", true).is_err());
        allow(&store, "a", "WebFetch", false).unwrap();
        assert!(!may("WebFetch", ""));
    }
}
