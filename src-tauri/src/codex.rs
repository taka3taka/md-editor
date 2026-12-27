//! Launching Codex, and bringing its conversation back.
//!
//! Codex chooses the id of a conversation itself. It is told to show the id in
//! the terminal title, with the name of the conversation, which the terminal passes on. Long titles are cut, so
//! the rest of the id is looked up in the list Codex keeps.

use std::path::{Path, PathBuf};

use portable_pty::CommandBuilder;
use rusqlite::Connection;

use crate::agent::{self, AgentLaunch, MAX_SESSIONS, SavedSession};
use crate::bot;
use crate::session_search::{self, Candidate, Query, Turn};

/// Not a sandbox mode of Codex but a flag of its own.
const APPROVE_FOR_ME: &str = "approve-for-me";

/// The list of conversations. A new layout gets a new number.
fn database() -> Option<Connection> {
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| agent::home_dir().map(|home| home.join(".codex")))?;
    let (_, path) = std::fs::read_dir(home)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let version: u32 = name.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse().ok()?;
            Some((version, entry.path()))
        })
        .max()?;
    agent::open_database(&path)
}

/// The conversation whose id starts with `start`, which must leave only one.
fn find_session(database: &Connection, start: &str) -> Option<String> {
    if start.len() < 23 || !start.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let mut query = database.prepare("SELECT id FROM threads WHERE id LIKE ?1 || '%' LIMIT 2").ok()?;
    let ids: Vec<String> = query.query_map([start], |row| row.get(0)).ok()?.flatten().collect();
    match ids.as_slice() {
        [id] if agent::is_uuid(id) => Some(id.clone()),
        _ => None,
    }
}

/// Whether the conversation was held in `dir`.
pub fn belongs_to(dir: &Path, session_id: &str) -> bool {
    database().is_some_and(|database| belongs(&database, dir, session_id))
}

fn belongs(database: &Connection, dir: &Path, session_id: &str) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let held: Option<String> = database.query_row("SELECT cwd FROM threads WHERE id = ?1", [session_id], |row| row.get(0)).ok();
    held.is_some_and(|held| real(Path::new(&held)) == real(dir))
}

/// The conversations in `cwd` or in every folder, newest first.
fn list_sessions(database: &Connection, cwd: Option<&str>, open: &[&str]) -> rusqlite::Result<Vec<Candidate>> {
    // A person talks to the first two sources, as in the list of `codex resume`; `codex exec` is for programs
    let mut query = database.prepare(
        "SELECT id, coalesce(nullif(name, ''), nullif(title, ''), first_user_message), updated_at, rollout_path, cwd, source FROM threads
         WHERE (?1 IS NULL OR cwd = ?1) AND archived = 0 AND source IN ('cli', 'vscode', 'exec') AND first_user_message <> ''
         ORDER BY updated_at DESC",
    )?;
    let found = query.query_map([cwd], |row| {
        let title: String = row.get(1)?;
        let seconds: i64 = row.get(2)?;
        let transcript: String = row.get(3)?;
        let source: String = row.get(5)?;
        Ok(Candidate {
            id: row.get(0)?,
            cwd: row.get(4)?,
            title: Some(agent::shorten(&title)),
            modified: seconds.max(0) as u64 * 1000,
            transcript: transcript.into(),
            automatic: source == "exec",
        })
    })?;
    Ok(found
        .flatten()
        .filter(|session| agent::is_uuid(&session.id) && !open.iter().any(|start| session.id.starts_with(start)))
        .collect())
}

pub fn all_sessions(cwd: Option<&str>) -> Vec<Candidate> {
    database().and_then(|database| list_sessions(&database, cwd, &[]).ok()).unwrap_or_default()
}

/// The transcript as it was named at first. An old one is compressed and has another ending.
pub fn transcript(id: &str) -> Option<PathBuf> {
    let path: String = database()?.query_row("SELECT rollout_path FROM threads WHERE id = ?1", [id], |row| row.get(0)).ok()?;
    Some(path.into())
}

pub fn saved_sessions(cwd: &Path, open: &[&AgentLaunch], query: Option<&Query>, turn: &Turn) -> Vec<SavedSession> {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let cwd = cwd.to_string_lossy();
    let open: Vec<&str> = open.iter().map(|launch| launch.session_id.as_str()).filter(|id| !id.is_empty()).collect();
    let all: Vec<Candidate> = database()
        .and_then(|database| list_sessions(&database, Some(cwd.strip_prefix(r"\\?\").unwrap_or(&cwd)), &open).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|session| !session.automatic)
        .collect();
    match query {
        None => all
            .into_iter()
            .take(MAX_SESSIONS)
            .map(|Candidate { id, modified, title, .. }| SavedSession { id, title: title.unwrap_or_default(), modified, excerpt: None })
            .collect(),
        Some(query) => session_search::saved(query, &all, |session| session.title.clone(), turn),
    }
}

fn build_args(launch: &AgentLaunch, session: Option<&str>) -> Vec<String> {
    let mut args = Vec::new();
    if session.is_some() {
        args.push("resume".to_string());
    }
    // The shared server would keep the settings of the terminal that started it
    args.extend(["--no-daemon", "-c", "tui.terminal_title=[\"thread-id\",\"thread-title\"]"].map(String::from));
    args.extend(agent::flags(&[("--model", &launch.model)]));
    if !launch.effort.trim().is_empty() {
        args.extend(["-c".to_string(), format!("model_reasoning_effort={}", serde_json::json!(launch.effort.trim()))]);
    }
    if launch.permission_mode == APPROVE_FOR_ME {
        args.push("--approve-for-me".to_string());
    } else {
        args.extend(agent::flags(&[("--sandbox", &launch.permission_mode)]));
    }
    args.extend(agent::add_dir_flags(launch));
    if let Some(home) = &launch.bot_home {
        args.extend(bot::codex_args(home, launch));
    }
    args.extend(agent::split_args(&launch.extra_args));
    args.extend(session.map(String::from));
    args.extend(Some(launch.prompt.clone()).filter(|prompt| !prompt.is_empty()));
    args
}

pub fn command(launch: &AgentLaunch) -> Result<CommandBuilder, String> {
    // Nothing is saved until something was said, so there may be nothing to resume
    let session = database().and_then(|database| find_session(&database, &launch.session_id));
    agent::program("codex", build_args(launch, session.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01a2b42e-c301-7e71-924c-009ddacf3052";

    fn threads(rows: &[(&str, &str, &str, &str, i64)]) -> Connection {
        let database = Connection::open_in_memory().unwrap();
        database
            .execute_batch("CREATE TABLE threads (id, cwd, source, name, title, first_user_message, updated_at, rollout_path DEFAULT '', archived DEFAULT 0)")
            .unwrap();
        for (id, cwd, source, name, at) in rows {
            database
                .execute(
                    "INSERT INTO threads (id, cwd, source, name, title, first_user_message, updated_at) VALUES (?1, ?2, ?3, ?4, 'a  long\ntitle', 'hi', ?5)",
                    (id, cwd, source, name, at),
                )
                .unwrap();
        }
        database
    }

    #[test]
    fn a_conversation_of_another_folder_belongs_there() {
        let database = threads(&[(ID, "/no/mine", "cli", "", 1)]);
        assert!(belongs(&database, Path::new("/no/mine"), ID));
        assert!(!belongs(&database, Path::new("/no/other"), ID));
        assert!(!belongs(&database, Path::new("/no/mine"), "unknown"));
    }

    #[test]
    fn builds_arguments_from_the_settings() {
        let title = "tui.terminal_title=[\"thread-id\",\"thread-title\"]";
        let mut launch = AgentLaunch {
            model: "gpt-6-luna".into(),
            effort: "low".into(),
            permission_mode: "read-only".into(),
            add_dirs: "/a b\n".into(),
            extra_args: "--search".into(),
            system_prompt: "not for Codex".into(),
            ..Default::default()
        };
        assert_eq!(
            build_args(&launch, Some(ID)),
            [
                "resume", "--no-daemon", "-c", title, "--model", "gpt-6-luna", "-c", "model_reasoning_effort=\"low\"",
                "--sandbox", "read-only", "--add-dir", "/a b", "--search", ID,
            ]
        );
        launch = AgentLaunch { permission_mode: APPROVE_FOR_ME.into(), ..Default::default() };
        assert_eq!(build_args(&launch, None), ["--no-daemon", "-c", title, "--approve-for-me"]);
    }

    #[test]
    fn completes_an_id_that_was_cut() {
        let other = "01a2b42e-c301-7e71-924c-119ddacf3052";
        let database = threads(&[(ID, "/w", "cli", "", 1), (other, "/w", "cli", "", 1)]);
        assert_eq!(find_session(&database, &ID[..29]).as_deref(), Some(ID));
        assert_eq!(find_session(&database, ID).as_deref(), Some(ID));
        // Shared by both, unknown, too short, or not an id
        for start in [&ID[..24], "01a2b42e-c301-7e71-924c-229dd", &ID[..8], "", "%%%%%%%%%%%%%%%%%%%%%%%%%"] {
            assert_eq!(find_session(&database, start), None);
        }
    }

    #[test]
    fn lists_the_conversations_a_person_held() {
        let id = |n: u32| format!("{n:08}-89ab-cdef-0123-456789abcdef");
        let ids: Vec<String> = (1..=5).map(id).collect();
        let database = threads(&[
            (&ids[0], "/w", "cli", "", 1),
            (&ids[1], "/w", "vscode", "Mine", 2),
            (&ids[2], "/w", "exec", "", 3),
            (&ids[3], "/other", "cli", "", 4),
            (&ids[4], "/w", "cli", "open", 5),
        ]);
        let found = list_sessions(&database, Some("/w"), &[&ids[4][..29]]).unwrap();
        assert_eq!(found.iter().map(|session| session.automatic).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(list_sessions(&database, None, &[]).unwrap().len(), 5);
        let found: Vec<_> = found.into_iter().filter(|session| !session.automatic).collect();
        let found: Vec<_> = found.iter().map(|session| (&session.id, session.title.as_deref(), session.modified)).collect();
        assert_eq!(found, [(&ids[1], Some("Mine"), 2000), (&ids[0], Some("a long title"), 1000)]);
    }
}
