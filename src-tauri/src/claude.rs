//! Launching Claude Code in a built-in terminal, and bringing its session back.
//!
//! The app chooses the session id when it starts `claude`, so the same
//! conversation can be resumed after a restart. Commands such as `/clear` move
//! to a new id, so a SessionStart hook (this executable, run with
//! `--cc-session-hook`) records the current one in a small file per terminal.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};

const HOOK_FLAG: &str = "--cc-session-hook";
const ADD_DIRS_MEMORY: &str = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD";

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaudeLaunch {
    /// Identifies the terminal across restarts.
    pub uid: String,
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
}

/// Both ids are used in file names and arguments.
fn is_uuid(value: &str) -> bool {
    value.len() == 36 && value.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Split the free-form arguments on spaces, keeping "quoted text" together.
fn split_args(text: &str) -> Vec<String> {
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

fn build_args(launch: &ClaudeLaunch, session_id: &str, resume: bool, settings: Option<String>) -> Vec<String> {
    let mut args = Vec::new();
    if launch.remote_control {
        // The flag takes an optional name, so another flag must follow it directly.
        args.push("--remote-control".to_string());
        if !launch.name.trim().is_empty() {
            args.push(launch.name.trim().to_string());
        }
    }
    args.push(if resume { "--resume" } else { "--session-id" }.to_string());
    args.push(session_id.to_string());
    for (flag, value) in [
        ("--model", &launch.model),
        ("--effort", &launch.effort),
        ("--permission-mode", &launch.permission_mode),
        ("--name", &launch.name),
        ("--append-system-prompt", &launch.system_prompt),
    ] {
        if !value.trim().is_empty() {
            args.push(flag.to_string());
            args.push(value.trim().to_string());
        }
    }
    for dir in launch.add_dirs.lines().map(str::trim).filter(|d| !d.is_empty()) {
        args.push("--add-dir".to_string());
        args.push(dir.to_string());
    }
    if let Some(settings) = settings {
        args.push("--settings".to_string());
        args.push(settings);
    }
    args.extend(split_args(&launch.extra_args));
    args
}

fn config_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| {
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(|home| PathBuf::from(home).join(".claude"))
    })
}

/// A conversation can only be resumed once something was said in it.
fn has_transcript(config: &Path, session_id: &str) -> bool {
    std::fs::read_dir(config.join("projects")).is_ok_and(|projects| {
        projects
            .flatten()
            .any(|project| project.path().join(format!("{session_id}.jsonl")).is_file())
    })
}

/// A conversation Claude Code saved earlier.
#[derive(Debug, Serialize)]
pub struct SavedSession {
    pub id: String,
    pub title: String,
    /// Milliseconds since 1970.
    pub modified: u64,
}

/// Transcripts reach hundreds of megabytes, so only their ends are read.
const PEEK: u64 = 64 * 1024;
const MAX_SESSIONS: usize = 50;

/// Where Claude Code keeps the transcripts of the conversations in `cwd`.
fn transcript_dir(config: &Path, cwd: &Path) -> Option<PathBuf> {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let path = cwd.to_string_lossy();
    // Windows prefixes canonical paths with \\?\
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let name: String = path
        .encode_utf16()
        .map(|unit| char::from_u32(unit.into()).filter(char::is_ascii_alphanumeric).unwrap_or('-'))
        .collect();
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

/// What to call a conversation, or None for one that a person did not hold.
fn session_title(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut lines = peek(&mut file, true);
    let entrypoint = |lines: &[serde_json::Value]| {
        lines.iter().rev().find_map(|line| line["entrypoint"].as_str().map(str::to_string))
    };
    // Runs of `claude -p` and of programs built on the SDK
    let mut started_by = entrypoint(&lines);
    if started_by.is_none() {
        lines.splice(0..0, peek(&mut file, false));
        started_by = entrypoint(&lines);
    }
    if started_by.is_some_and(|name| name.starts_with("sdk")) {
        return None;
    }
    [("custom-title", "customTitle"), ("ai-title", "aiTitle"), ("last-prompt", "lastPrompt")]
        .into_iter()
        .find_map(|(kind, key)| {
            let text = lines.iter().rev().filter(|line| line["type"] == kind).find_map(|line| line[key].as_str())?;
            let title: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
            (!title.is_empty()).then_some(title)
        })
}

fn list_sessions(dir: &Path, skip: &[String]) -> Vec<SavedSession> {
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
        .filter_map(|(modified, id, path)| {
            let modified = modified.duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64);
            Some(SavedSession { title: session_title(&path)?, id, modified })
        })
        .take(MAX_SESSIONS)
        .collect()
}

/// The conversations saved for `cwd`, newest first, without the ones in the `open` terminals.
pub fn saved_sessions(cwd: &Path, open: &[ClaudeLaunch], state_dir: &Path) -> Vec<SavedSession> {
    let skip: Vec<String> = open
        .iter()
        .filter(|launch| is_uuid(&launch.uid))
        .map(|launch| current_session(launch, state_dir))
        .collect();
    config_dir()
        .and_then(|config| transcript_dir(&config, cwd))
        .map(|dir| list_sessions(&dir, &skip))
        .unwrap_or_default()
}

/// The conversation a terminal is in now, which `/clear` and the like may have changed.
fn current_session(launch: &ClaudeLaunch, state_dir: &Path) -> String {
    std::fs::read_to_string(state_dir.join(&launch.uid))
        .ok()
        .map(|id| id.trim().to_string())
        .filter(|id| is_uuid(id))
        .unwrap_or_else(|| launch.session_id.clone())
}

/// Settings that make Claude Code report its current session id to `file`.
fn hook_settings(file: &Path) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(
        serde_json::json!({
            "hooks": { "SessionStart": [{ "hooks": [{
                "type": "command",
                "command": exe.to_string_lossy(),
                "args": [HOOK_FLAG, file.to_string_lossy()],
            }] }] }
        })
        .to_string(),
    )
}

#[cfg(windows)]
fn program(args: Vec<String>) -> Result<CommandBuilder, String> {
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>());
    let local = std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".local").join("bin"));
    // Only the native executable: a .cmd shim would let cmd.exe reinterpret the arguments.
    let exe = on_path
        .chain(local)
        .map(|dir| dir.join("claude.exe"))
        .find(|path| path.is_file())
        .ok_or("claude.exe was not found. Install the native version of Claude Code.")?;
    let mut command = CommandBuilder::new(exe);
    command.args(args);
    Ok(command)
}

#[cfg(not(windows))]
fn program(args: Vec<String>) -> Result<CommandBuilder, String> {
    // A login shell, because apps started from the desktop lack the user's PATH.
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let mut command = CommandBuilder::new(shell);
    command.args(["-l", "-c", "exec claude \"$@\"", "claude"]);
    command.args(args);
    command.env("TERM", "xterm-256color");
    Ok(command)
}

/// The command for one Claude Code terminal. `state_dir` holds the id files.
pub fn command(launch: &ClaudeLaunch, state_dir: &Path) -> Result<CommandBuilder, String> {
    if !is_uuid(&launch.uid) || !is_uuid(&launch.session_id) {
        return Err("Invalid Claude Code session".to_string());
    }
    std::fs::create_dir_all(state_dir).map_err(|e| e.to_string())?;
    let file = state_dir.join(&launch.uid);
    let current = current_session(launch, state_dir);
    let resume = config_dir().is_some_and(|config| has_transcript(&config, &current));
    let mut command = program(build_args(launch, &current, resume, hook_settings(&file)))?;
    // Markers of a surrounding Claude Code must not leak into the new one.
    for name in [
        "CLAUDECODE",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_SSE_PORT",
    ] {
        command.env_remove(name);
    }
    // Claude Code has no flag for this
    if launch.add_dirs_memory {
        command.env(ADD_DIRS_MEMORY, "1");
    }
    Ok(command)
}

/// Run as the SessionStart hook when asked to; returns false for a normal start.
pub fn run_session_hook() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|flag| flag != HOOK_FLAG) {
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
        let launch = ClaudeLaunch {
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
        assert_eq!(build_args(&ClaudeLaunch::default(), ID, true, None), ["--resume", ID]);
    }

    #[test]
    fn remote_control_never_swallows_the_extra_arguments() {
        let mut launch = ClaudeLaunch { remote_control: true, extra_args: "hello".into(), ..Default::default() };
        assert_eq!(build_args(&launch, ID, true, None), ["--remote-control", "--resume", ID, "hello"]);
        launch.name = " my work ".into();
        assert_eq!(
            build_args(&launch, ID, false, None),
            ["--remote-control", "my work", "--session-id", ID, "--name", "my work", "hello"]
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn reads_the_memory_of_added_folders_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let mut launch = ClaudeLaunch { uid: ID.into(), session_id: ID.into(), ..Default::default() };
        let value = |launch: &ClaudeLaunch| {
            command(launch, dir.path()).unwrap().get_env(ADD_DIRS_MEMORY).map(|v| v.to_os_string())
        };
        assert_eq!(value(&launch), std::env::var_os(ADD_DIRS_MEMORY));
        launch.add_dirs_memory = true;
        assert_eq!(value(&launch), Some("1".into()));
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
}
