//! The conversations of all agents in all folders, to look through and to read.
//! The app names a conversation by its id only, never by a file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::agent::{self, AgentKind};
use crate::session_search::{self, Candidate, Query, Turn};
use crate::transcript::{self, Page};
use crate::{claude, codex, gemini};

const MAX_FOUND: usize = 100;
const MAX_PLACES: usize = 500;

#[derive(Debug, Serialize)]
pub struct Project {
    pub cwd: String,
    /// Conversations a person held, and runs a program started.
    pub held: usize,
    pub automatic: usize,
    /// Milliseconds since 1970, of the last one a person held if there is any.
    pub modified: u64,
}

#[derive(Debug, Serialize)]
pub struct Session {
    pub kind: AgentKind,
    pub id: String,
    pub title: String,
    pub cwd: String,
    pub modified: u64,
    pub automatic: bool,
    pub excerpt: Option<String>,
    /// Where in the conversation it was found.
    pub at: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Sessions {
    pub sessions: Vec<Session>,
    /// Whether the folder is still there, so that a conversation can go on.
    pub exists: bool,
}

#[derive(Debug, Serialize)]
pub struct Place {
    pub at: u64,
    pub excerpt: String,
}

fn candidates(kind: AgentKind, cwd: Option<&str>) -> Vec<Candidate> {
    match kind {
        AgentKind::Claude => claude::all_sessions(cwd.map(Path::new)),
        AgentKind::Codex => codex::all_sessions(cwd),
        AgentKind::Gemini => gemini::all_sessions(cwd.map(Path::new)),
    }
}

/// Reads what is missing about a conversation. None for one in which nothing was said.
fn describe(candidate: &Candidate) -> Option<(String, bool)> {
    match &candidate.title {
        Some(title) => Some((title.clone(), candidate.automatic)),
        None => claude::about(&candidate.transcript, candidate.modified).and_then(|about| Some((about.title?, about.automatic))),
    }
}

/// All conversations with something in them, in the given order.
fn sessions(kind: AgentKind, cwd: Option<&str>) -> Vec<Session> {
    let all = candidates(kind, cwd);
    let described = session_search::in_parallel(&all, describe);
    all.into_iter()
        .zip(described)
        .filter_map(|(Candidate { id, cwd, modified, .. }, about)| {
            let (title, automatic) = about?;
            Some(Session { kind, id, title, cwd, modified, automatic, excerpt: None, at: None })
        })
        .collect()
}

fn projects(kind: AgentKind) -> Vec<Project> {
    let mut found: HashMap<String, (Project, u64)> = HashMap::new();
    for session in sessions(kind, None) {
        let new = || (Project { cwd: session.cwd.clone(), held: 0, automatic: 0, modified: 0 }, 0);
        let (project, last_run) = found.entry(session.cwd.clone()).or_insert_with(new);
        let (count, last) = if session.automatic { (&mut project.automatic, last_run) } else { (&mut project.held, &mut project.modified) };
        *count += 1;
        *last = session.modified.max(*last);
    }
    let mut projects: Vec<Project> = found
        .into_values()
        .map(|(project, last_run)| if project.held == 0 { Project { modified: last_run, ..project } } else { project })
        .collect();
    projects.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.cwd.cmp(&b.cwd)));
    projects
}

fn search(kinds: &[AgentKind], cwd: Option<&str>, query: &Query, automatic: bool, turn: &Turn) -> Vec<Session> {
    let mut all: Vec<(AgentKind, Candidate)> =
        kinds.iter().flat_map(|kind| candidates(*kind, cwd).into_iter().map(|candidate| (*kind, candidate))).collect();
    all.sort_by_key(|(_, candidate)| std::cmp::Reverse(candidate.modified));
    let (kinds, all): (Vec<AgentKind>, Vec<Candidate>) = all.into_iter().unzip();
    let title = |candidate: &Candidate| describe(candidate).filter(|(_, runs)| automatic || !runs).map(|(title, _)| title);
    session_search::search(query, &all, title, turn, MAX_FOUND)
        .into_iter()
        .map(|found| {
            let candidate = &all[found.index];
            Session {
                kind: kinds[found.index],
                id: candidate.id.clone(),
                title: found.title,
                cwd: candidate.cwd.clone(),
                modified: candidate.modified,
                automatic: describe(candidate).is_some_and(|(_, runs)| runs),
                excerpt: found.excerpt,
                at: found.at,
            }
        })
        .collect()
}

fn transcript_of(kind: AgentKind, id: &str) -> Option<PathBuf> {
    if !agent::is_uuid(id) {
        return None;
    }
    match kind {
        AgentKind::Claude => claude::find_transcript(id),
        AgentKind::Codex => codex::transcript(id),
        AgentKind::Gemini => gemini::transcript(id),
    }
}

async fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn history_projects(kind: AgentKind) -> Result<Vec<Project>, String> {
    in_background(move || projects(kind)).await
}

#[tauri::command]
pub async fn history_sessions(kind: AgentKind, cwd: String) -> Result<Sessions, String> {
    in_background(move || Sessions { exists: Path::new(&cwd).is_dir(), sessions: sessions(kind, Some(&cwd)) }).await
}

/// The conversations with all of the words, in one folder or in all of them.
#[tauri::command]
pub async fn history_search(kinds: Vec<AgentKind>, cwd: Option<String>, search: String, automatic: bool) -> Result<Vec<Session>, String> {
    let turn = Turn::new();
    in_background(move || match Query::new(&search) {
        Some(query) => self::search(&kinds, cwd.as_deref(), &query, automatic, &turn),
        None => Vec::new(),
    })
    .await
}

/// A part of a conversation: see `transcript::page`.
#[tauri::command]
pub async fn history_page(kind: AgentKind, id: String, before: Option<u64>, after: Option<u64>) -> Result<Page, String> {
    let page = in_background(move || transcript::page(&transcript_of(kind, &id)?, before, after)).await?;
    page.ok_or("The conversation could not be read".to_string())
}

/// The messages of a conversation with all of the words in them.
#[tauri::command]
pub async fn history_find(kind: AgentKind, id: String, search: String) -> Result<Vec<Place>, String> {
    let turn = Turn::new();
    in_background(move || {
        let query = Query::new(&search)?;
        let found = session_search::places(&query, &transcript_of(kind, &id)?, &turn, MAX_PLACES);
        Some(found.into_iter().map(|(at, excerpt)| Place { at, excerpt }).collect())
    })
    .await
    .map(Option::unwrap_or_default)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks at the real conversations on this computer. Prints numbers only:
    /// `SEARCH=… cargo test --release measures_the_history -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn measures_the_history() {
        let time = |name: &str, work: &mut dyn FnMut() -> String| {
            let begin = std::time::Instant::now();
            let result = work();
            println!("{name}: {result} in {:?}", begin.elapsed());
        };
        let query = Query::new(&std::env::var("SEARCH").unwrap()).unwrap();
        for kind in [AgentKind::Claude, AgentKind::Codex, AgentKind::Gemini] {
            for _ in 0..2 {
                time(&format!("{kind:?} projects"), &mut || {
                    let all = projects(kind);
                    format!("{} with {} held, {} automatic", all.len(), all.iter().map(|p| p.held).sum::<usize>(), all.iter().map(|p| p.automatic).sum::<usize>())
                });
            }
            time(&format!("{kind:?} search"), &mut || {
                let all = candidates(kind, None);
                let found = session_search::search(&query, &all, |one| describe(one).map(|_| String::new()), &Turn::new(), 9999);
                format!("{} found, {} by what was said", found.len(), found.iter().filter(|session| session.at.is_some()).count())
            });
            let all = sessions(kind, None);
            time(&format!("{kind:?} last pages of 200"), &mut || {
                let read = all.iter().take(200).filter(|session| {
                    let path = transcript_of(kind, &session.id);
                    path.and_then(|path| transcript::page(&path, None, None)).is_some_and(|page| !page.entries.is_empty())
                });
                format!("{} of {} read", read.count(), all.len().min(200))
            });
        }
    }
}
