//! Bots: an agent with a name, a character and a memory of its own.
//!
//! A bot is a record, a folder that holds its character (`SOUL.md`) and memory
//! (`MEMORY.md`), and a conversation of Claude Code or Codex in that folder.
//! Hooks of the agent ask this app what to add to the conversation; `mailbox`
//! carries the questions and answers.

mod context;
mod folder;
mod home;
mod mailbox;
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
    since: Instant,
    /// A hook was heard. Without that the agent may be waiting to be trusted.
    heard: bool,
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

/// Opened when it is first needed, so that nothing is made for those who have no bots.
fn bots(app: &AppHandle) -> Result<MutexGuard<'static, Bots>, String> {
    if BOTS.get().is_none() {
        let root = agent::home_dir().ok_or("No home folder")?.join(".md-e").join("bots");
        let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        let store = Store::open(&data.join("bots.sqlite")).map_err(|e| e.to_string())?;
        // Another thread may have been faster, with the same file
        let _ = BOTS.set(Mutex::new(Bots { root, store }));
        let _ = APP.set(app.clone());
    }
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
        ("UserPromptSubmit", "prompt"),
        ("Stop", "stop"),
        ("Interrupt", "broken"),
    ];
    match kind {
        AgentKind::Claude => hooks.push(("StopFailure", "broken")),
        // Claude Code starts the session again, with the hooks above
        _ => hooks.push(("PostCompact", "compact")),
    }
    hooks.into_iter().map(|(event, name)| (event, format!("{} hook {name}", quoted(&home.command)))).collect()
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
    // Its character and memory are its to write. Skills are not, as one can allow
    // itself more. An absolute path starts with two slashes there
    let own = ["SOUL.md", "MEMORY.md", "memory/**"].map(|file| format!("Edit(/{}/{file})", home.dir.to_string_lossy()));
    settings["permissions"] = serde_json::json!({ "allow": own });
}

/// Add what a bot needs to the arguments of Codex.
pub fn codex_args(home: &BotHome, launch: &AgentLaunch) -> Vec<String> {
    let mut events: Vec<(&str, Vec<String>)> = Vec::new();
    for (event, command) in hooks(home, AgentKind::Codex) {
        let hook = format!("{{hooks=[{{type=\"command\",command={},timeout=10}}]}}", serde_json::json!(command));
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
    if launch.permission_mode == CODEX_SANDBOX {
        args.extend(["--ask-for-approval", "on-request"].map(String::from));
    }
    args
}

const CODEX_SANDBOX: &str = "workspace-write";

/// Fill in a launch from the record of the bot, whatever the page asked for.
fn prepare(bots: &Bots, launch: &mut AgentLaunch, command: PathBuf) -> Result<(), String> {
    let bot = bots.store.bot(&launch.bot).map_err(|e| e.to_string())?.ok_or("This bot was deleted")?;
    let dir = bots.root.join(&bot.folder);
    home::renew(&dir, &bot)?;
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
    launch.add_dirs = if told_only { String::new() } else { bot.work_dirs().collect::<Vec<_>>().join("\n") };
    launch.add_dirs_memory = false;
    launch.system_prompt.clear();
    launch.extra_args.clear();
    launch.remote_control = false;
    if !bot.chat_session_id.is_empty() {
        launch.session_id = bot.chat_session_id.clone();
    }
    launch.prompt = if bot.first_run && bot.chat_session_id.is_empty() { context::KICKOFF.into() } else { String::new() };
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
            return Err("The conversation of this bot is open already".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let command = home::install_command()?;
    prepare(&*bots(app)?, launch, command)
}

/// What a bot needs in the environment of its agent.
pub fn environment(home: &BotHome, command: &mut CommandBuilder) {
    command.env(mailbox::HOME, &home.dir);
    // Two memories would contradict each other
    command.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
}

/// A terminal with a bot was opened.
pub fn opened(terminal: u32, bot: &str) {
    chats().insert(terminal, Chat { bot: bot.into(), since: Instant::now(), heard: false });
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
}

/// An agent takes some seconds to start.
const SILENT_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

fn chat_state(bot: &str) -> ChatState {
    match chats().values().find(|chat| chat.bot == bot) {
        None => ChatState::Closed,
        Some(chat) if !chat.heard && chat.since.elapsed() > SILENT_AFTER => ChatState::Silent,
        Some(_) => ChatState::Open,
    }
}

#[tauri::command]
pub async fn bots_list(app: AppHandle) -> Result<Vec<BotView>, String> {
    let bots = bots(&app)?;
    let all = bots.store.bots().map_err(|e| e.to_string())?;
    Ok(all
        .into_iter()
        .map(|bot| {
            let dir = bots.root.join(&bot.folder);
            BotView { memory_lines: context::memory_lines(&dir), chat: chat_state(&bot.id), dir, bot }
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
    bot.check()?;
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
    let before = bots.store.bot(&change.id).map_err(|e| e.to_string())?.ok_or("This bot was deleted")?;
    // An agent cannot go on with the conversation of another
    let chat_session_id = if before.agent == change.agent { before.chat_session_id } else { String::new() };
    let bot = Bot { name: change.name.trim().into(), folder: before.folder, first_run: before.first_run, chat_session_id, ..change };
    bot.check()?;
    home::renew(&bots.root.join(&bot.folder), &bot)?;
    bots.store.update(&bot).map_err(|e| e.to_string())
}

/// Forget a bot. Its folder stays.
#[tauri::command]
pub async fn bot_delete(app: AppHandle, id: String) -> Result<(), String> {
    bots(&app)?.store.delete(&id).map_err(|e| e.to_string())?;
    changed();
    Ok(())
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
        let work = dir.path().to_string_lossy().into_owned();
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
    fn hook_commands_are_the_same_for_every_bot() {
        let home = |dir: &str| BotHome { dir: dir.into(), command: "/it's/mde-bot".into() };
        let launch = AgentLaunch::default();
        assert_eq!(codex_args(&home("/a"), &launch), codex_args(&home("/b"), &launch));
        let args = codex_args(&home("/a"), &launch);
        assert!(args.contains(&r#"hooks.Stop=[{hooks=[{type="command",command="'/it'\\''s/mde-bot' hook stop",timeout=10}]}]"#.to_string()), "{args:?}");
        assert!(!args.iter().any(|arg| arg.contains("bypass")));
    }
}
