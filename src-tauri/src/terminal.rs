//! Shell sessions for the built-in terminal panel.
//!
//! Each session is a pseudo console (ConPTY on Windows) running the user's
//! shell. Output is streamed to the webview as raw bytes; when the shell exits
//! a JSON `{"exit": code}` message is sent and the session is dropped.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Instant, SystemTime};

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::Manager;

use crate::agent::{self, AgentKind, AgentLaunch, SavedSession};
use crate::last_used::{milliseconds, LastUsed};
use crate::{bot, remote};
use crate::session_search::Query;

struct Session {
    keyboard: Keyboard,
    master: Box<dyn MasterPty + Send>,
    /// In the editor, whatever a phone made of it.
    own_size: (u16, u16),
    phone_size: Option<(u16, u16)>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    /// The shell or agent the terminal was opened with.
    #[cfg_attr(windows, allow(dead_code))]
    pid: Option<u32>,
    last_used: Arc<Mutex<LastUsed>>,
}

/// Writes on a thread of its own: when the program in the terminal does not
/// read, writing waits, and must not hold up the other terminals.
struct Keyboard {
    queue: mpsc::Sender<Vec<u8>>,
    /// Pieces that were not written yet.
    waiting: Arc<AtomicUsize>,
}

impl Keyboard {
    fn new(mut writer: Box<dyn Write + Send>) -> Self {
        let (queue, pieces) = mpsc::channel::<Vec<u8>>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let left = waiting.clone();
        thread::spawn(move || {
            // Ends with the session, which also closes the terminal
            for piece in pieces {
                if writer.write_all(&piece).and_then(|()| writer.flush()).is_err() {
                    break;
                }
                left.fetch_sub(1, Ordering::SeqCst);
            }
        });
        Self { queue, waiting }
    }

    fn write(&self, data: &[u8]) -> Result<(), String> {
        self.waiting.fetch_add(1, Ordering::SeqCst);
        self.queue.send(data.to_vec()).map_err(|e| e.to_string())
    }
}

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn sessions() -> &'static Mutex<HashMap<u32, Session>> {
    static SESSIONS: OnceLock<Mutex<HashMap<u32, Session>>> = OnceLock::new();
    SESSIONS.get_or_init(Default::default)
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 }
}

#[cfg(not(windows))]
fn shell_program() -> String {
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
}

/// Name of the shell that `shell` starts, shown on terminals without a folder.
#[tauri::command]
pub fn terminal_shell_name() -> String {
    #[cfg(windows)]
    {
        "PowerShell".to_string()
    }
    #[cfg(not(windows))]
    {
        let program = shell_program();
        std::path::Path::new(&program).file_name().map_or(program.clone(), |name| name.to_string_lossy().into_owned())
    }
}

fn shell() -> CommandBuilder {
    #[cfg(windows)]
    {
        let mut command = CommandBuilder::new("powershell.exe");
        command.arg("-NoLogo");
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = CommandBuilder::new(shell_program());
        command.arg("-l");
        command.env("TERM", "xterm-256color");
        command
    }
}

/// The conversations that can be resumed in `cwd`, without the ones in the `open` terminals.
/// `search` looks for words in their titles, their ids, and what was said.
#[tauri::command]
pub async fn agent_sessions(
    app: tauri::AppHandle,
    kind: AgentKind,
    cwd: Option<String>,
    open: Vec<AgentLaunch>,
    search: Option<String>,
) -> Result<Vec<SavedSession>, String> {
    let state_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let Some(cwd) = cwd.map(PathBuf::from).or_else(agent::home_dir) else { return Ok(Vec::new()) };
    // Reads gigabytes when it searches
    let found = tauri::async_runtime::spawn_blocking(move || {
        let query = search.as_deref().and_then(Query::new);
        agent::saved_sessions(kind, &cwd, &open, &state_dir, query.as_ref())
    });
    found.await.map_err(|e| e.to_string())
}

/// When the conversation it goes on with was last written to.
fn conversation_time(launch: &AgentLaunch) -> Option<u64> {
    let id = Some(launch.session_id.as_str()).filter(|id| !id.is_empty())?;
    let file = match launch.kind {
        AgentKind::Claude => crate::claude::find_transcript(id),
        AgentKind::Codex => crate::codex::transcript(id),
        AgentKind::Gemini => crate::gemini::transcript(id),
    }?;
    Some(milliseconds(std::fs::metadata(file).ok()?.modified().ok()?))
}

/// Milliseconds since 1970, or 0 when it is not known.
pub fn updated(id: u32) -> u64 {
    let map = sessions().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    map.get(&id).map_or(0, |session| last_used(session).at())
}

fn last_used(session: &Session) -> std::sync::MutexGuard<'_, LastUsed> {
    session.last_used.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[tauri::command]
pub async fn terminal_updated(id: u32) -> u64 {
    updated(id)
}

/// Start a shell, or the given agent, in `cwd` (the home
/// folder when it is missing or not a folder).
#[tauri::command]
pub async fn terminal_open(
    app: tauri::AppHandle,
    mut agent: Option<AgentLaunch>,
    cwd: Option<String>,
    updated: Option<u64>,
    cols: u16,
    rows: u16,
    on_output: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Failed to start terminal: {e}");
    if let Some(launch) = &mut agent {
        bot::prepare_launch(&app, launch)?;
    }
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(|e| fail(&e))?;

    // Terminals saved by an editor of before have no time
    let updated = updated.or_else(|| conversation_time(agent.as_ref()?)).unwrap_or(0);
    let last_used = Arc::new(Mutex::new(LastUsed::new(updated, Instant::now())));
    let mut questions = None;
    let mut command = match &agent {
        Some(launch) => {
            let state_dir = app.path().app_data_dir().map_err(|e| fail(&e))?;
            questions = agent::question_file(launch, &state_dir);
            agent::command(launch, &state_dir)?
        }
        None => shell(),
    };
    let bot_home = agent.as_ref().and_then(|launch| launch.bot_home.as_ref());
    let cwd = bot_home.map(|home| home.dir.clone()).or(cwd.map(PathBuf::from));
    let dir = cwd.filter(|dir| dir.is_dir()).or_else(agent::home_dir);
    if let Some(dir) = &dir {
        command.cwd(dir);
    }
    let mut child = pair.slave.spawn_command(command).map_err(|e| fail(&e))?;
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().map_err(|e| fail(&e))?;
    let writer = pair.master.take_writer().map_err(|e| fail(&e))?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    sessions().lock().map_err(|e| fail(&e))?.insert(
        id,
        Session { keyboard: Keyboard::new(writer), master: pair.master, own_size: (cols, rows), phone_size: None, killer: child.clone_killer(), pid: child.process_id(), last_used: last_used.clone() },
    );

    remote::opened(id, cols, rows, agent.as_ref(), dir.as_deref());
    if let Some(launch) = agent.as_ref().filter(|launch| !launch.bot.is_empty()) {
        bot::opened(id, &launch.bot, launch.kind);
    }
    if let Some(file) = questions {
        remote::watch_questions(id, file);
    }

    let output = on_output.clone();
    thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        while let Ok(n) = reader.read(&mut buffer) {
            if n == 0 || output.send(InvokeResponseBody::Raw(buffer[..n].to_vec())).is_err() {
                break;
            }
            remote::output(id, &buffer[..n]);
            if let Ok(mut last_used) = last_used.lock() {
                last_used.on_output(Instant::now(), SystemTime::now());
            }
        }
    });
    // ConPTY does not end the output stream when the shell exits, so wait for
    // the process itself. Dropping the session then closes the console.
    thread::spawn(move || {
        let code = child.wait().map_or(1, |status| status.exit_code());
        if let Ok(mut map) = sessions().lock() {
            map.remove(&id);
        }
        remote::closed(id);
        bot::closed(id);
        let _ = on_output.send(InvokeResponseBody::Json(format!("{{\"exit\":{code}}}")));
    });

    Ok(id)
}

#[tauri::command]
pub async fn terminal_write(id: u32, data: String) -> Result<(), String> {
    bot::typed(id, &data);
    write(id, data.as_bytes())
}

fn write(id: u32, data: &[u8]) -> Result<(), String> {
    remote::input(id);
    remote::answered(id, data);
    let map = sessions().lock().map_err(|e| e.to_string())?;
    let session = map.get(&id).ok_or("Terminal is closed")?;
    last_used(session).on_input(data, Instant::now(), SystemTime::now());
    session.keyboard.write(data)
}

/// Written by the app itself, for a bot.
pub fn write_for_bot(id: u32, data: &str) -> Result<(), String> {
    write(id, data.as_bytes())
}

/// The same for a phone, whose user cannot see that the program does not read:
/// it must not get what was typed long ago when it goes on.
#[cfg(target_os = "macos")]
pub fn write_if_read(id: u32, data: &[u8]) -> Result<(), String> {
    bot::typed(id, &String::from_utf8_lossy(data));
    remote::input(id);
    remote::answered(id, data);
    let map = sessions().lock().map_err(|e| e.to_string())?;
    let session = map.get(&id).ok_or("Terminal is closed")?;
    let keyboard = &session.keyboard;
    if keyboard.waiting.load(Ordering::SeqCst) > 0 {
        return Err("The program does not read".into());
    }
    last_used(session).on_input(data, Instant::now(), SystemTime::now());
    keyboard.write(data)
}

#[tauri::command]
pub async fn terminal_resize(id: u32, cols: u16, rows: u16) -> Result<(), String> {
    change_size(id, |session| session.own_size = (cols, rows))
}

/// The size of a phone, or its own again.
#[cfg(target_os = "macos")]
pub fn fit(id: u32, size: Option<(u16, u16)>) -> Result<(), String> {
    change_size(id, |session| session.phone_size = size)
}

fn change_size(id: u32, change: impl FnOnce(&mut Session)) -> Result<(), String> {
    let mut map = sessions().lock().map_err(|e| e.to_string())?;
    let session = map.get_mut(&id).ok_or("Terminal is closed")?;
    let used = |session: &Session| session.phone_size.unwrap_or(session.own_size);
    let before = used(session);
    change(session);
    let (cols, rows) = used(session);
    if (cols, rows) == before {
        return Ok(());
    }
    last_used(session).on_resize(Instant::now());
    session.master.resize(size(cols, rows)).map_err(|e| e.to_string())?;
    drop(map);
    remote::resized(id, cols, rows);
    Ok(())
}

/// What the list of a phone tells of a terminal. The name and project can change while it is open.
#[tauri::command]
pub async fn terminal_label(id: u32, name: String, project: String, place: remote::Place) {
    remote::renamed(id, name, project, place);
}

/// What has the keyboard: the shell itself (`shell`), a command that runs
/// until it is done (`command`), or a program that is operated with keys, such
/// as an editor or an agent (`interactive`).
#[cfg(unix)]
fn foreground(master: &dyn MasterPty, pid: Option<u32>) -> &'static str {
    let leader = master.process_group_leader().and_then(|leader| u32::try_from(leader).ok());
    if leader.is_none() || leader == pid {
        return "shell";
    }
    // Programs operated with keys read them one by one instead of whole lines
    let lines = master.get_termios().is_some_and(|termios| {
        let termios: libc::termios = termios.into();
        termios.c_lflag & libc::ICANON != 0
    });
    if lines { "command" } else { "interactive" }
}

/// Windows does not tell.
#[cfg(windows)]
fn foreground(_master: &dyn MasterPty, _pid: Option<u32>) -> &'static str {
    "interactive"
}

#[tauri::command]
pub async fn terminal_foreground(id: u32) -> Result<&'static str, String> {
    foreground_of(id)
}

pub fn foreground_of(id: u32) -> Result<&'static str, String> {
    let map = sessions().lock().map_err(|e| e.to_string())?;
    let session = map.get(&id).ok_or("Terminal is closed")?;
    Ok(foreground(session.master.as_ref(), session.pid))
}

#[tauri::command]
pub async fn terminal_close(id: u32) -> Result<(), String> {
    let session = sessions().lock().map_err(|e| e.to_string())?.remove(&id);
    if let Some(mut session) = session {
        let _ = session.killer.kill();
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    #[cfg(target_os = "macos")]
    fn a_program_that_does_not_read_holds_up_nothing_else() {
        let start = |id: u32, script: &str| {
            let pair = native_pty_system().openpty(size(80, 24)).unwrap();
            let mut command = CommandBuilder::new("/bin/sh");
            command.args(["-c", script]);
            let child = pair.slave.spawn_command(command).unwrap();
            let keyboard = Keyboard::new(pair.master.take_writer().unwrap());
            let mut reader = pair.master.try_clone_reader().unwrap();
            sessions().lock().unwrap().insert(id, Session { keyboard, master: pair.master, own_size: (80, 24), phone_size: None, last_used: Arc::new(Mutex::new(LastUsed::new(0, Instant::now()))), killer: child.clone_killer(), pid: child.process_id() });
            let (told, output) = mpsc::channel();
            thread::spawn(move || {
                let mut buffer = [0u8; 1024];
                while let Ok(n @ 1..) = reader.read(&mut buffer) {
                    let _ = told.send(String::from_utf8_lossy(&buffer[..n]).into_owned());
                }
            });
            output
        };
        // The numbers of real ones start at 1
        let (stuck, other) = (900_001, 900_002);
        let ready = start(stuck, "stty raw -echo; echo ready; sleep 60");
        assert!(ready.recv_timeout(Duration::from_secs(5)).unwrap().contains("ready"));
        let echo = start(other, "cat");
        write(stuck, &[b'x'; 100_000]).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert!(write_if_read(stuck, b"later").is_err());
        let begin = Instant::now();
        write_if_read(other, b"hello\n").unwrap();
        assert!(echo.recv_timeout(Duration::from_secs(2)).unwrap().contains("hello"));
        assert!(foreground_of(stuck).is_ok());
        // The size of a phone lasts until it leaves, and the editor's latest comes back
        let used = || sessions().lock().unwrap()[&other].master.get_size().map(|size| (size.cols, size.rows)).unwrap();
        fit(other, Some((50, 30))).unwrap();
        assert_eq!(used(), (50, 30));
        tauri::async_runtime::block_on(terminal_resize(other, 120, 40)).unwrap();
        assert_eq!(used(), (50, 30));
        fit(other, None).unwrap();
        assert_eq!(used(), (120, 40));
        tauri::async_runtime::block_on(terminal_close(stuck)).unwrap();
        tauri::async_runtime::block_on(terminal_close(other)).unwrap();
        assert!(begin.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn tells_a_running_command_from_the_shell_and_from_programs_operated_with_keys() {
        let pair = native_pty_system().openpty(size(80, 24)).unwrap();
        let mut command = CommandBuilder::new("/bin/bash");
        command.args(["--norc", "--noprofile", "-i"]);
        let mut child = pair.slave.spawn_command(command).unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        thread::spawn(move || {
            let mut buffer = [0u8; 1024];
            while reader.read(&mut buffer).is_ok_and(|n| n > 0) {}
        });
        let mut writer = pair.master.take_writer().unwrap();
        let mut wait_for = |keys: &str, expected: &str| {
            writer.write_all(keys.as_bytes()).unwrap();
            let start = Instant::now();
            while foreground(pair.master.as_ref(), child.process_id()) != expected {
                assert!(start.elapsed() < Duration::from_secs(10), "never became {expected}");
                thread::sleep(Duration::from_millis(20));
            }
        };
        wait_for("", "shell");
        wait_for("sleep 60\n", "command");
        wait_for("\x03", "shell");
        wait_for("bash --norc --noprofile -i\n", "interactive");
        let _ = child.kill();
    }
}
