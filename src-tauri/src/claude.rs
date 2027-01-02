//! Launching Claude Code in a built-in terminal, and bringing its session back.
//!
//! The app chooses the session id when it starts `claude`, so the same
//! conversation can be resumed after a restart. Commands such as `/clear` move
//! to a new id, so a SessionStart hook (this executable, run with
//! `--cc-session-hook`) records the current one in a small file per terminal.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use portable_pty::CommandBuilder;

use crate::agent::{self, AgentLaunch, MAX_SESSIONS, SavedSession, add_dir_flags, is_uuid, split_args};
use crate::bot::{self, BotHome};
use crate::session_search::{self, Candidate, Query, Turn};
use crate::transcript;

/// Markers in the environment of what Claude Code starts.
pub const SURROUNDING: [&str; 5] =
    ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_SSE_PORT"];

const HOOK_FLAG: &str = "--cc-session-hook";
/// The same, when Claude Code asks the user something.
const ASK_FLAG: &str = "--cc-ask-hook";
const ADD_DIRS_MEMORY: &str = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD";

fn build_args(launch: &AgentLaunch, session_id: &str, resume: bool, settings: Option<String>) -> Vec<String> {
    // First, as `--add-dir` would take it for another folder
    let prompt = if resume || !launch.prompt.is_empty() { &launch.prompt } else { &launch.first_prompt };
    let mut args: Vec<String> = Some(prompt.clone()).filter(|prompt| !prompt.is_empty()).into_iter().collect();
    if launch.remote_control {
        // The flag takes an optional name, so another flag must follow it directly.
        args.push("--remote-control".to_string());
        // As the name is optional here, one that starts with a dash would be taken for a flag of its own.
        let name = launch.name.trim();
        if !name.is_empty() && !name.starts_with('-') {
            args.push(name.to_string());
        }
    }
    args.push(if resume { "--resume" } else { "--session-id" }.to_string());
    args.push(session_id.to_string());
    args.extend(agent::flags(&[
        ("--model", &launch.model),
        ("--effort", &launch.effort),
        ("--permission-mode", &launch.permission_mode),
        ("--name", &launch.name),
        ("--append-system-prompt", &launch.system_prompt),
    ]));
    args.extend(add_dir_flags(launch));
    if let Some(settings) = settings {
        args.push("--settings".to_string());
        args.push(settings);
    }
    args.extend(split_args(&launch.extra_args));
    args
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| agent::home_dir().map(|home| home.join(".claude")))
}

/// A conversation can only be resumed once something was said in it.
fn has_transcript(config: &Path, session_id: &str) -> bool {
    std::fs::read_dir(config.join("projects")).is_ok_and(|projects| {
        projects
            .flatten()
            .any(|project| project.path().join(format!("{session_id}.jsonl")).is_file())
    })
}

/// Whether `dir` may go on with the conversation: it was held there, or nowhere yet.
pub fn belongs_to(dir: &Path, session_id: &str) -> bool {
    config_dir().is_some_and(|config| belongs(&config, dir, session_id))
}

fn belongs(config: &Path, dir: &Path, session_id: &str) -> bool {
    transcript_dir(config, dir).is_some_and(|kept| kept.join(format!("{session_id}.jsonl")).is_file()) || !has_transcript(config, session_id)
}

/// Transcripts reach hundreds of megabytes, so only their ends are read.
const PEEK: u64 = 64 * 1024;

fn folder_name(cwd: &str) -> String {
    cwd.encode_utf16().map(|unit| char::from_u32(unit.into()).filter(char::is_ascii_alphanumeric).unwrap_or('-')).collect()
}

/// The folder in which the conversations in `dir` were held. Its name does not
/// tell, but the lines do. A conversation may have moved on to other folders.
fn cwd_of(dir: &Path, sessions: &[Candidate]) -> String {
    let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let is_it = |cwd: &str| {
        let cwd = folder_name(cwd);
        cwd == name || (cwd.len() > 200 && name.starts_with(&cwd[..200]))
    };
    let told = |session: &Candidate| {
        let mut file = File::open(&session.transcript).ok()?;
        [true, false].into_iter().find_map(|from_end| peek(&mut file, from_end).iter().find_map(|line| line["cwd"].as_str().filter(|cwd| is_it(cwd)).map(str::to_string)))
    };
    // The name leads back to the same place, when nothing else is known
    sessions.iter().take(20).find_map(told).unwrap_or(name)
}

/// The conversations in `cwd`, or in every folder.
pub fn all_sessions(cwd: Option<&Path>) -> Vec<Candidate> {
    let Some(config) = config_dir() else { return Vec::new() };
    if let Some(cwd) = cwd {
        let mut sessions = transcript_dir(&config, cwd).map(|dir| transcripts(&dir, &[])).unwrap_or_default();
        sessions.iter_mut().for_each(|session| session.cwd = cwd.to_string_lossy().into_owned());
        return sessions;
    }
    let dirs: Vec<PathBuf> = std::fs::read_dir(config.join("projects")).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    let in_dir = |dir: &PathBuf| {
        let mut sessions = transcripts(dir, &[]);
        let cwd = cwd_of(dir, &sessions);
        sessions.iter_mut().for_each(|session| session.cwd.clone_from(&cwd));
        sessions
    };
    session_search::in_parallel(&dirs, in_dir).into_iter().flatten().collect()
}

pub fn find_transcript(id: &str) -> Option<PathBuf> {
    let projects = std::fs::read_dir(config_dir()?.join("projects")).ok()?;
    projects.flatten().map(|project| project.path().join(format!("{id}.jsonl"))).find(|path| path.is_file())
}

/// Where Claude Code keeps what belongs to the conversations in `cwd`.
pub fn sessions_dir(cwd: &Path) -> Option<PathBuf> {
    transcript_dir(&config_dir()?, cwd)
}

/// Where Claude Code keeps the transcripts of the conversations in `cwd`.
fn transcript_dir(config: &Path, cwd: &Path) -> Option<PathBuf> {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let path = cwd.to_string_lossy();
    // Windows prefixes canonical paths with \\?\
    let name = folder_name(path.strip_prefix(r"\\?\").unwrap_or(&path));
    let projects = config.join("projects");
    if name.len() <= 200 {
        return Some(projects.join(name));
    }
    // Longer names are cut and get a hash
    let prefix = format!("{}-", &name[..200]);
    std::fs::read_dir(projects)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .map(|entry| entry.path())
}

/// The complete JSON lines in the first or last part of a transcript.
fn peek(file: &mut File, from_end: bool) -> Vec<serde_json::Value> {
    let read = |file: &mut File| -> std::io::Result<Vec<u8>> {
        let start = if from_end { file.metadata()?.len().saturating_sub(PEEK) } else { 0 };
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.take(PEEK).read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    // A line cut off at either side is not valid JSON
    read(file)
        .unwrap_or_default()
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice(line).ok())
        .collect()
}

/// What the ends of a transcript tell about a conversation.
#[derive(Clone)]
pub struct About {
    /// None when nothing was said yet.
    pub title: Option<String>,
    /// By `claude -p` or a program built on the SDK.
    pub automatic: bool,
}

/// What was read before, with the time of the file then.
static KNOWN: LazyLock<Mutex<HashMap<PathBuf, (u64, About)>>> = LazyLock::new(Mutex::default);

pub fn about(path: &Path, modified: u64) -> Option<About> {
    let known = || KNOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, about)) = known().get(path).filter(|(then, _)| *then == modified) {
        return Some(about.clone());
    }
    let about = read_about(path)?;
    known().insert(path.to_path_buf(), (modified, about.clone()));
    Some(about)
}

fn read_about(path: &Path) -> Option<About> {
    let mut file = File::open(path).ok()?;
    let entrypoint = |lines: &[serde_json::Value]| lines.iter().rev().find_map(|line| line["entrypoint"].as_str().map(str::to_string));
    let named = |lines: &[serde_json::Value]| {
        [("custom-title", "customTitle"), ("ai-title", "aiTitle"), ("last-prompt", "lastPrompt")].into_iter().find_map(|(kind, key)| {
            let text = lines.iter().rev().filter(|line| line["type"] == kind).find_map(|line| line[key].as_str())?;
            Some(agent::shorten(text)).filter(|title| !title.is_empty())
        })
    };
    let lines = peek(&mut file, true);
    let (mut started_by, mut title) = (entrypoint(&lines), named(&lines));
    if started_by.is_none() || title.is_none() {
        let first = peek(&mut file, false);
        started_by = started_by.or_else(|| entrypoint(&first));
        // Without a name it is called by what was said first
        let said = || transcript::first_said(path).map(|text| agent::shorten(&text));
        title = title.or_else(|| named(&first)).or_else(said);
    }
    Some(About { title, automatic: started_by.is_some_and(|name| name.starts_with("sdk")) })
}

/// What to call a conversation, or None for one that a person did not hold.
fn session_title(session: &Candidate) -> Option<String> {
    about(&session.transcript, session.modified).filter(|about| !about.automatic)?.title
}

/// The transcripts in `dir`, newest first.
fn transcripts(dir: &Path, skip: &[String]) -> Vec<Candidate> {
    let mut files: Vec<(SystemTime, String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let id = path.file_stem()?.to_str()?.to_string();
            let wanted = path.extension().is_some_and(|ext| ext == "jsonl") && is_uuid(&id) && !skip.contains(&id);
            wanted.then_some((entry.metadata().ok()?.modified().ok()?, id, path))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files
        .into_iter()
        .map(|(modified, id, transcript)| {
            let modified = modified.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64);
            Candidate { id, cwd: String::new(), modified, transcript, title: None, automatic: false }
        })
        .collect()
}

fn list_sessions(dir: &Path, skip: &[String]) -> Vec<SavedSession> {
    transcripts(dir, skip)
        .into_iter()
        .filter_map(|session| Some(SavedSession { title: session_title(&session)?, id: session.id, modified: session.modified, excerpt: None }))
        .take(MAX_SESSIONS)
        .collect()
}

pub fn saved_sessions(cwd: &Path, open: &[&AgentLaunch], state_dir: &Path, query: Option<&Query>, turn: &Turn) -> Vec<SavedSession> {
    let skip: Vec<String> = open
        .iter()
        .map(|launch| current_session(launch, state_dir))
        .collect();
    let Some(dir) = config_dir().and_then(|config| transcript_dir(&config, cwd)) else { return Vec::new() };
    match query {
        None => list_sessions(&dir, &skip),
        Some(query) => session_search::saved(query, &transcripts(&dir, &skip), session_title, turn),
    }
}

/// The conversation a terminal is in now, which `/clear` and the like may have changed.
fn current_session(launch: &AgentLaunch, state_dir: &Path) -> String {
    std::fs::read_to_string(state_dir.join(&launch.uid))
        .ok()
        .map(|id| id.trim().to_string())
        .filter(|id| is_uuid(id))
        .unwrap_or_else(|| launch.session_id.clone())
}

/// Is there while a question of Claude Code was not noticed yet.
pub fn ask_file(state_dir: &Path, uid: &str) -> PathBuf {
    state_dir.join(format!("{uid}.asks"))
}

/// Settings that make Claude Code report its current session id to `file`, and
/// touch `asks` when it asks something.
fn hook_settings(file: &Path, asks: &Path, bot: Option<&BotHome>) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let hook = |flag: &str, file: &Path| {
        serde_json::json!([{ "type": "command", "command": exe.to_string_lossy(), "args": [flag, file.to_string_lossy()] }])
    };
    let mut hooks = serde_json::json!({ "SessionStart": [{ "hooks": hook(HOOK_FLAG, file) }] });
    // Only told to a phone, which only the Mac does
    if cfg!(target_os = "macos") {
        hooks["PermissionRequest"] = serde_json::json!([{ "hooks": hook(ASK_FLAG, asks) }]);
        hooks["Notification"] = serde_json::json!([{ "matcher": "permission_prompt", "hooks": hook(ASK_FLAG, asks) }]);
        hooks["PreToolUse"] = serde_json::json!([{ "matcher": "AskUserQuestion", "hooks": hook(ASK_FLAG, asks) }]);
    }
    let mut settings = serde_json::json!({ "hooks": hooks });
    if let Some(home) = bot {
        bot::claude_settings(home, &mut settings);
    }
    Some(settings.to_string())
}

/// The command for one Claude Code terminal. `state_dir` holds the id files.
pub fn command(launch: &AgentLaunch, state_dir: &Path) -> Result<CommandBuilder, String> {
    if !is_uuid(&launch.session_id) {
        return Err("Invalid Claude Code session".to_string());
    }
    std::fs::create_dir_all(state_dir).map_err(|e| e.to_string())?;
    let file = state_dir.join(&launch.uid);
    let current = current_session(launch, state_dir);
    let resume = config_dir().is_some_and(|config| has_transcript(&config, &current));
    let mut command = agent::program("claude", build_args(launch, &current, resume, hook_settings(&file, &ask_file(state_dir, &launch.uid), launch.bot_home.as_ref())))?;
    // Markers of a surrounding Claude Code must not leak into the new one.
    for name in SURROUNDING {
        command.env_remove(name);
    }
    // Claude Code has no flag for this
    if launch.add_dirs_memory {
        command.env(ADD_DIRS_MEMORY, "1");
    }
    Ok(command)
}

/// Run as a hook when asked to; returns false for a normal start.
pub fn run_session_hook() -> bool {
    let mut args = std::env::args_os().skip(1);
    let flag = args.next();
    if flag.as_ref().is_some_and(|flag| flag == ASK_FLAG) {
        // Read to the end, or Claude Code fails to write it. No output, which could answer the question
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        if let Some(file) = args.next() {
            let _ = std::fs::write(file, "");
        }
        return true;
    }
    if flag.is_none_or(|flag| flag != HOOK_FLAG) {
        return false;
    }
    let mut input = String::new();
    if let (Some(file), Ok(_)) = (args.next(), std::io::stdin().read_to_string(&mut input)) {
        let id = serde_json::from_str::<serde_json::Value>(&input)
            .ok()
            .and_then(|event| event["session_id"].as_str().map(str::to_string));
        if let Some(id) = id.filter(|id| is_uuid(id)) {
            let _ = std::fs::write(file, id);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";

    #[test]
    fn builds_arguments_from_the_settings() {
        let launch = AgentLaunch {
            model: "opus".into(),
            permission_mode: "plan".into(),
            system_prompt: "短く答える".into(),
            add_dirs: "C:\\a b\n\n C:\\c ".into(),
            extra_args: "--verbose --name \"my work\"".into(),
            ..Default::default()
        };
        assert_eq!(
            build_args(&launch, ID, false, None),
            [
                "--session-id", ID, "--model", "opus", "--permission-mode", "plan",
                "--append-system-prompt", "短く答える", "--add-dir", "C:\\a b", "--add-dir", "C:\\c",
                "--verbose", "--name", "my work",
            ]
        );
        assert_eq!(build_args(&AgentLaunch::default(), ID, true, None), ["--resume", ID]);
        // What to make is told once
        let make = AgentLaunch { first_prompt: "make it".into(), ..Default::default() };
        assert_eq!(build_args(&make, ID, false, None), ["make it", "--session-id", ID]);
        assert_eq!(build_args(&make, ID, true, None), ["--resume", ID]);
    }

    #[test]
    fn remote_control_never_swallows_the_extra_arguments() {
        let mut launch = AgentLaunch { remote_control: true, extra_args: "hello".into(), ..Default::default() };
        assert_eq!(build_args(&launch, ID, true, None), ["--remote-control", "--resume", ID, "hello"]);
        launch.name = " my work ".into();
        assert_eq!(
            build_args(&launch, ID, false, None),
            ["--remote-control", "my work", "--session-id", ID, "--name", "my work", "hello"]
        );
        launch.name = " --dangerously-skip-permissions".into();
        assert_eq!(build_args(&launch, ID, true, None)[..3], ["--remote-control", "--resume", ID]);
    }

    #[cfg(not(windows))]
    #[test]
    fn reads_the_memory_of_added_folders_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let mut launch = AgentLaunch { uid: ID.into(), session_id: ID.into(), ..Default::default() };
        let value = |launch: &AgentLaunch| {
            command(launch, dir.path()).unwrap().get_env(ADD_DIRS_MEMORY).map(|v| v.to_os_string())
        };
        assert_eq!(value(&launch), std::env::var_os(ADD_DIRS_MEMORY));
        launch.add_dirs_memory = true;
        assert_eq!(value(&launch), Some("1".into()));
    }

    #[test]
    fn a_conversation_of_another_folder_belongs_there() {
        let config = tempfile::tempdir().unwrap();
        let (mine, other) = (config.path().join("mine"), config.path().join("other"));
        for dir in [&mine, &other] {
            std::fs::create_dir(dir).unwrap();
        }
        assert!(belongs(config.path(), &mine, ID));
        let kept = transcript_dir(config.path(), &other).unwrap();
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join(format!("{ID}.jsonl")), "{}").unwrap();
        assert!(!belongs(config.path(), &mine, ID));
        assert!(belongs(config.path(), &other, ID));
    }

    #[test]
    fn resumes_only_when_a_conversation_was_saved() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!has_transcript(dir.path(), ID));
        let project = dir.path().join("projects").join("C--work");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join(format!("{ID}.jsonl")), "{}").unwrap();
        assert!(has_transcript(dir.path(), ID));
    }

    #[test]
    fn lists_the_conversations_a_person_held() {
        let config = tempfile::tempdir().unwrap();
        let cwd = config.path().join("My 仕事.app");
        std::fs::create_dir_all(&cwd).unwrap();
        let dir = transcript_dir(config.path(), &cwd).unwrap();
        assert!(dir.to_string_lossy().ends_with("-My----app"));
        std::fs::create_dir_all(&dir).unwrap();
        let id = |n: u32| format!("{n:08}-89ab-cdef-0123-456789abcdef");
        let save = |n: u32, text: String| {
            let file = File::create(dir.join(format!("{}.jsonl", id(n)))).unwrap();
            std::io::Write::write_all(&mut &file, text.as_bytes()).unwrap();
            file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(n.into())).unwrap();
        };
        let cli = "{\"type\":\"user\",\"entrypoint\":\"cli\"}\n";
        let prompt = "{\"type\":\"last-prompt\",\"lastPrompt\":\"直して\\n  ください\"}\n";
        save(1, format!("{cli}{prompt}"));
        save(2, format!("{cli}{{\"type\":\"ai-title\",\"aiTitle\":\"Fix\"}}\n{prompt}"));
        // The title follows a line longer than what is read
        save(3, format!("{cli}\"{}\"\n{{\"type\":\"custom-title\",\"customTitle\":\"Mine\"}}\n{prompt}", "x".repeat(200_000)));
        save(4, format!("{{\"type\":\"user\",\"entrypoint\":\"sdk-ts\"}}\n{prompt}"));
        save(5, cli.to_string());
        save(6, format!("{cli}{prompt}"));
        let found = list_sessions(&dir, &[id(6)]);
        let titles: Vec<_> = found.iter().map(|session| (session.title.as_str(), session.modified)).collect();
        assert_eq!(titles, [("Mine", 3000), ("Fix", 2000), ("直して ください", 1000)]);
        assert!(list_sessions(&config.path().join("none"), &[]).is_empty());
    }

    #[test]
    fn rejects_ids_that_are_not_uuids() {
        assert!(is_uuid(ID));
        assert!(!is_uuid("../../x"));
    }

    /// Measures a search in the conversations of a real folder:
    /// `SEARCH_DIR=… SEARCH=… cargo test --release measures -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn measures_a_search() {
        let env = |name| std::env::var(name).unwrap();
        for _ in 0..2 {
            let begin = std::time::Instant::now();
            let query = Query::new(&env("SEARCH")).unwrap();
            let found = saved_sessions(Path::new(&env("SEARCH_DIR")), &[], Path::new("/nowhere"), Some(&query), &Turn::new());
            println!("{} found in {:?}", found.len(), begin.elapsed());
        }
    }
}
