//! Bots: an agent with a name, a character and a memory of its own.
//!
//! A bot is a record, a folder that holds its character (`SOUL.md`) and memory
//! (`MEMORY.md`), and a conversation of Claude Code or Codex in that folder.
//! Hooks of the agent ask this app what to add to the conversation; `mailbox`
//! carries the questions and answers.

mod background;
mod commands;
mod context;
mod cron;
mod folder;
mod guard;
mod home;
mod items;
mod made;
mod mailbox;
mod mcp;
mod memory;
mod orders;
mod proposals;
#[cfg(target_os = "macos")]
pub use proposals::is_visible;
mod runs;
mod store;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::agent::{self, AgentKind, AgentLaunch};
pub use mailbox::run_command;
pub use mcp::run_server;
use store::Store;

/// What a bot may do in a conversation without asking.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    #[default]
    Ask,
    /// Edit files in its work folders.
    Edit,
    /// The agent judges by itself.
    Auto,
}

#[derive(Debug, Default, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    /// Name of its folder.
    pub folder: String,
    pub agent: AgentKind,
    pub model: String,
    pub effort: String,
    pub permission: Permission,
    /// One folder per line.
    pub work_dirs: String,
    /// Its user has not got an answer from it yet, apart from the greeting.
    pub first_run: bool,
    /// Its conversation, empty before the first one.
    pub chat_session_id: String,
}

impl Bot {
    fn check(&self) -> Result<(), String> {
        let length = self.name.chars().count();
        if self.name.trim().is_empty() || length > 64 || self.name.chars().any(char::is_control) {
            return Err("invalidName".into());
        }
        if self.agent == AgentKind::Gemini {
            return Err("unsupportedAgent".into());
        }
        if self.work_dirs().any(|dir| !Path::new(dir).is_absolute() || !Path::new(dir).is_dir()) {
            return Err("invalidFolder".into());
        }
        Ok(())
    }

    /// With its work folders where they really are now. A link in the place of
    /// one would lead somewhere else later.
    fn settled(self) -> Result<Self, String> {
        self.check()?;
        let work_dirs = self.real_work_dirs()?.iter().map(|dir| dir.to_string_lossy()).collect::<Vec<_>>().join("\n");
        Ok(Self { work_dirs, ..self })
    }

    /// The work folders without links, which could be changed later.
    fn real_work_dirs(&self) -> Result<Vec<PathBuf>, String> {
        let dirs = self.work_dirs().map(|dir| Path::new(dir).canonicalize()).collect::<Result<Vec<_>, _>>().map_err(|_| "invalidFolder")?;
        // They are kept one per line
        if dirs.iter().any(|dir| dir.to_str().is_none_or(|dir| dir.chars().any(char::is_control) || dir.trim() != dir)) {
            return Err("invalidFolder".into());
        }
        // There it could change what the hooks run, and the other bots
        let own = agent::home_dir().map(|home| home.join(".md-e")).unwrap_or_default();
        let own = own.canonicalize().unwrap_or(own);
        if self.permission != Permission::Ask && dirs.iter().any(|dir| own.starts_with(dir) || dir.starts_with(&own)) {
            return Err("ownFolder".into());
        }
        Ok(dirs)
    }

    fn work_dirs(&self) -> impl Iterator<Item = &str> {
        self.work_dirs.lines().map(str::trim).filter(|dir| !dir.is_empty())
    }
}

/// The folder of a bot and the command its hooks run.
#[derive(Debug, Default, Clone)]
pub struct BotHome {
    pub dir: PathBuf,
    pub command: PathBuf,
}

/// All bots of this user. `root` holds a folder for each.
struct Bots {
    root: PathBuf,
    store: Store,
}

/// The conversation of a bot that is open in a terminal.
struct Chat {
    bot: String,
    kind: AgentKind,
    since: Instant,
    /// A hook was heard. Without that the agent may be waiting to be trusted.
    heard: bool,
    phase: Phase,
    /// Its user typed something that was not sent yet, as far as one can tell.
    typed: bool,
}

/// What the agent in a conversation does, by its hooks.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    /// Not known yet.
    Starting,
    /// It works, or asks for a permission.
    Busy,
    /// It waits for something to be said.
    Ready,
}

impl Chat {
    fn set(&mut self, phase: Phase) {
        self.phase = phase;
        // What was typed is sent now. What is typed during an answer stays there after it
        self.typed &= phase != Phase::Busy;
    }

    fn write(&mut self, data: &str) {
        // Terminals answer questions of a program, and tell where the mouse and the focus are
        let report = data.starts_with("\x1b[") && (matches!(data, "\x1b[I" | "\x1b[O") || data[2..].starts_with(['?', '<', '>']) || data.ends_with(['R', 'c', 'n']));
        if report || data.starts_with("\x1b]") || data.starts_with("\x1bP") {
            return;
        }
        // Answers to what the agent asks while it works
        let choice = matches!(data, "\r" | "\t" | "\x1b" | "\x1b[A" | "\x1b[B" | "\x1bOA" | "\x1bOB") || (data.len() == 1 && data.as_bytes()[0].is_ascii_digit());
        self.typed |= !(self.phase == Phase::Busy && choice);
    }

    /// Whether something may be sent to it. Enter would accept what Codex may be asking.
    fn waits(&self) -> bool {
        self.phase == Phase::Ready && !self.typed && self.kind == AgentKind::Claude
    }
}

fn phase(bot: &str, phase: Phase) {
    chats().values_mut().filter(|chat| chat.bot == bot).for_each(|chat| chat.set(phase));
}

/// A conversation began. When that is told in the middle of an answer, the answer goes on.
fn began(bot: &str) {
    chats().values_mut().filter(|chat| chat.bot == bot && chat.phase == Phase::Starting).for_each(|chat| chat.set(Phase::Ready));
}

/// Something was written into a terminal, by a person or by the terminal itself.
pub fn typed(terminal: u32, data: &str) {
    if let Some(chat) = chats().get_mut(&terminal) {
        chat.write(data);
    }
}

/// Tell the conversation that there is something to hear. What it is comes with
/// the hook, so that nothing is lost when this does not arrive.
fn nudge(bot: &str) {
    let ready = chats().iter_mut().find(|(_, chat)| chat.bot == bot && chat.waits()).map(|(id, chat)| {
        // Not twice, and nothing on top of it
        chat.typed = true;
        *id
    });
    let Some(id) = ready else { return };
    std::thread::spawn(move || {
        if crate::terminal::write_for_bot(id, context::NUDGE).is_ok() {
            // An agent takes text that comes together with Enter for pasted
            std::thread::sleep(std::time::Duration::from_millis(400));
            let _ = crate::terminal::write_for_bot(id, "\r");
        }
    });
}

/// Told by the system, unless the user looks at the app anyway.
fn notify(title: &str, body: &str) {
    if background::is_here() {
        return background::notify(title, body);
    }
    use tauri_plugin_notification::NotificationExt;
    let Some(app) = APP.get() else { return };
    let (app, title, body) = (app.clone(), title.to_string(), body.to_string());
    // Asked for with the bots locked, which the window may wait for
    std::thread::spawn(move || {
        let looking = app.get_webview_window("main").is_some_and(|window| window.is_focused().unwrap_or(false));
        if !looking {
            let _ = app.notification().builder().title(title).body(body).show();
        }
    });
}

static BOTS: OnceLock<Mutex<Bots>> = OnceLock::new();
static APP: OnceLock<AppHandle> = OnceLock::new();

fn chats() -> MutexGuard<'static, HashMap<u32, Chat>> {
    static CHATS: OnceLock<Mutex<HashMap<u32, Chat>>> = OnceLock::new();
    lock(CHATS.get_or_init(Default::default))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn open(data: &Path) -> Result<Bots, String> {
    let root = agent::home_dir().ok_or("No home folder")?.join(".md-e").join("bots");
    let store = Store::open(&data.join("bots.sqlite")).map_err(|e| e.to_string())?;
    Ok(Bots { root, store })
}

/// Other processes write there, too: a run while the app was closed, and agents that propose something.
fn notice() {
    let Some(bots) = BOTS.get() else { return };
    let look = || {
        let bots = lock(bots);
        let version: i64 = bots.store.db().pragma_query_value(None, "data_version", |row| row.get(0)).unwrap_or_default();
        (version, proposals::newest(&bots))
    };
    let made = || made::latest(&lock(bots)).unwrap_or_default();
    let (mut version, mut newest) = look();
    let mut made_last = made().first().map_or(0, |one| one.id);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let now = look();
        if now.0 != version {
            let shown = made_last;
            for one in made().iter().rev().filter(|one| one.id > shown) {
                // Elsewhere it could be anything, so the user decides
                let place = APP.get().and_then(crate::create::place);
                if place.is_some_and(|place| Path::new(&one.path).canonicalize().is_ok_and(|path| path.starts_with(place))) {
                    show_made(one);
                }
                notify("MD-E", &format!("「{}」ができました", one.title));
                made_last = one.id;
            }
            changed();
        }
        if now.1 > newest {
            notify("MD-E", "AI からボットの提案が届きました。右上のロボットのアイコンから確かめてください");
        }
        (version, newest) = now;
    }
}

/// Show the file in the window, and tell the phone. Returns false when it is nothing the window shows.
fn show_made(made: &made::Made) -> bool {
    let path = Path::new(&made.path);
    let shows = path.is_file() && path.extension().is_some_and(crate::commands::is_openable_extension);
    if let Some(app) = APP.get().filter(|_| shows) {
        crate::file_association::handle_open_file_event(app, crate::types::OpenFileEvent { file_path: made.path.clone(), show: true });
    }
    shows
}

/// Opened when it is first needed, so that nothing is made for those who have no bots.
fn bots(app: &AppHandle) -> Result<MutexGuard<'static, Bots>, String> {
    static OPENING: Mutex<()> = Mutex::new(());
    let opening = lock(&OPENING);
    if BOTS.get().is_none() {
        let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        let _ = BOTS.set(Mutex::new(open(&data)?));
        let _ = APP.set(app.clone());
        runs::watch(data);
        std::thread::spawn(notice);
    }
    drop(opening);
    Ok(lock(BOTS.get().ok_or("No bots")?))
}

fn changed() {
    if let Some(app) = APP.get() {
        let _ = app.emit("bots-changed", ());
    }
}

/// `path` between single quotes for a shell.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}

/// The hooks a bot needs, by the name of the event. The commands are the same
/// for every bot, because Codex asks the user to trust each different one.
fn hooks(home: &BotHome, kind: AgentKind) -> Vec<(&'static str, String)> {
    let mut hooks = vec![
        ("SessionStart", "start"),
        ("SessionStart", "memory"),
        ("SessionStart", "work"),
        ("UserPromptSubmit", "prompt"),
        ("Stop", "stop"),
        ("Interrupt", "broken"),
    ];
    match kind {
        AgentKind::Claude => hooks.push(("StopFailure", "broken")),
        // Claude Code starts the session again, with the hooks above
        _ => hooks.push(("PostCompact", "compact")),
    }
    let mut hooks: Vec<_> = hooks.into_iter().map(|(event, name)| (event, format!("{} hook {name}", quoted(&home.command)))).collect();
    if kind == AgentKind::Codex {
        // Only runs need it, but it has to be trusted in a conversation first
        hooks.push(("PreToolUse", guard_command(home)));
    }
    hooks
}

/// Asked before every tool that a run wants to use. When it is gone or fails,
/// a run is refused everything, but a conversation goes on.
fn guard_command(home: &BotHome) -> String {
    format!("{} guard || [ -z \"${}\" ] || exit 2", quoted(&home.command), runs::RUN)
}

/// Add what a bot needs to the settings of Claude Code.
pub fn claude_settings(home: &BotHome, settings: &mut serde_json::Value) {
    for (event, command) in hooks(home, AgentKind::Claude) {
        let entry = serde_json::json!({ "hooks": [{ "type": "command", "command": command, "timeout": 10 }] });
        match settings["hooks"][event].as_array_mut() {
            Some(entries) => entries.push(entry),
            None => settings["hooks"][event] = serde_json::json!([entry]),
        }
    }
    // An absolute path starts with two slashes there
    let edit = |file: &str| format!("Edit(/{}/{file})", home.dir.to_string_lossy());
    // Its character and memory are its to write. What can allow itself more is
    // asked about, even when other edits are not
    let allow = ["SOUL.md", "MEMORY.md", "memory/**"].map(edit);
    let ask = ["skills/**", ".claude/**", ".agents/**", ".mde/**", ".codex/**", ".mcp.json", "AGENTS.md", "AGENTS.override.md", "CLAUDE.md", "CLAUDE.local.md"].map(edit);
    let orders = ["mde-bot *".to_string(), format!("{} *", home.command.to_string_lossy()), "~/.md-e/bin/mde-bot *".into()].map(|command| format!("Bash({command})"));
    let allow = [&allow[..], &orders[..]].concat();
    settings["permissions"] = serde_json::json!({ "allow": allow, "ask": ask });
}

/// The hooks as arguments of Codex. A run needs the same as a conversation,
/// because they are trusted by their place among the others.
fn codex_hooks(home: &BotHome) -> Vec<String> {
    let mut events: Vec<(&str, Vec<String>)> = Vec::new();
    for (event, command) in hooks(home, AgentKind::Codex) {
        // A long memory would be put into a file, and only its beginning told
        let limit = if matches!(event, "SessionStart" | "UserPromptSubmit") { ",additionalContextLimit=0" } else { "" };
        // An agent goes on without a hook that takes too long
        let timeout = if event == "PreToolUse" { GUARD_TIMEOUT } else { 10 };
        let hook = format!("{{hooks=[{{type=\"command\",command={},timeout={timeout}{limit}}}]}}", serde_json::json!(command));
        match events.iter_mut().find(|(name, _)| *name == event) {
            Some((_, entries)) => entries.push(hook),
            None => events.push((event, vec![hook])),
        }
    }
    let mut args: Vec<String> = events
        .into_iter()
        .flat_map(|(event, entries)| ["-c".to_string(), format!("hooks.{event}=[{}]", entries.join(","))])
        .collect();
    // It has a memory already
    args.extend(["--disable", "memories"].map(String::from));
    args
}

/// Add what a bot needs to the arguments of Codex.
pub fn codex_args(home: &BotHome, launch: &AgentLaunch) -> Vec<String> {
    let mut args = codex_hooks(home);
    if launch.permission_mode == CODEX_SANDBOX {
        args.extend(["--ask-for-approval", "on-request"].map(String::from));
    }
    args
}

/// Seconds. It gives up by itself long before.
const GUARD_TIMEOUT: u32 = 600;
const CODEX_SANDBOX: &str = "workspace-write";

/// Make the folder of a bot ready for its agent. Tells where it is, and the work folders.
fn ready(bots: &Bots, bot: &Bot) -> Result<(PathBuf, Vec<PathBuf>), String> {
    bot.check()?;
    let work_dirs = bot.real_work_dirs()?;
    // The user chose these places, not where a link leads now
    if !work_dirs.iter().map(PathBuf::as_path).eq(bot.work_dirs().map(Path::new)) {
        return Err("invalidFolder".into());
    }
    let dir = bots.root.join(&bot.folder);
    // The mark of the owner comes first
    home::renew(&dir, bot)?;
    let agent = if bot.agent == AgentKind::Codex { "codex" } else { "claude" };
    if bots.store.started_with(&bot.id).map_err(|e| e.to_string())?.is_some_and(|before| before != agent) {
        home::change_agent(&dir)?;
        home::renew(&dir, bot)?;
    }
    // Only now, or what could not be put aside would be there the next time
    bots.store.set_started_with(&bot.id, agent).map_err(|e| e.to_string())?;
    Ok((dir, work_dirs))
}

/// Fill in a launch from the record of the bot, whatever the page asked for.
fn prepare(bots: &Bots, launch: &mut AgentLaunch, command: PathBuf) -> Result<(), String> {
    let bot = bots.store.bot(&launch.bot).map_err(|e| e.to_string())?.ok_or("deleted")?;
    let (dir, work_dirs) = ready(bots, &bot)?;
    launch.kind = bot.agent;
    launch.model = bot.model.clone();
    launch.effort = bot.effort.clone();
    launch.name = bot.name.clone();
    launch.permission_mode = match (bot.agent, bot.permission) {
        (AgentKind::Claude, Permission::Ask) => "manual",
        (AgentKind::Claude, Permission::Edit) => "acceptEdits",
        (AgentKind::Claude, Permission::Auto) => "auto",
        (_, Permission::Auto) => "approve-for-me",
        (_, _) => CODEX_SANDBOX,
    }
    .into();
    // Codex writes into added folders without asking
    let told_only = bot.agent == AgentKind::Codex && bot.permission == Permission::Ask;
    launch.add_dirs = if told_only { String::new() } else { work_dirs.iter().map(|dir| dir.to_string_lossy()).collect::<Vec<_>>().join("\n") };
    launch.add_dirs_memory = false;
    launch.system_prompt.clear();
    launch.extra_args.clear();
    launch.remote_control = false;
    if !bot.chat_session_id.is_empty() {
        launch.session_id = bot.chat_session_id.clone();
    }
    // The bot itself could have named the conversation of another
    match bot.agent {
        AgentKind::Codex if !crate::codex::belongs_to(&dir, &launch.session_id) => launch.session_id.clear(),
        // It needs an id, and this one is as new as the terminal
        AgentKind::Claude if !crate::claude::belongs_to(&dir, &launch.session_id) => launch.session_id = launch.uid.clone(),
        _ => {}
    }
    // Codex tells the page its conversation even when the hooks may not run
    let known = !bot.chat_session_id.is_empty() || (bot.agent == AgentKind::Codex && !launch.session_id.is_empty());
    // An answer that came while the conversation was closed
    let waits = !bot.first_run && !bots.store.untold(&bot.id, true).map_err(|e| e.to_string())?.is_empty();
    launch.prompt = match (bot.first_run && !known, waits) {
        (true, _) => context::KICKOFF.into(),
        (_, true) => context::NUDGE.into(),
        _ => String::new(),
    };
    launch.bot_home = Some(BotHome { dir, command });
    Ok(())
}

const CLOSING: std::time::Duration = std::time::Duration::from_secs(3);

/// Turn the launch of a bot into that of its agent. Others are left as they are.
pub fn prepare_launch(app: &AppHandle, launch: &mut AgentLaunch) -> Result<(), String> {
    if launch.bot.is_empty() {
        return Ok(());
    }
    // Two agents in one conversation would lose what the other said. When it is
    // started again, the one before may still be closing
    let since = Instant::now();
    while chats().values().any(|chat| chat.bot == launch.bot) {
        if since.elapsed() > CLOSING {
            return Err("openAlready".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let command = home::install_command()?;
    prepare(&*bots(app)?, launch, command)
}

/// Whether a file that the user edits may be saved. In the folder of a bot, the
/// agent could have put a link to another place there.
pub fn check_saved(path: &Path) -> Result<(), String> {
    let Some(root) = agent::home_dir().map(|home| home.join(".md-e").join("bots")) else { return Ok(()) };
    check_saved_in(&root, path)
}

fn check_saved_in(root: &Path, path: &Path) -> Result<(), String> {
    // By where they really are, as there are other ways to write the same path
    let Ok(root) = root.canonicalize() else { return Ok(()) };
    if path.components().any(|step| step == std::path::Component::ParentDir) {
        return Err("Failed to save file: the path contains \"..\"".into());
    }
    let mut above: Vec<&Path> = path.ancestors().collect();
    above.reverse();
    let inside = above.into_iter().find(|dir| dir.canonicalize().is_ok_and(|real| real.starts_with(&root)));
    let Some((inside, below)) = inside.and_then(|dir| Some((dir, path.strip_prefix(dir).ok()?))) else { return Ok(()) };
    let mut at = inside.to_path_buf();
    for step in below.components() {
        at.push(step);
        if !matches!(step, std::path::Component::Normal(_)) || std::fs::symlink_metadata(&at).is_ok_and(|data| data.is_symlink()) {
            return Err("Failed to save file: a link in the folder of a bot is not followed".into());
        }
    }
    Ok(())
}

/// The user saved a file. When it is the memory of a bot, the facts that are gone stay away.
pub fn saved(path: &Path, before: &[u8], after: &[u8]) {
    let Some(bots) = BOTS.get().filter(|_| path.ends_with("MEMORY.md") && before != after) else { return };
    let bots = lock(bots);
    let Some(home) = path.parent().and_then(|home| home.canonicalize().ok()) else { return };
    let bot = bots.store.bots().unwrap_or_default().into_iter().find(|bot| bots.root.join(&bot.folder).canonicalize().is_ok_and(|dir| dir == home));
    if let Some(bot) = bot {
        let _ = memory::saved_by_owner(&bots.store, &bot, &String::from_utf8_lossy(before), &String::from_utf8_lossy(after));
        changed();
    }
}

/// What a bot needs in the environment of its agent.
pub fn environment(home: &BotHome, command: &mut CommandBuilder) {
    command.env(mailbox::HOME, &home.dir);
    // Two memories would contradict each other
    command.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
}

/// A terminal with a bot was opened.
pub fn opened(terminal: u32, bot: &str, kind: AgentKind) {
    chats().insert(terminal, Chat { bot: bot.into(), kind, since: Instant::now(), heard: false, phase: Phase::Starting, typed: false });
    mailbox::listen();
    changed();
}

pub fn closed(terminal: u32) {
    if chats().remove(&terminal).is_some() {
        changed();
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatState {
    Closed,
    Open,
    /// The agent did not run the hooks yet.
    Silent,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotView {
    #[serde(flatten)]
    bot: Bot,
    dir: PathBuf,
    memory_lines: usize,
    chat: ChatState,
    /// Questions that wait for the user.
    attention: usize,
    /// A run is at work.
    running: bool,
}

/// An agent takes some seconds to start.
const SILENT_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

fn chat_state(bot: &Bot) -> ChatState {
    match chats().values().find(|chat| chat.bot == bot.id) {
        None => ChatState::Closed,
        // Codex runs the first hooks only when something is said. It has run them before
        Some(_) if bot.agent == AgentKind::Codex && !bot.chat_session_id.is_empty() => ChatState::Open,
        Some(chat) if !chat.heard && chat.since.elapsed() > SILENT_AFTER => ChatState::Silent,
        Some(_) => ChatState::Open,
    }
}

#[tauri::command]
pub async fn bots_list(app: AppHandle) -> Result<Vec<BotView>, String> {
    // The page asks at every start
    if !any(&app) {
        return Ok(Vec::new());
    }
    let bots = bots(&app)?;
    let all = bots.store.bots().map_err(|e| e.to_string())?;
    let working = runs::running_bots(&bots.store).unwrap_or_default();
    Ok(all
        .into_iter()
        .map(|bot| {
            let dir = bots.root.join(&bot.folder);
            let attention = items::attention(&bots.store, &bot.id).unwrap_or_default();
            BotView { attention, running: working.contains(&bot.id), memory_lines: context::memory_lines(&dir), chat: chat_state(&bot), dir, bot }
        })
        .collect())
}

#[tauri::command]
pub async fn bot_create(app: AppHandle, id: String, bot: Bot, role: String) -> Result<(), String> {
    if !agent::is_uuid(&id) {
        return Err("Invalid bot".into());
    }
    let bots = bots(&app)?;
    create(&bots, Bot { id, ..bot }, &role)?;
    drop(bots);
    changed();
    Ok(())
}

fn create(bots: &Bots, bot: Bot, role: &str) -> Result<Bot, String> {
    let bot = Bot { name: bot.name.trim().into(), first_run: true, chat_session_id: String::new(), ..bot };
    let bot = bot.settled()?;
    let bot = Bot { folder: home::free_folder(&bots.root, &bot.name, &bot.id), ..bot };
    home::create(&bots.root.join(&bot.folder), &bot, role)?;
    bots.store.add(&bot).map_err(|e| e.to_string())?;
    Ok(bot)
}

/// Change the settings of a bot. They apply when its conversation is opened the next time.
#[tauri::command]
pub async fn bot_update(app: AppHandle, bot: Bot) -> Result<(), String> {
    let bots = bots(&app)?;
    update(&bots, bot)?;
    drop(bots);
    changed();
    Ok(())
}

fn update(bots: &Bots, change: Bot) -> Result<(), String> {
    let before = bots.store.bot(&change.id).map_err(|e| e.to_string())?.ok_or("deleted")?;
    // An agent cannot go on with the conversation of another
    let chat_session_id = if before.agent == change.agent { before.chat_session_id } else { String::new() };
    let bot = Bot { name: change.name.trim().into(), folder: before.folder, first_run: before.first_run, chat_session_id, ..change }.settled()?;
    home::renew(&bots.root.join(&bot.folder), &bot)?;
    bots.store.update(&bot).map_err(|e| e.to_string())
}

/// Forget a bot. Its folder stays.
#[tauri::command]
pub async fn bot_delete(app: AppHandle, id: String) -> Result<(), String> {
    let bots = bots(&app)?;
    runs::stop(&bots.store, &id, None);
    let _ = proposals::forget(&bots, &id);
    bots.store.delete(&id).map_err(|e| e.to_string())?;
    drop(bots);
    changed();
    runs::look();
    Ok(())
}

pub use runs::quit;

/// Whether there ever was a bot.
fn any(app: &AppHandle) -> bool {
    app.path().app_data_dir().is_ok_and(|data| data.join("bots.sqlite").is_file())
}

/// Schedules run without anybody looking at the bots.
pub fn start(app: &AppHandle) {
    if cfg!(target_os = "macos") && any(app) {
        // Opening them is all, which begins to watch the clock
        drop(bots(app));
    }
}

/// What agents made, the newest first.
#[tauri::command]
pub async fn made_list(app: AppHandle) -> Result<Vec<made::Made>, String> {
    made::latest(&*bots(&app)?).map_err(|e| e.to_string())
}

/// The same for the menu bar, which makes nothing for those who have no bots.
#[cfg(target_os = "macos")]
pub fn made_lately() -> Vec<(i64, String)> {
    let Some(bots) = BOTS.get() else { return Vec::new() };
    made::latest(&lock(bots)).unwrap_or_default().into_iter().map(|one| (one.id, one.title)).collect()
}

/// Open the site in the browser, or the file here. What the window does not show is pointed out in its folder.
#[tauri::command]
pub async fn made_open(app: AppHandle, id: i64) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let made = made::get(&*bots(&app)?, id).map_err(|e| e.to_string())?;
    if !made.url.is_empty() {
        return app.opener().open_url(made.url, None::<&str>).map_err(|e| e.to_string());
    }
    if show_made(&made) { Ok(()) } else { app.opener().reveal_item_in_dir(made.path).map_err(|e| e.to_string()) }
}

/// All that the page of a bot shows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotPage {
    items: Vec<items::Item>,
    schedules: Vec<runs::Schedule>,
    runs: Vec<runs::Run>,
    history: Vec<memory::Change>,
    allowed: Vec<String>,
    commands: Vec<commands::Registered>,
}

#[tauri::command]
pub async fn bot_page(app: AppHandle, id: String) -> Result<BotPage, String> {
    let bots = bots(&app)?;
    let store = &bots.store;
    let page = || -> rusqlite::Result<BotPage> {
        Ok(BotPage {
            items: items::list(store, &id, 50)?,
            schedules: runs::schedules(store, &id)?,
            runs: runs::runs(store, &id, 50)?,
            history: memory::history(store, &id, 100)?,
            allowed: guard::all_allowed(store, &id)?,
            commands: commands::all(store, &id)?,
        })
    };
    page().map_err(|e| e.to_string())
}

/// Do something for the user with the bot `id`, and let the page know.
fn with_bot<T>(app: &AppHandle, id: &str, act: impl FnOnce(&Bots, &Bot) -> Result<T, String>) -> Result<T, String> {
    let bots = bots(app)?;
    let bot = bots.store.bot(id).map_err(|e| e.to_string())?.ok_or("deleted")?;
    let result = act(&bots, &bot);
    drop(bots);
    changed();
    result
}

/// Answer a question. Tells whether the conversation has to be opened for the bot to hear it.
#[tauri::command]
pub async fn bot_answer(app: AppHandle, id: String, question: i64, text: String) -> Result<bool, String> {
    with_bot(&app, &id, |bots, bot| items::answer(&bots.store, bot, question, &text))?;
    nudge(&id);
    Ok(!chats().values().any(|chat| chat.bot == id))
}

#[tauri::command]
pub async fn bot_set_item(app: AppHandle, id: String, number: i64, status: items::Status) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| items::set_by_owner(&bots.store, bot, number, status))
}

#[tauri::command]
pub async fn bot_undo_memory(app: AppHandle, id: String, change: i64) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| memory::undo(&bots.store, bot, &bots.root.join(&bot.folder), change))
}

#[tauri::command]
pub async fn bot_save_schedule(app: AppHandle, id: String, schedule: Option<i64>, title: String, prompt: String, cron: String, enabled: bool) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| runs::save(&bots.store, bot, schedule, &title, &prompt, &cron, enabled, false).map(|_| ()))?;
    runs::look();
    Ok(())
}

#[tauri::command]
pub async fn bot_enable_schedule(app: AppHandle, id: String, schedule: i64, enabled: bool) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| runs::enable(&bots.store, bot, schedule, enabled))?;
    runs::look();
    Ok(())
}

#[tauri::command]
pub async fn bot_remove_schedule(app: AppHandle, id: String, schedule: i64) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| runs::remove(&bots.store, &bot.id, schedule))?;
    runs::look();
    Ok(())
}

#[tauri::command]
pub async fn bot_run_now(app: AppHandle, id: String, schedule: i64) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| runs::run_now(&bots.store, bot, schedule))?;
    runs::look();
    Ok(())
}

#[tauri::command]
pub async fn bot_stop_run(app: AppHandle, id: String, run: i64) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| { runs::stop(&bots.store, &bot.id, Some(run)); Ok(()) })
}

#[tauri::command]
pub async fn bot_allow_tool(app: AppHandle, id: String, tool: String, allow: bool) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| guard::allow(&bots.store, &bot.id, &tool, allow))
}

/// What agents proposed, for the user to allow.
#[tauri::command]
pub async fn bot_proposals(app: AppHandle) -> Result<Vec<proposals::Proposal>, String> {
    if !any(&app) {
        return Ok(Vec::new());
    }
    proposals::waiting(&*bots(&app)?).map_err(|e| e.to_string())
}

/// Tells which bot it is for. `id` is for a new one.
#[tauri::command]
pub async fn bot_allow_proposal(app: AppHandle, proposal: i64, id: String) -> Result<String, String> {
    if !agent::is_uuid(&id) {
        return Err("Invalid bot".into());
    }
    let bot = proposals::allow(&*bots(&app)?, proposal, &id);
    changed();
    runs::look();
    bot
}

#[tauri::command]
pub async fn bot_decline_proposal(app: AppHandle, proposal: i64) -> Result<(), String> {
    let done = proposals::decline(&*bots(&app)?, proposal);
    changed();
    done
}

#[tauri::command]
pub async fn bot_add_command(app: AppHandle, id: String, command: String) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| commands::add(&bots.store, bot, &bots.root.join(&bot.folder), &command))
}

#[tauri::command]
pub async fn bot_remove_command(app: AppHandle, id: String, command: i64) -> Result<(), String> {
    with_bot(&app, &id, |bots, bot| commands::remove(&bots.store, &bot.id, command))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";

    fn bots(root: &Path) -> Bots {
        Bots { root: root.join("bots"), store: Store::open(&root.join("bots.sqlite")).unwrap() }
    }

    fn bot(name: &str) -> Bot {
        Bot { id: ID.into(), name: name.into(), ..Default::default() }
    }

    fn launched(bots: &Bots) -> AgentLaunch {
        let mut launch = AgentLaunch { bot: ID.into(), extra_args: "--dangerously-skip-permissions".into(), ..Default::default() };
        prepare(bots, &mut launch, "/a b/mde-bot".into()).unwrap();
        launch
    }

    #[test]
    fn refuses_what_would_not_work() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        for name in ["", "  ", "a\nb", &"あ".repeat(65)] {
            assert_eq!(create(&bots, bot(name), "").unwrap_err(), "invalidName");
        }
        let work = |dirs: &str| create(&bots, Bot { work_dirs: dirs.into(), ..bot("a") }, "").unwrap_err();
        assert_eq!(work("relative"), "invalidFolder");
        assert_eq!(work("/no/such/folder"), "invalidFolder");
        assert_eq!(create(&bots, Bot { agent: AgentKind::Gemini, ..bot("a") }, "").unwrap_err(), "unsupportedAgent");
        assert!(bots.store.bots().unwrap().is_empty());
    }

    #[test]
    fn the_record_decides_how_the_agent_starts() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        let work = dir.path().canonicalize().unwrap().to_string_lossy().into_owned();
        create(&bots, Bot { work_dirs: format!("{work}\n\n"), ..bot("ミナ") }, "").unwrap();
        let launch = launched(&bots);
        assert_eq!((launch.permission_mode.as_str(), launch.add_dirs.as_str(), launch.extra_args.as_str()), ("manual", work.as_str(), ""));
        assert_eq!(launch.prompt, context::KICKOFF);

        // Codex would write into the folder without asking
        let saved = bots.store.bot(ID).unwrap().unwrap();
        update(&bots, Bot { agent: AgentKind::Codex, ..saved.clone() }).unwrap();
        let launch = launched(&bots);
        assert_eq!((launch.permission_mode.as_str(), launch.add_dirs.as_str()), (CODEX_SANDBOX, ""));
        assert!(codex_args(launch.bot_home.as_ref().unwrap(), &launch).ends_with(&["--ask-for-approval".into(), "on-request".into()]));
        update(&bots, Bot { agent: AgentKind::Codex, permission: Permission::Edit, ..saved }).unwrap();
        assert_eq!(launched(&bots).add_dirs, work);
    }

    #[test]
    fn the_conversation_goes_on_until_the_agent_changes() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        create(&bots, bot("a"), "").unwrap();
        bots.store.set_chat(ID, "11111111-89ab-cdef-0123-456789abcdef").unwrap();
        let launch = launched(&bots);
        assert_eq!((launch.session_id.as_str(), launch.prompt.as_str()), ("11111111-89ab-cdef-0123-456789abcdef", ""));
        // The page may have an older idea of the conversation
        update(&bots, Bot { name: "b".into(), ..bot("a") }).unwrap();
        assert_eq!(launched(&bots).session_id, "11111111-89ab-cdef-0123-456789abcdef");
        update(&bots, Bot { agent: AgentKind::Codex, ..bot("b") }).unwrap();
        assert_eq!(launched(&bots).session_id, "");
    }

    #[test]
    fn a_deleted_bot_does_not_start_but_keeps_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        let made = create(&bots, bot("a"), "").unwrap();
        bots.store.delete(ID).unwrap();
        let mut launch = AgentLaunch { bot: ID.into(), ..Default::default() };
        assert!(prepare(&bots, &mut launch, PathBuf::new()).is_err());
        assert!(bots.root.join(made.folder).join("SOUL.md").is_file());
    }

    #[test]
    fn what_the_last_agent_left_stays_out_even_after_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let bots = bots(dir.path());
        let made = create(&bots, bot("a"), "").unwrap();
        let home = bots.root.join(made.folder);
        update(&bots, Bot { agent: AgentKind::Codex, ..bot("a") }).unwrap();
        launched(&bots);
        std::fs::write(home.join(".claude/settings.json"), "{}").unwrap();
        update(&bots, bot("a")).unwrap();
        let set_writable = |mode| std::fs::set_permissions(&home, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
        set_writable(0o500);
        let mut launch = AgentLaunch { bot: ID.into(), ..Default::default() };
        assert!(prepare(&bots, &mut launch, PathBuf::new()).is_err());
        set_writable(0o700);
        launched(&bots);
        assert!(!home.join(".claude/settings.json").exists());
    }

    #[test]
    fn a_link_that_the_bot_left_is_not_saved_through() {
        let dir = tempfile::tempdir().unwrap();
        let (root, home) = (dir.path().join("bots"), dir.path().join("bots/a"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("SOUL.md"), "").unwrap();
        std::os::unix::fs::symlink(dir.path().join(".zprofile"), home.join("MEMORY.md")).unwrap();
        std::os::unix::fs::symlink(dir.path(), home.join("memory")).unwrap();
        let check = |file: &str| check_saved_in(&root, &root.join(file)).is_ok();
        assert!(check("a/SOUL.md") && check("a/new.md"));
        assert!(!check("a/MEMORY.md") && !check("a/memory/x.md") && !check("a/../../x.md"));
        assert!(check_saved_in(&root, &dir.path().join("elsewhere.md")).is_ok());
        // Another way to the same place
        std::os::unix::fs::symlink(&root, dir.path().join("other")).unwrap();
        assert!(check_saved_in(&root, &dir.path().join("other/a/SOUL.md")).is_ok());
        for file in ["other/a/MEMORY.md", "other/a/memory/x.md", "bots/../bots/a/MEMORY.md"] {
            assert!(check_saved_in(&root, &dir.path().join(file)).is_err(), "{file}");
        }
    }

    #[test]
    fn asks_about_files_that_could_allow_the_bot_more() {
        let home = BotHome { dir: "/b".into(), command: "/c".into() };
        let mut settings = serde_json::json!({ "hooks": { "SessionStart": [1] } });
        claude_settings(&home, &mut settings);
        assert_eq!(settings["hooks"]["SessionStart"].as_array().unwrap().len(), 4);
        let allowed = ["Edit(//b/SOUL.md)", "Edit(//b/MEMORY.md)", "Edit(//b/memory/**)", "Bash(mde-bot *)", "Bash(/c *)", "Bash(~/.md-e/bin/mde-bot *)"];
        assert_eq!(settings["permissions"]["allow"], serde_json::json!(allowed));
        for file in ["skills/**", ".claude/**", ".agents/**"] {
            assert!(settings["permissions"]["ask"].as_array().unwrap().contains(&format!("Edit(//b/{file})").into()));
        }
    }

    #[test]
    fn is_not_spoken_to_while_it_works_or_its_user_types() {
        let chat = |kind| Chat { bot: "a".into(), kind, since: Instant::now(), heard: true, phase: Phase::Starting, typed: false };
        let mut claude = chat(AgentKind::Claude);
        assert!(!claude.waits());
        claude.set(Phase::Ready);
        for report in ["\x1b[I", "\x1b[?1;2c", "\x1b[<0;1;1M", "\x1b]10;rgb:0/0/0\x1b\\"] {
            claude.write(report);
        }
        assert!(claude.waits());
        claude.write("a");
        assert!(!claude.waits());
        claude.set(Phase::Busy);
        assert!(!claude.waits());
        // Allowed something, which leaves nothing behind
        ["\x1b[B", "1", "\r"].iter().for_each(|data| claude.write(data));
        claude.set(Phase::Ready);
        assert!(claude.waits());
        // Began to write the next message during the answer
        claude.set(Phase::Busy);
        claude.write("次");
        claude.set(Phase::Ready);
        assert!(!claude.waits());
        let mut codex = chat(AgentKind::Codex);
        codex.set(Phase::Ready);
        assert!(!codex.waits());
    }

    #[test]
    fn hook_commands_are_the_same_for_every_bot() {
        let home = |dir: &str| BotHome { dir: dir.into(), command: "/it's/mde-bot".into() };
        let launch = AgentLaunch::default();
        assert_eq!(codex_args(&home("/a"), &launch), codex_args(&home("/b"), &launch));
        let args = codex_args(&home("/a"), &launch);
        assert!(args.contains(&r#"hooks.Stop=[{hooks=[{type="command",command="'/it'\\''s/mde-bot' hook stop",timeout=10}]}]"#.to_string()), "{args:?}");
        assert!(!args.iter().any(|arg| arg.contains("bypass")));
    }
}
