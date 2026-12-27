//! Shows the terminals on a phone, through a relay. Off until it is turned on;
//! while it is off nothing is connected to.
//!
//! `remote-link` does the work. Here are the settings, the keychain, and the
//! commands for the page with the settings.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use remote_link::host::{Host, Safe, Status};
use remote_link::keys::Keys;
use remote_link::tap::{Label, Terminals};
use security_framework::passwords::{get_generic_password, set_generic_password};
use serde::{Deserialize, Serialize};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager};

use crate::agent::{AgentKind, AgentLaunch};
use crate::terminal;

const CHANGED: &str = "remote-changed";
const ACCOUNT: &str = "keys-and-phones";
/// errSecItemNotFound
const NOT_FOUND: i32 = -25300;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    enabled: bool,
    relay: String,
    /// Keys of phones that were removed, whatever the keychain says. Not secret.
    revoked: Vec<String>,
}

struct Running {
    host: Arc<Host>,
    task: JoinHandle<()>,
}

fn running() -> MutexGuard<'static, Option<Running>> {
    static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
    RUNNING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Followed even while this is off, so that it can be turned on at any time.
fn terminals() -> &'static Arc<Terminals> {
    static TERMINALS: OnceLock<Arc<Terminals>> = OnceLock::new();
    TERMINALS.get_or_init(Default::default)
}

pub fn opened(id: u32, cols: u16, rows: u16, agent: Option<&AgentLaunch>, dir: Option<&Path>) {
    let kind = match agent.map(|launch| launch.kind) {
        None => "shell",
        Some(AgentKind::Claude) => "claude",
        Some(AgentKind::Codex) => "codex",
        Some(AgentKind::Gemini) => "gemini",
    };
    let label = Label {
        kind: kind.into(),
        name: agent.map(|launch| launch.name.clone()).unwrap_or_default(),
        project: String::new(),
        folder: dir.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    terminals().open(id, cols, rows, label);
}

pub fn output(id: u32, data: &[u8]) {
    terminals().output(id, data);
}

pub fn input(id: u32) {
    terminals().input(id);
}

pub fn resized(id: u32, cols: u16, rows: u16) {
    terminals().resize(id, cols, rows);
}

pub fn renamed(id: u32, name: String, project: String) {
    terminals().rename(id, name, project);
}

pub fn closed(id: u32) {
    terminals().close(id);
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("remote.json"))
}

fn load_settings(app: &AppHandle) -> Settings {
    settings_file(app).ok().and_then(|file| std::fs::read(file).ok()).and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

fn save_settings(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let file = settings_file(app)?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Replaced as a whole, so that it is never read half written
    let new = file.with_extension("new");
    std::fs::write(&new, serde_json::to_vec(settings).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(new, file).map_err(|e| e.to_string())
}

/// Every build of the app has its own, by its identifier.
fn service(app: &AppHandle) -> String {
    format!("{}.remote", app.config().identifier)
}

/// For changes of the settings file.
static SETTINGS: Mutex<()> = Mutex::new(());
/// For the keychain, which may wait for the user. A start waits for it as well, so that it sees the latest.
static KEYCHAIN: Mutex<()> = Mutex::new(());

fn lock(mutex: &'static Mutex<()>) -> MutexGuard<'static, ()> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Phones that were removed long ago are not in the keychain any more.
const MAX_REVOKED: usize = 100;

impl Settings {
    /// Never undone: a phone that is added again comes with a new key.
    fn revoke(&mut self, keys: &[String]) {
        self.revoked.retain(|key| !keys.contains(key));
        self.revoked.extend_from_slice(keys);
        let extra = self.revoked.len().saturating_sub(MAX_REVOKED);
        self.revoked.drain(..extra);
    }
}

/// Saves the phones. Removals are noted in the settings first, so that a lost
/// phone does not come back when the keychain cannot be changed, or the app
/// ends while the system is still asking about it.
fn save_phones(app: &AppHandle, before: &Mutex<Vec<String>>, safe: &Safe) -> Result<(), remote_link::Error> {
    let mut before = before.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let now: Vec<String> = safe.devices.iter().map(|device| device.noise.clone()).collect();
    let removed: Vec<String> = before.iter().filter(|key| !now.contains(key)).cloned().collect();
    let noted = if removed.is_empty() {
        Ok(())
    } else {
        let _settings = lock(&SETTINGS);
        let mut settings = load_settings(app);
        settings.revoke(&removed);
        save_settings(app, &settings)
    };
    let saved = {
        let _keychain = lock(&KEYCHAIN);
        save_safe(&service(app), safe)
    };
    if let Err(error) = saved {
        if now.iter().any(|key| !before.contains(key)) {
            return Err(error);
        }
        noted?;
    }
    *before = now;
    Ok(())
}

fn save_safe(service: &str, safe: &Safe) -> Result<(), remote_link::Error> {
    Ok(set_generic_password(service, ACCOUNT, &serde_json::to_vec(safe)?)?)
}

fn load_safe(service: &str) -> Result<Safe, remote_link::Error> {
    match get_generic_password(service, ACCOUNT) {
        // Never replaced when it cannot be read: the phones would have to be added again
        Ok(json) => Ok(serde_json::from_slice(&json)?),
        Err(error) if error.code() == NOT_FOUND => {
            let safe = Safe { keys: Keys::generate()?, devices: Vec::new() };
            save_safe(service, &safe)?;
            Ok(safe)
        }
        Err(error) => Err(error.into()),
    }
}

/// How the Mac is called in the system settings.
fn computer_name() -> String {
    let output = std::process::Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output();
    let name = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string()).unwrap_or_default();
    if name.is_empty() { "Mac".into() } else { name }
}

/// Counts the changes of the settings, so that a start that took long can tell that it is outdated.
static TURN: AtomicU64 = AtomicU64::new(0);

fn stop() {
    TURN.fetch_add(1, Ordering::SeqCst);
    if let Some(running) = running().take() {
        running.task.abort();
    }
}

/// May wait for the user, whom the system asks about the keychain.
fn connect(app: &AppHandle, relay: &str, turn: u64) -> Result<(), String> {
    let mut safe = {
        let _keychain = lock(&KEYCHAIN);
        load_safe(&service(app)).map_err(|e| e.to_string())?
    };
    let before = Mutex::new(safe.devices.iter().map(|device| device.noise.clone()).collect());
    let save = {
        let app = app.clone();
        move |safe: &Safe| save_phones(&app, &before, safe)
    };
    let changed = {
        let app = app.clone();
        move || {
            let _ = app.emit(CHANGED, ());
        }
    };
    let mut running = running();
    // Turned off, or changed, while the system was asking about the keychain
    if TURN.load(Ordering::SeqCst) != turn {
        return Ok(());
    }
    // As late as possible: a phone may have been removed since the keychain was read
    let revoked = load_settings(app).revoked;
    safe.devices.retain(|device| !revoked.contains(&device.noise));
    let foreground = |id| terminal::foreground_of(id).unwrap_or("shell");
    let host = Host::new(relay.into(), computer_name(), terminals().clone(), safe, foreground, save, changed);
    let host = Arc::new(host.map_err(|e| e.to_string())?);
    let task = tauri::async_runtime::spawn({
        let host = host.clone();
        async move { host.run().await }
    });
    if let Some(before) = running.replace(Running { host, task }) {
        before.task.abort();
    }
    Ok(())
}

/// Connect at the start of the app, when it was left on.
pub fn start(app: &AppHandle) {
    let settings = load_settings(app);
    if !settings.enabled {
        return;
    }
    let app = app.clone();
    let turn = TURN.load(Ordering::SeqCst);
    std::thread::spawn(move || {
        if let Err(error) = connect(&app, &settings.relay, turn) {
            eprintln!("The terminals cannot be shown on a phone: {error}");
        }
        let _ = app.emit(CHANGED, ());
    });
}

fn host() -> Result<Arc<Host>, String> {
    running().as_ref().map(|running| running.host.clone()).ok_or("Not turned on".into())
}

#[derive(Serialize)]
pub struct RemoteStatus {
    #[serde(flatten)]
    settings: Settings,
    host: Option<Status>,
}

/// Nothing where this is not supported.
#[tauri::command]
pub async fn remote_status(app: AppHandle) -> Result<Option<RemoteStatus>, String> {
    let host = host().ok().map(|host| host.status()).transpose().map_err(|e| e.to_string())?;
    Ok(Some(RemoteStatus { settings: load_settings(&app), host }))
}

#[tauri::command]
pub async fn remote_configure(app: AppHandle, enabled: bool, relay: String) -> Result<(), String> {
    let relay = relay.trim().to_ascii_lowercase();
    if enabled {
        remote_link::relay::url(&relay).map_err(|e| e.to_string())?;
    }
    stop();
    let turn = TURN.load(Ordering::SeqCst);
    let settings = {
        let _settings = lock(&SETTINGS);
        let settings = Settings { enabled, relay, revoked: load_settings(&app).revoked };
        save_settings(&app, &settings)?;
        settings
    };
    if !enabled {
        return Ok(());
    }
    let result = tauri::async_runtime::spawn_blocking(move || connect(&app, &settings.relay, turn)).await;
    result.map_err(|e| e.to_string())?
}

/// The rows of a QR code, `1` for dark.
#[tauri::command]
pub async fn remote_pair() -> Result<Vec<String>, String> {
    let text = host()?.start_pairing().map_err(|e| e.to_string())?;
    let code = qrcode::QrCode::new(text).map_err(|e| e.to_string())?;
    let dark = |color| if color == qrcode::Color::Dark { '1' } else { '0' };
    Ok(code.to_colors().chunks(code.width()).map(|row| row.iter().copied().map(dark).collect()).collect())
}

#[tauri::command]
pub async fn remote_cancel_pairing() {
    if let Ok(host) = host() {
        host.cancel_pairing();
    }
}

#[tauri::command]
pub async fn remote_answer(number: String, allow: bool) -> Result<(), String> {
    host()?.answer(&number, allow);
    Ok(())
}

#[tauri::command]
pub async fn remote_revoke(key: String) -> Result<(), String> {
    let asked = host()?;
    let result = asked.revoke(&key);
    // It may have been started again meanwhile, with the phone still in its list
    if let Ok(current) = host()
        && !Arc::ptr_eq(&asked, &current)
    {
        return current.revoke(&key).map_err(|e| e.to_string());
    }
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn removed_phones_stay_removed() {
        let mut settings = Settings::default();
        settings.revoke(&["a".into()]);
        settings.revoke(&["b".into(), "a".into()]);
        assert_eq!(settings.revoked, ["b", "a"]);
        let many: Vec<String> = (0..99).map(|n| n.to_string()).collect();
        settings.revoke(&many);
        assert_eq!((settings.revoked.len(), settings.revoked[0].as_str()), (100, "a"));
        let read: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(read.revoked, settings.revoked);
    }
}
