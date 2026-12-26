//! Shell sessions for the built-in terminal panel.
//!
//! Each session is a pseudo console (ConPTY on Windows) running the user's
//! shell. Output is streamed to the webview as raw bytes; when the shell exits
//! a JSON `{"exit": code}` message is sent and the session is dropped.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::Manager;

use crate::claude::{self, ClaudeLaunch, SavedSession};

struct Session {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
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
        Path::new(&program).file_name().map_or(program.clone(), |name| name.to_string_lossy().into_owned())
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

fn home_dir() -> Option<String> {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok()
}

/// The conversations that can be resumed in `cwd`, without the ones in the `open` terminals.
#[tauri::command]
pub async fn claude_sessions(
    app: tauri::AppHandle,
    cwd: Option<String>,
    open: Vec<ClaudeLaunch>,
) -> Result<Vec<SavedSession>, String> {
    let state_dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("claude-sessions");
    let Some(cwd) = cwd.or_else(home_dir) else { return Ok(Vec::new()) };
    Ok(claude::saved_sessions(Path::new(&cwd), &open, &state_dir))
}

/// Start a shell, or Claude Code when `claude` is given, in `cwd` (the home
/// folder when it is missing or not a folder).
#[tauri::command]
pub async fn terminal_open(
    app: tauri::AppHandle,
    claude: Option<ClaudeLaunch>,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    on_output: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Failed to start terminal: {e}");
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(|e| fail(&e))?;

    let mut command = match &claude {
        Some(launch) => {
            let state_dir = app.path().app_data_dir().map_err(|e| fail(&e))?.join("claude-sessions");
            claude::command(launch, &state_dir)?
        }
        None => shell(),
    };
    if let Some(dir) = cwd.filter(|d| Path::new(d).is_dir()).or_else(home_dir) {
        command.cwd(dir);
    }
    let mut child = pair.slave.spawn_command(command).map_err(|e| fail(&e))?;
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().map_err(|e| fail(&e))?;
    let writer = pair.master.take_writer().map_err(|e| fail(&e))?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    sessions().lock().map_err(|e| fail(&e))?.insert(
        id,
        Session { writer, master: pair.master, killer: child.clone_killer() },
    );

    let output = on_output.clone();
    thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        while let Ok(n) = reader.read(&mut buffer) {
            if n == 0 || output.send(InvokeResponseBody::Raw(buffer[..n].to_vec())).is_err() {
                break;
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
        let _ = on_output.send(InvokeResponseBody::Json(format!("{{\"exit\":{code}}}")));
    });

    Ok(id)
}

#[tauri::command]
pub async fn terminal_write(id: u32, data: String) -> Result<(), String> {
    let mut map = sessions().lock().map_err(|e| e.to_string())?;
    let session = map.get_mut(&id).ok_or("Terminal is closed")?;
    session.writer.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    session.writer.flush().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn terminal_resize(id: u32, cols: u16, rows: u16) -> Result<(), String> {
    let map = sessions().lock().map_err(|e| e.to_string())?;
    let session = map.get(&id).ok_or("Terminal is closed")?;
    session.master.resize(size(cols, rows)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn terminal_close(id: u32) -> Result<(), String> {
    let session = sessions().lock().map_err(|e| e.to_string())?.remove(&id);
    if let Some(mut session) = session {
        let _ = session.killer.kill();
    }
    Ok(())
}
