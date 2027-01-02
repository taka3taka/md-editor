//! Shows the terminals on a phone, through a relay. Off until it is turned on;
//! while it is off nothing is connected to.
//!
//! `remote-link` does the work. Here are the settings, the keychain, and the
//! commands for the page with the settings.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use remote_link::accounts::{self, Kind as DeviceKind, Login, Me};
use remote_link::host::{clean_name, Device, Editor, Forbidden, Host, Safe, Status};
use remote_link::keys::Keys;
pub use remote_link::proto::Place;
use remote_link::proto::{Answer, Ask, Kind, Shown, Why};
use remote_link::tap::{Label, Terminals};
use security_framework::passwords::{get_generic_password, set_generic_password};
use serde::{Deserialize, Serialize};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;

use crate::agent::{AgentKind, AgentLaunch};
use crate::{project_notes, remote_files, restart, terminal};

const CHANGED: &str = "remote-changed";
/// With the number of a terminal, and the size a phone gave it or nothing.
const FIT: &str = "remote-fit";
/// With the number of the terminal a phone has typed into.
const TYPED: &str = "remote-typed";
/// With what a phone wants to have made.
const MAKE: &str = "remote-make";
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
    /// Keys of phones that may only look, whatever the keychain says.
    view_only: Vec<String>,
    /// Keys of the devices that were in the account of the user last time. None before the first.
    account_devices: Option<Vec<String>>,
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

/// Questions are looked for twice a second.
const QUESTION: Duration = Duration::from_secs(10);

/// The files that tell of questions, by terminal.
fn asks() -> MutexGuard<'static, HashMap<u32, PathBuf>> {
    static ASKS: OnceLock<Mutex<HashMap<u32, PathBuf>>> = OnceLock::new();
    ASKS.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Terminals whose agent has asked something: what a phone was not told yet, and what was not
/// answered yet, as far as one can tell.
#[derive(Default)]
struct Asked {
    untold: HashSet<u32>,
    waiting: HashSet<u32>,
}

/// Takes the questions that are new.
fn asked() -> MutexGuard<'static, Asked> {
    static ASKED: OnceLock<Mutex<Asked>> = OnceLock::new();
    let mut asked = ASKED.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for (id, file) in asks().iter() {
        // An old one was left while nobody looked, and is probably answered
        let is_new = std::fs::metadata(file).and_then(|file| file.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < QUESTION));
        if std::fs::remove_file(file).is_ok() && is_new {
            asked.untold.insert(*id);
            asked.waiting.insert(*id);
        }
    }
    asked
}

/// The terminals whose agent waits for an answer.
pub fn waiting() -> Vec<u32> {
    asked().waiting.iter().copied().collect()
}

/// Something was typed. Terminals also report by themselves, such as where the mouse is.
pub fn answered(id: u32, data: &[u8]) {
    if data == b"\x1b" || data.contains(&b'\r') || (data.len() == 1 && data[0].is_ascii_alphanumeric()) {
        asked().waiting.remove(&id);
    }
}

/// Nothing while it is off, and otherwise whether a phone is connected.
pub fn phone() -> Option<bool> {
    let status = host().ok()?.status().ok()?;
    Some(status.devices.iter().any(|device| device.online))
}

/// Before the agent starts, with where it will leave a file when it asks something.
pub fn watch_questions(id: u32, file: PathBuf) {
    let _ = std::fs::remove_file(&file);
    asks().insert(id, file);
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
        place: Place::default(),
    };
    terminals().open(id, cols, rows, label);
}

fn shown_files() -> MutexGuard<'static, remote_files::ShownFiles> {
    static SHOWN: OnceLock<Mutex<remote_files::ShownFiles>> = OnceLock::new();
    SHOWN.get_or_init(Default::default).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A script has put this file on the screen.
pub fn shown(path: &Path) {
    shown_files().add(path);
}

/// The folder in the panel. From the store the window has loaded: opened here first, it
/// would be saved by itself.
fn open_folder(app: &AppHandle) -> Option<String> {
    Some(app.get_store(".app-state.dat")?.get("folderTreeRoot")?.as_str()?.into())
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

pub fn renamed(id: u32, name: String, project: String, place: Place) {
    terminals().rename(id, name, project, place);
}

pub fn closed(id: u32) {
    let file = asks().remove(&id);
    if let Some(file) = file {
        let _ = std::fs::remove_file(file);
    }
    let mut asked = asked();
    asked.untold.remove(&id);
    asked.waiting.remove(&id);
    drop(asked);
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

fn note(list: &mut Vec<String>, key: &str) {
    list.retain(|other| other != key);
    list.push(key.into());
    let extra = list.len().saturating_sub(MAX_REVOKED);
    list.drain(..extra);
}

impl Settings {
    /// Only `readmit` undoes a removal, when the user lets the phone in once more at this Mac.
    fn forbid(&mut self, key: &str, what: Forbidden) {
        note(match what {
            Forbidden::Everything => &mut self.revoked,
            Forbidden::Typing => &mut self.view_only,
        }, key);
    }

    fn readmit(&mut self, key: &str) {
        self.revoked.retain(|other| other != key);
    }

    /// What is left of what the keychain says.
    fn restrict(&self, devices: &mut Vec<Device>) {
        devices.retain(|device| !self.revoked.contains(&device.noise));
        for device in devices {
            device.may_type &= !self.view_only.contains(&device.noise);
        }
    }
}

fn change_settings(app: &AppHandle, change: impl FnOnce(&mut Settings)) -> Result<Settings, String> {
    let _settings = lock(&SETTINGS);
    let mut settings = load_settings(app);
    change(&mut settings);
    save_settings(app, &settings)?;
    Ok(settings)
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
pub fn computer_name() -> String {
    let output = std::process::Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output();
    let name = output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string()).unwrap_or_default();
    if name.is_empty() { "Mac".into() } else { name }
}

/// How long a picture of a phone stays, so that a conversation can come back to it.
const PICTURE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Not where the name could have a space: an agent has to recognize it as one file.
fn keep_picture(folder: &Path, picture: &[u8]) -> Result<String, remote_link::Error> {
    use std::os::unix::fs::DirBuilderExt;
    let ending = match picture {
        [0xff, 0xd8, 0xff, ..] => ".jpg",
        [0x89, b'P', b'N', b'G', ..] => ".png",
        _ => return Err("Not a picture".into()),
    };
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    for old in std::fs::read_dir(folder)?.flatten() {
        let is_old = old.metadata().is_ok_and(|file| file.is_file() && file.modified().is_ok_and(|at| at.elapsed().is_ok_and(|age| age > PICTURE_AGE)));
        if is_old {
            let _ = std::fs::remove_file(old.path());
        }
    }
    // For this user only
    let mut file = tempfile::Builder::new().prefix("picture-").suffix(ending).tempfile_in(folder)?;
    std::io::Write::write_all(&mut file, picture)?;
    let (_, file) = file.keep()?;
    Ok(file.to_str().ok_or("The name is not text")?.into())
}

/// What an agent was given besides says more about the project than where it was started.
fn note_folders(place: &Place) -> Vec<&str> {
    place.add_dirs.iter().chain([&place.cwd]).map(String::as_str).collect()
}

struct ThisEditor(AppHandle);

impl Editor for ThisEditor {
    fn foreground(&self, id: u32) -> &'static str {
        terminal::foreground_of(id).unwrap_or("shell")
    }

    fn write(&self, id: u32, bytes: &[u8]) -> Result<(), remote_link::Error> {
        Ok(terminal::write_if_read(id, bytes)?)
    }

    fn updated(&self, id: u32) -> u64 {
        terminal::updated(id)
    }

    fn keep_picture(&self, picture: &[u8]) -> Result<String, remote_link::Error> {
        keep_picture(&self.0.path().app_cache_dir()?.join("phone-pictures"), picture)
    }

    fn file(&self, root: Option<&str>, ask: &Ask, text: &[u8], go_on: &dyn Fn() -> bool) -> (Answer, Vec<u8>) {
        remote_files::answer(open_folder(&self.0).as_deref().map(Path::new), root, ask, text, go_on)
    }

    fn has_note(&self, place: &Place) -> bool {
        project_notes::has(&self.0, &note_folders(place))
    }

    fn note(&self, place: &Place) -> (Answer, Vec<u8>) {
        project_notes::of(&self.0, &note_folders(place)).map_or((Answer::Failed { why: Why::Missing }, Vec::new()), |path| remote_files::note(&path))
    }

    fn shown(&self) -> Vec<Shown> {
        shown_files().inside(open_folder(&self.0).as_deref())
    }

    fn asked(&self, id: u32) -> bool {
        self::asked().untold.remove(&id)
    }

    fn restarts(&self) -> Option<bool> {
        restart::state()
    }

    fn restart(&self) -> bool {
        restart::begin(&self.0)
    }

    fn make(&self, kind: Kind, text: &str) -> bool {
        crate::file_association::is_frontend_ready() && self.0.emit(MAKE, (kind, text)).is_ok()
    }

    fn fit(&self, id: u32, size: Option<(u16, u16)>) {
        // Before the program draws in the new size
        let _ = self.0.emit(FIT, (id, size));
        let _ = terminal::fit(id, size);
    }

    fn typed(&self, id: u32) {
        let _ = self.0.emit(TYPED, id);
    }

    fn save(&self, safe: &Safe) -> Result<(), remote_link::Error> {
        let _keychain = lock(&KEYCHAIN);
        save_safe(&service(&self.0), safe)
    }

    fn forbid(&self, key: &str, what: Forbidden) -> Result<(), remote_link::Error> {
        change_settings(&self.0, |settings| settings.forbid(key, what))?;
        Ok(())
    }

    fn readmit(&self, key: &str) -> Result<(), remote_link::Error> {
        change_settings(&self.0, |settings| settings.readmit(key))?;
        Ok(())
    }

    fn permit_typing(&self, key: &str) -> Result<(), remote_link::Error> {
        change_settings(&self.0, |settings| settings.view_only.retain(|other| other != key))?;
        Ok(())
    }

    fn changed(&self) {
        let _ = self.0.emit(CHANGED, ());
    }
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
    let mut running = running();
    // Turned off, or changed, while the system was asking about the keychain
    if TURN.load(Ordering::SeqCst) != turn {
        return Ok(());
    }
    // As late as possible: a phone may have been removed since the keychain was read
    load_settings(app).restrict(&mut safe.devices);
    let host = Host::new(relay.into(), computer_name(), terminals().clone(), safe, Arc::new(ThisEditor(app.clone())));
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
    watch_account(app);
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

/// How often the account is asked for devices that are new.
const ACCOUNT_EVERY: Duration = Duration::from_secs(60);

/// Tell the user when a device was added to the account: it could have been somebody else.
fn watch_account(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio_sleep(ACCOUNT_EVERY).await;
            if let Ok(Some((_, Some(me)))) = account(&app).await {
                let _ = tell_new_devices(&app, &me);
            }
        }
    });
}

async fn tokio_sleep(time: Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(time)).await;
}

/// The names of those that are new.
fn new_devices(before: Option<&[String]>, me: &Me) -> Vec<String> {
    let Some(before) = before else { return Vec::new() };
    me.devices.iter().filter(|device| !before.contains(&device.key)).map(|device| clean_name(&device.name)).collect()
}

fn gone_devices(before: Option<&[String]>, now: &[String]) -> Vec<String> {
    before.unwrap_or_default().iter().filter(|key| !now.contains(key)).cloned().collect()
}

fn tell_new_devices(app: &AppHandle, me: &Me) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    let before = load_settings(app).account_devices;
    let now: Vec<String> = me.devices.iter().map(|device| device.key.clone()).collect();
    if before.as_ref() == Some(&now) {
        return Ok(());
    }
    // Stopped or removed in the browser: it must not come back without somebody at this Mac.
    // Noted only after that, so that it is tried again when it fails
    for key in gone_devices(before.as_deref(), &now) {
        revoke_with(|host| host.revoke_relay(&key))?;
    }
    change_settings(app, |settings| settings.account_devices = Some(now))?;
    for name in new_devices(before.as_deref(), me) {
        let _ = app.notification().builder().title("MD-E").body(format!("アカウントに端末が追加されました。心当たりがなければ、ブラウザの画面で止めてください。名前: {name}")).show();
    }
    Ok(())
}

/// Where the accounts of the relay are, and whose this Mac is. None when the relay has no accounts.
async fn account(app: &AppHandle) -> Result<Option<(String, Option<Me>)>, String> {
    let keys = host()?.keys();
    let relay = load_settings(app).relay;
    let Some(origin) = accounts::origin(&relay).await.map_err(|e| e.to_string())? else { return Ok(None) };
    let me = accounts::me(&origin, &keys).await.map_err(|e| e.to_string())?;
    Ok(Some((origin, me)))
}

#[derive(Serialize)]
pub struct Account {
    origin: String,
    me: Option<Me>,
    /// Which of the devices this is.
    key: String,
}

/// Nothing when the relay has no accounts.
#[tauri::command]
pub async fn remote_account(app: AppHandle) -> Result<Option<Account>, String> {
    let Some((origin, me)) = account(&app).await? else { return Ok(None) };
    if let Some(me) = &me {
        tell_new_devices(&app, me)?;
    }
    Ok(Some(Account { origin, me, key: host()?.keys().relay_public().map_err(|e| e.to_string())? }))
}

/// Opens the browser. Returns what it has to show as well.
#[tauri::command]
pub async fn remote_login(app: AppHandle) -> Result<String, String> {
    use tauri_plugin_opener::OpenerExt;
    let keys = host()?.keys();
    let origin = accounts::origin(&load_settings(&app).relay).await.map_err(|e| e.to_string())?.ok_or("This relay has no accounts")?;
    let Login { code, url } = accounts::begin(&origin, &keys, DeviceKind::Mde, &computer_name()).await.map_err(|e| e.to_string())?;
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())?;
    Ok(code)
}

#[tauri::command]
pub async fn remote_logout(app: AppHandle) -> Result<(), String> {
    let keys = host()?.keys();
    let Some((origin, me)) = account(&app).await? else { return Ok(()) };
    // What was stopped until now. The list is kept, to be compared with at the next login
    if let Some(me) = me {
        tell_new_devices(&app, &me)?;
    }
    accounts::leave(&origin, &keys).await.map_err(|e| e.to_string())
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
    let settings = change_settings(&app, |settings| (settings.enabled, settings.relay) = (enabled, relay))?;
    if !enabled {
        return Ok(());
    }
    let result = tauri::async_runtime::spawn_blocking(move || connect(&app, &settings.relay, turn)).await;
    result.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct PairingCode {
    /// Of a QR code, `1` for dark.
    rows: Vec<String>,
    /// What it says, for a device without a camera.
    text: String,
}

#[tauri::command]
pub async fn remote_pair() -> Result<PairingCode, String> {
    let text = host()?.start_pairing().map_err(|e| e.to_string())?;
    let code = qrcode::QrCode::new(&text).map_err(|e| e.to_string())?;
    let dark = |color| if color == qrcode::Color::Dark { '1' } else { '0' };
    let rows = code.to_colors().chunks(code.width()).map(|row| row.iter().copied().map(dark).collect()).collect();
    Ok(PairingCode { rows, text })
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
    revoke_with(|host| host.revoke(&key))
}

fn revoke_with(revoke: impl Fn(&Host) -> Result<(), remote_link::Error>) -> Result<(), String> {
    let asked = host()?;
    let result = revoke(&asked);
    // It may have been started again meanwhile, with the phone still in its list
    if let Ok(current) = host()
        && !Arc::ptr_eq(&asked, &current)
    {
        return revoke(&current).map_err(|e| e.to_string());
    }
    result.map_err(|e| e.to_string())
}

/// Somebody is at the Mac, so the terminal gets its own size again.
#[tauri::command]
pub async fn remote_unfit(id: u32) {
    if let Ok(host) = host() {
        host.unfit(id);
    }
}

/// Let a phone type, or only look again.
#[tauri::command]
pub async fn remote_allow_typing(key: String, allow: bool) -> Result<(), String> {
    let asked = host()?;
    let result = asked.allow_typing(&key, allow);
    if !allow
        && let Ok(current) = host()
        && !Arc::ptr_eq(&asked, &current)
    {
        return current.allow_typing(&key, false).map_err(|e| e.to_string());
    }
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Device, Forbidden, PICTURE_AGE, Settings, keep_picture};

    #[test]
    fn tells_only_of_devices_that_are_new() {
        use super::{DeviceKind, Me, accounts, gone_devices, new_devices};
        let keys = |keys: &[&str]| keys.iter().map(|key| key.to_string()).collect::<Vec<_>>();
        assert!(gone_devices(None, &keys(&["a"])).is_empty());
        assert_eq!(gone_devices(Some(&keys(&["a", "b"])), &keys(&["b", "c"])), ["a"]);
        let device = |key: &str| accounts::Device { key: key.into(), kind: DeviceKind::Mdr, name: format!("name {key}"), added: 0, seen: None };
        let me = Me { name: "a".into(), devices: vec![device("a"), device("b")] };
        assert!(new_devices(None, &me).is_empty());
        assert!(new_devices(Some(&["b".into(), "a".into(), "c".into()]), &me).is_empty());
        assert_eq!(new_devices(Some(&["a".into()]), &me), ["name b"]);
    }

    #[test]
    fn keeps_a_picture_for_a_while() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("phone-pictures");
        assert!(keep_picture(&folder, b"#!/bin/sh").is_err());
        let first = keep_picture(&folder, b"\xff\xd8\xff\xe0").unwrap();
        assert!(first.ends_with(".jpg"));
        assert_eq!(std::fs::read(&first).unwrap(), b"\xff\xd8\xff\xe0");
        let second = keep_picture(&folder, b"\x89PNG\r\n").unwrap();
        assert!(second.ends_with(".png") && std::fs::exists(&first).unwrap());
        let old = std::time::SystemTime::now() - PICTURE_AGE * 2;
        std::fs::File::open(&first).unwrap().set_modified(old).unwrap();
        keep_picture(&folder, b"\xff\xd8\xff").unwrap();
        assert!(!std::fs::exists(&first).unwrap() && std::fs::exists(&second).unwrap());
    }

    fn phone(key: &str, may_type: bool) -> Device {
        Device { name: String::new(), noise: key.into(), relay: String::new(), added: 0, may_type, push: None }
    }

    #[test]
    fn what_was_forbidden_stays_so_whatever_the_keychain_says() {
        let mut settings = Settings::default();
        settings.forbid("a", Forbidden::Typing);
        settings.forbid("c", Forbidden::Everything);
        let mut settings: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        let mut devices = vec![phone("a", true), phone("b", true), phone("c", true)];
        settings.restrict(&mut devices);
        assert_eq!(devices, [phone("a", false), phone("b", true)]);
        settings.readmit("c");
        let mut devices = vec![phone("c", false)];
        settings.restrict(&mut devices);
        assert_eq!(devices, [phone("c", false)]);
    }

    #[test]
    fn keeps_the_latest() {
        let mut settings = Settings::default();
        for n in 0..=100 {
            settings.forbid(&n.to_string(), Forbidden::Everything);
        }
        settings.forbid("1", Forbidden::Everything);
        assert_eq!((settings.revoked.len(), settings.revoked[0].as_str(), settings.revoked[99].as_str()), (100, "2", "1"));
    }
}
