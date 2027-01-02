//! The AI agents that run in a built-in terminal: what they have in common.
//! What sets each one apart is in `claude`, `codex` and `gemini`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use portable_pty::CommandBuilder;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use crate::session_search::{Query, Turn};
use crate::{bot::{self, BotHome}, claude, codex, gemini};

pub const MAX_SESSIONS: usize = 50;

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    #[default]
    Claude,
    Codex,
    /// The Antigravity CLI, `agy`.
    Gemini,
}

/// The settings of one agent terminal. An agent ignores the ones it has no use for.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentLaunch {
    pub kind: AgentKind,
    /// Identifies the terminal across restarts.
    pub uid: String,
    /// The conversation. For Codex it may be only the start of the id.
    pub session_id: String,
    pub model: String,
    pub effort: String,
    pub permission_mode: String,
    pub name: String,
    /// Let the Claude app on a phone follow and steer the session.
    pub remote_control: bool,
    /// One folder per line.
    pub add_dirs: String,
    /// Also load the CLAUDE.md files of those folders.
    pub add_dirs_memory: bool,
    pub system_prompt: String,
    pub extra_args: String,
    /// The bot whose conversation this is, if it is one. `bot` fills in the rest.
    pub bot: String,
    #[serde(skip)]
    pub bot_home: Option<BotHome>,
    /// Said to the agent as it starts.
    #[serde(skip)]
    pub prompt: String,
    /// The same, but only as long as the conversation is empty. Only for Claude Code.
    pub first_prompt: String,
}

/// A conversation an agent saved earlier.
#[derive(Debug, PartialEq, Serialize)]
pub struct SavedSession {
    pub id: String,
    pub title: String,
    /// Milliseconds since 1970.
    pub modified: u64,
    /// What was said, when that is why it was found.
    pub excerpt: Option<String>,
}

/// Ids are used in file names and arguments.
pub fn is_uuid(value: &str) -> bool {
    value.len() == 36 && value.char_indices().all(|(at, c)| if matches!(at, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// One line, short enough for a list.
pub fn shorten(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
}

/// `flag value` for every setting that was filled in.
pub fn flags(settings: &[(&str, &str)]) -> Vec<String> {
    settings
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .flat_map(|(flag, value)| [flag.to_string(), value.trim().to_string()])
        .collect()
}

pub fn add_dir_flags(launch: &AgentLaunch) -> Vec<String> {
    flags(&launch.add_dirs.lines().map(|dir| ("--add-dir", dir)).collect::<Vec<_>>())
}

/// Split the free-form arguments on spaces, keeping "quoted text" together.
pub fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            started = true;
        } else if c.is_whitespace() && !quoted {
            if started {
                args.push(std::mem::take(&mut current));
                started = false;
            }
        } else {
            current.push(c);
            started = true;
        }
    }
    if started {
        args.push(current);
    }
    args
}

/// Open the database of another program without ever changing it.
pub fn open_database(path: &Path) -> Option<Connection> {
    let database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    database.busy_timeout(Duration::from_secs(1)).ok()?;
    // Reading needs a file next to it when it has a write-ahead log, which is gone while nobody uses it
    if database.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(())).is_ok() {
        return Some(database);
    }
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    if !path.is_file() || Path::new(&log).exists() {
        return None;
    }
    // Then nothing is missing from the file itself
    let mut address = url::Url::from_file_path(path).ok()?;
    address.set_query(Some("immutable=1"));
    Connection::open_with_flags(address.as_str(), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI).ok()
}

#[cfg(windows)]
pub fn program(name: &str, args: Vec<String>) -> Result<CommandBuilder, String> {
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>());
    let local = home_dir().map(|home| home.join(".local").join("bin"));
    // Only the native executable: a .cmd shim would let cmd.exe reinterpret the arguments.
    let file = format!("{name}.exe");
    let exe = on_path
        .chain(local)
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
        .ok_or(format!("{file} was not found. Install the native version."))?;
    let mut command = CommandBuilder::new(exe);
    command.args(args);
    Ok(command)
}

#[cfg(not(windows))]
pub fn program(name: &str, args: Vec<String>) -> Result<CommandBuilder, String> {
    // A login shell, because apps started from the desktop lack the user's PATH.
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let mut command = CommandBuilder::new(shell);
    command.args(["-l", "-c", "exec \"$0\" \"$@\"", name]);
    command.args(args);
    command.env("TERM", "xterm-256color");
    Ok(command)
}

/// Where an agent leaves a file when it asks the user something. Only Claude Code tells.
pub fn question_file(launch: &AgentLaunch, state_dir: &Path) -> Option<PathBuf> {
    let tells = launch.kind == AgentKind::Claude && is_uuid(&launch.uid);
    tells.then(|| claude::ask_file(&state_dir.join("claude-sessions"), &launch.uid))
}

/// The command for one agent terminal. `state_dir` holds what the app remembers about each.
pub fn command(launch: &AgentLaunch, state_dir: &Path) -> Result<CommandBuilder, String> {
    if !is_uuid(&launch.uid) {
        return Err("Invalid terminal".to_string());
    }
    let mut command = match launch.kind {
        AgentKind::Claude => claude::command(launch, &state_dir.join("claude-sessions")),
        AgentKind::Codex => codex::command(launch),
        AgentKind::Gemini => gemini::command(launch, &state_dir.join("gemini-sessions")),
    }?;
    if let Some(home) = &launch.bot_home {
        bot::environment(home, &mut command);
    }
    Ok(command)
}

/// The conversations saved for `cwd`, newest first, without the ones in the
/// `open` terminals. With a query only those that match, however old.
pub fn saved_sessions(kind: AgentKind, cwd: &Path, open: &[AgentLaunch], state_dir: &Path, query: Option<&Query>) -> Vec<SavedSession> {
    let turn = Turn::new();
    let open: Vec<&AgentLaunch> = open.iter().filter(|launch| launch.kind == kind && is_uuid(&launch.uid)).collect();
    match kind {
        AgentKind::Claude => claude::saved_sessions(cwd, &open, &state_dir.join("claude-sessions"), query, &turn),
        AgentKind::Codex => codex::saved_sessions(cwd, &open, query, &turn),
        AgentKind::Gemini => gemini::saved_sessions(cwd, &open, &state_dir.join("gemini-sessions"), query, &turn),
    }
}
