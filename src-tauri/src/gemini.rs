//! Launching Gemini in the Antigravity CLI (`agy`), and bringing its conversation back.
//!
//! `agy` chooses the id of a conversation itself, and names it in its log. Each
//! terminal gets a log of its own, from which the id is read before the next start.

use std::path::{Path, PathBuf};

use portable_pty::CommandBuilder;
use rusqlite::Connection;

use crate::agent::{self, AgentLaunch, MAX_SESSIONS, SavedSession};
use crate::session_search::Query;

/// Precedes the id whenever the CLI shows another conversation.
const LOG_MARK: &str = "Streaming conversation ";

fn data_dir() -> Option<PathBuf> {
    agent::home_dir().map(|home| home.join(".gemini").join("antigravity-cli"))
}

fn log_file(launch: &AgentLaunch, state_dir: &Path) -> PathBuf {
    state_dir.join(format!("{}.log", launch.uid))
}

/// The conversation a terminal is in now, which `/clear` and the like may have changed.
fn current_session(launch: &AgentLaunch, state_dir: &Path) -> Option<String> {
    let log = std::fs::read(log_file(launch, state_dir)).unwrap_or_default();
    let logged = String::from_utf8_lossy(&log)
        .rsplit(LOG_MARK)
        .map(|rest| rest.chars().take(36).collect::<String>())
        .find(|id| agent::is_uuid(id));
    let noted = || std::fs::read_to_string(state_dir.join(&launch.uid)).ok();
    logged.or_else(noted).or_else(|| Some(launch.session_id.clone())).filter(|id| agent::is_uuid(id))
}

fn build_args(launch: &AgentLaunch, log: &Path, session: Option<&str>) -> Vec<String> {
    // The shared server would write what happens here to a log of its own
    let mut args = vec!["--no-server".to_string(), "--log-file".to_string(), log.to_string_lossy().into_owned()];
    args.extend(agent::flags(&[
        ("--conversation", session.unwrap_or_default()),
        ("--model", &launch.model),
        ("--effort", &launch.effort),
        ("--mode", &launch.permission_mode),
    ]));
    args.extend(agent::add_dir_flags(launch));
    args.extend(agent::split_args(&launch.extra_args));
    args
}

pub fn command(launch: &AgentLaunch, state_dir: &Path) -> Result<CommandBuilder, String> {
    std::fs::create_dir_all(state_dir).map_err(|e| e.to_string())?;
    let session = current_session(launch, state_dir);
    let log = log_file(launch, state_dir);
    if let Some(id) = &session {
        std::fs::write(state_dir.join(&launch.uid), id).map_err(|e| e.to_string())?;
    }
    // Emptied so that it does not grow with every start; the id is noted above
    std::fs::write(&log, "").map_err(|e| e.to_string())?;
    let saved = session.filter(|id| {
        data_dir().is_some_and(|dir| dir.join("conversations").join(format!("{id}.db")).is_file())
    });
    agent::program("agy", build_args(launch, &log, saved.as_deref()))
}

/// What was said is not saved in a form that can be read, so only the title and id are searched.
fn list_sessions(database: &Connection, cwd: &Path, open: &[String], query: Option<&Query>) -> rusqlite::Result<Vec<SavedSession>> {
    let mut statement = database.prepare(
        "SELECT conversation_id, coalesce(nullif(title, ''), preview), workspace_uris,
                CAST(strftime('%s', last_modified_time) AS INTEGER)
         FROM conversation_summaries WHERE non_top_level = 0 AND app_data_dir = 'antigravity-cli'
         ORDER BY last_modified_time DESC",
    )?;
    let found = statement.query_map([], |row| {
        let title: String = row.get(1)?;
        let folders: String = row.get(2)?;
        let seconds: Option<i64> = row.get(3)?;
        let session = SavedSession {
            id: row.get(0)?,
            title: agent::shorten(&title),
            modified: seconds.unwrap_or(0).max(0) as u64 * 1000,
            excerpt: None,
        };
        Ok((session, folders))
    })?;
    let in_cwd = |folders: &str| {
        serde_json::from_str::<Vec<String>>(folders).unwrap_or_default().iter().any(|uri| {
            url::Url::parse(uri).ok().and_then(|url| url.to_file_path().ok()).is_some_and(|folder| folder == cwd)
        })
    };
    Ok(found
        .flatten()
        .filter(|(session, folders)| {
            agent::is_uuid(&session.id) && !session.title.is_empty() && !open.contains(&session.id) && in_cwd(folders)
        })
        .map(|(session, _)| session)
        .filter(|session| query.is_none_or(|query| query.matches(&[&session.title, &session.id])))
        .take(MAX_SESSIONS)
        .collect())
}

pub fn saved_sessions(cwd: &Path, open: &[&AgentLaunch], state_dir: &Path, query: Option<&Query>) -> Vec<SavedSession> {
    let open: Vec<String> = open.iter().filter_map(|launch| current_session(launch, state_dir)).collect();
    data_dir()
        .and_then(|dir| agent::open_database(&dir.join("conversation_summaries.db")))
        .and_then(|database| list_sessions(&database, cwd, &open, query).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const NEXT: &str = "11234567-89ab-cdef-0123-456789abcdef";

    #[test]
    fn builds_arguments_from_the_settings() {
        let launch = AgentLaunch {
            model: "gemini-4-carbon-high".into(),
            effort: "high".into(),
            permission_mode: "plan".into(),
            add_dirs: "/a b".into(),
            extra_args: "--sandbox".into(),
            ..Default::default()
        };
        assert_eq!(
            build_args(&launch, Path::new("x.log"), Some(ID)),
            [
                "--no-server", "--log-file", "x.log", "--conversation", ID, "--model", "gemini-4-carbon-high",
                "--effort", "high", "--mode", "plan", "--add-dir", "/a b", "--sandbox",
            ]
        );
        assert_eq!(build_args(&AgentLaunch::default(), Path::new("x.log"), None), ["--no-server", "--log-file", "x.log"]);
    }

    #[test]
    fn follows_the_conversation_named_last_in_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let launch = AgentLaunch { uid: ID.into(), ..Default::default() };
        let current = || current_session(&launch, dir.path());
        assert_eq!(current(), None);
        let log = log_file(&launch, dir.path());
        std::fs::write(&log, format!("I1 a.go:1] {LOG_MARK}{ID}\nI1 b.go:2] {LOG_MARK}{NEXT}\nI1 {LOG_MARK}for x\n")).unwrap();
        assert_eq!(current().as_deref(), Some(NEXT));
        // Starting empties the log, but not what was learnt from it
        command(&launch, dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "");
        assert_eq!(current().as_deref(), Some(NEXT));
    }

    #[test]
    fn lists_the_conversations_of_a_folder() {
        let database = Connection::open_in_memory().unwrap();
        database
            .execute_batch(
                "CREATE TABLE conversation_summaries (conversation_id, title, preview, workspace_uris, last_modified_time, non_top_level, app_data_dir)",
            )
            .unwrap();
        let cwd = std::env::temp_dir().join("My 仕事");
        let here = serde_json::json!([url::Url::from_file_path(&cwd).unwrap().as_str()]).to_string();
        let id = |n: u32| format!("{n:08}-89ab-cdef-0123-456789abcdef");
        for (n, title, folders, nested, app) in [
            (1, "", here.as_str(), 0, "antigravity-cli"),
            (2, "Fix  it", &here, 0, "antigravity-cli"),
            (3, "nested", &here, 1, "antigravity-cli"),
            (4, "elsewhere", "[\"file:///x\"]", 0, "antigravity-cli"),
            (5, "of the editor", &here, 0, "antigravity"),
            (6, "open", &here, 0, "antigravity-cli"),
        ] {
            database
                .execute(
                    "INSERT INTO conversation_summaries VALUES (?1, ?2, 'first words', ?3, ?4, ?5, ?6)",
                    (id(n), title, folders, format!("1970-01-01 00:00:0{n}.5+00:00"), nested, app),
                )
                .unwrap();
        }
        let found = list_sessions(&database, &cwd, &[id(6)], None).unwrap();
        let titles: Vec<_> = found.iter().map(|session| (session.title.as_str(), session.modified)).collect();
        assert_eq!(titles, [("Fix it", 2000), ("first words", 1000)]);
        let count = |text: &str| list_sessions(&database, &cwd, &[], Query::new(text).as_ref()).unwrap().len();
        assert_eq!((count("fix"), count(&id(1)), count("nothing")), (1, 1, 0));
    }
}
