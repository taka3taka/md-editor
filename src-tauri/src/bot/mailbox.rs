//! How the hooks of a bot reach the app: this executable, run with `--mde-bot`,
//! puts a question into the folder of the bot and waits for the answer.
//!
//! Files work from inside the sandbox of an agent too, and the folder a
//! question lies in tells which bot asks. An agent runs as the same user as the
//! app, so this keeps bots apart but does not lock one in.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use super::{BOTS, Bots, changed, chats, context, lock};
use crate::agent::is_uuid;

pub const FLAG: &str = "--mde-bot";
/// Tells the command in which folder its bot lives.
pub const HOME: &str = "MDE_BOT_HOME";

const INBOX: &str = ".mde/inbox";
const OUTBOX: &str = ".mde/outbox";
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// The user waits while a hook runs.
const PATIENCE: Duration = Duration::from_secs(2);
/// Whoever asked longer ago has given up, and must not count as told.
const TOO_OLD: Duration = Duration::from_millis(1_500);
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Hook {
    /// A conversation started, went on, or was cut short.
    Start,
    /// The same, for the memory.
    Memory,
    /// The user said something.
    Prompt,
    /// The answer is finished, failed or was stopped.
    Stop,
    /// The conversation was cut short without a new start.
    Compact,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Question {
    hook: Hook,
    session: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Answer {
    /// To be added to the conversation.
    text: Option<String>,
}

/// Seen by others only when it is complete.
fn put(dir: &Path, name: &str, content: &impl Serialize) -> std::io::Result<PathBuf> {
    let (new, file) = (dir.join(format!("{name}.new")), dir.join(format!("{name}.json")));
    fs::write(&new, serde_json::to_vec(content)?)?;
    fs::rename(new, &file)?;
    Ok(file)
}

fn ask(home: &Path, question: &Question) -> Option<Answer> {
    let name = format!("{}-{}", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos());
    let asked = put(&home.join(INBOX), &name, question).ok()?;
    let answer = home.join(OUTBOX).join(format!("{name}.json"));
    let since = Instant::now();
    while since.elapsed() < PATIENCE {
        if let Ok(json) = fs::read(&answer) {
            let _ = fs::remove_file(&answer);
            return serde_json::from_slice(&json).ok();
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = fs::remove_file(asked);
    None
}

/// The answer to a hook called `name`, in the form Claude Code and Codex want.
/// Whatever goes wrong, the conversation has to go on, so there may be none.
fn hook(home: &Path, name: &str, input: &str) -> Option<String> {
    let input: serde_json::Value = serde_json::from_str(input).ok()?;
    let hook = serde_json::from_value(name.into()).ok()?;
    let session = input["session_id"].as_str().filter(|id| is_uuid(id))?.to_string();
    let text = ask(home, &Question { hook, session })?.text?;
    let event = input["hook_event_name"].as_str()?;
    Some(serde_json::json!({ "hookSpecificOutput": { "hookEventName": event, "additionalContext": text } }).to_string())
}

/// Run as the command of a bot when asked to; returns false for a normal start.
pub fn run_command() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(FLAG) {
        return false;
    }
    let (kind, name) = (args.next(), args.next());
    // Read to the end, or the agent fails to write it
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    if let (Some("hook"), Some(name), Some(home)) = (kind.as_deref(), name, std::env::var_os(HOME)) {
        if let Some(answer) = hook(Path::new(&home), &name, &input) {
            println!("{answer}");
        }
    }
    true
}

fn answer(bots: &Bots, id: &str, home: &Path, question: &Question) -> rusqlite::Result<Answer> {
    let Some(bot) = bots.store.bot(id)? else { return Ok(Answer::default()) };
    let session = question.session.as_str();
    let text = match question.hook {
        Hook::Start => {
            bots.store.set_chat(id, session)?;
            Some(context::start(&bots.store, &bot, home, session)?)
        }
        Hook::Memory => Some(context::start_memory(&bots.store, home, session)?),
        Hook::Prompt => {
            // Hooks that were trusted only now missed the start
            bots.store.set_chat(id, session)?;
            context::update(&bots.store, &bot, home, session)?
        }
        Hook::Stop => {
            bots.store.end_first_run(id)?;
            None
        }
        Hook::Compact => {
            bots.store.forget_given(session)?;
            None
        }
    };
    Ok(Answer { text })
}

fn age(file: &Path) -> Option<Duration> {
    let data = fs::symlink_metadata(file).ok()?;
    if !data.is_file() || data.len() > MAX_BYTES {
        return None;
    }
    // A clock that was set back makes it new
    Some(data.modified().ok()?.elapsed().unwrap_or_default())
}

/// Answer what lies in the folder of one bot. Tells whether there was anything.
fn serve(bots: &Bots, id: &str) -> bool {
    let Ok(Some(bot)) = bots.store.bot(id) else { return false };
    let home = bots.root.join(&bot.folder);
    let mut any = false;
    let mut files: Vec<PathBuf> = fs::read_dir(home.join(INBOX)).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    files.sort();
    for file in files.iter().filter(|file| file.extension().is_some_and(|ext| ext == "json")) {
        let fresh = age(file).is_some_and(|age| age < TOO_OLD);
        let json = if fresh { fs::read(file).ok() } else { None };
        let _ = fs::remove_file(file);
        let Some(question) = json.and_then(|json| serde_json::from_slice::<Question>(&json).ok()).filter(|question| is_uuid(&question.session)) else { continue };
        let Some(name) = file.file_stem().and_then(|name| name.to_str()) else { continue };
        any = true;
        let answer = answer(bots, id, &home, &question).unwrap_or_default();
        let _ = put(&home.join(OUTBOX), name, &answer);
    }
    any
}

/// Remove what was left behind when nobody waited any more.
fn tidy(home: &Path) {
    for entry in [INBOX, OUTBOX].iter().flat_map(|dir| fs::read_dir(home.join(dir)).into_iter().flatten().flatten()) {
        let old = entry.metadata().and_then(|data| data.modified()).is_ok_and(|time| time.elapsed().is_ok_and(|age| age > Duration::from_secs(60)));
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Look for questions as long as a bot is open.
pub fn listen() {
    static LISTENER: OnceLock<thread::Thread> = OnceLock::new();
    LISTENER
        .get_or_init(|| {
            thread::spawn(|| {
                loop {
                    let mut open: Vec<String> = chats().values().map(|chat| chat.bot.clone()).collect();
                    if open.is_empty() {
                        thread::park();
                        continue;
                    }
                    open.sort();
                    for id in open {
                        let Some(bots) = BOTS.get() else { continue };
                        if serve(&lock(bots), &id) {
                            for chat in chats().values_mut().filter(|chat| chat.bot == id) {
                                chat.heard = true;
                            }
                            changed();
                        }
                    }
                    thread::sleep(LOOK_EVERY);
                }
            })
            .thread()
            .clone()
        })
        .unpark();
    if let Some(bots) = BOTS.get() {
        let bots = lock(bots);
        for bot in bots.store.bots().unwrap_or_default() {
            tidy(&bots.root.join(bot.folder));
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::bot::store::Store;
    use crate::bot::{Bot, create};

    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const SESSION: &str = "11111111-89ab-cdef-0123-456789abcdef";

    fn setup(dir: &Path) -> (Bots, PathBuf) {
        let bots = Bots { root: dir.join("bots"), store: Store::open(&dir.join("bots.sqlite")).unwrap() };
        let bot = create(&bots, Bot { id: ID.into(), name: "ミナ".into(), ..Default::default() }, "猫の話をする").unwrap();
        let home = bots.root.join(bot.folder);
        (bots, home)
    }

    fn input(event: &str) -> String {
        serde_json::json!({ "session_id": SESSION, "hook_event_name": event, "prompt": "secret" }).to_string()
    }

    /// Ask as the command does while the app looks.
    fn asked(bots: &Bots, home: &Path, name: &'static str, event: &str) -> Option<serde_json::Value> {
        let (from, input) = (home.to_path_buf(), input(event));
        let asking = thread::spawn(move || hook(&from, name, &input));
        while !asking.is_finished() {
            serve(bots, ID);
            thread::sleep(Duration::from_millis(5));
        }
        asking.join().unwrap().map(|json| serde_json::from_str(&json).unwrap())
    }

    #[test]
    fn a_conversation_hears_who_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let (bots, home) = setup(dir.path());
        let start = asked(&bots, &home, "start", "SessionStart").unwrap();
        assert_eq!(start["hookSpecificOutput"]["hookEventName"], "SessionStart");
        let text = start["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
        assert!(text.contains("猫の話をする") && text.contains("最初の会話"));
        assert_eq!(bots.store.bot(ID).unwrap().unwrap().chat_session_id, SESSION);
        assert!(asked(&bots, &home, "memory", "SessionStart").is_some());
        assert_eq!(asked(&bots, &home, "prompt", "UserPromptSubmit"), None);
        assert_eq!(asked(&bots, &home, "stop", "Stop"), None);
        assert!(!bots.store.bot(ID).unwrap().unwrap().first_run);
        for dir in [INBOX, OUTBOX] {
            assert_eq!(fs::read_dir(home.join(dir)).unwrap().count(), 0);
        }
    }

    #[test]
    fn gives_up_when_the_app_does_not_answer() {
        let dir = tempfile::tempdir().unwrap();
        let (bots, home) = setup(dir.path());
        let begin = Instant::now();
        assert_eq!(hook(&home, "prompt", &input("UserPromptSubmit")), None);
        assert!(begin.elapsed() < PATIENCE + Duration::from_secs(1));
        assert_eq!(fs::read_dir(home.join(INBOX)).unwrap().count(), 0);
        // One that nobody waits for does not count as told
        let left = put(&home.join(INBOX), "left", &Question { hook: Hook::Start, session: SESSION.into() }).unwrap();
        fs::File::open(&left).unwrap().set_modified(SystemTime::now() - Duration::from_secs(10)).unwrap();
        assert!(!serve(&bots, ID));
        assert!(!left.exists());
        assert_eq!(bots.store.bot(ID).unwrap().unwrap().chat_session_id, "");
    }

    #[test]
    fn ignores_what_is_no_question() {
        let dir = tempfile::tempdir().unwrap();
        let (bots, home) = setup(dir.path());
        let inbox = home.join(INBOX);
        fs::write(inbox.join("broken.json"), "{").unwrap();
        fs::write(inbox.join("large.json"), vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        fs::write(inbox.join("session.json"), r#"{"hook":"start","session":"../x"}"#).unwrap();
        fs::write(dir.path().join("elsewhere"), "kept").unwrap();
        std::os::unix::fs::symlink(dir.path().join("elsewhere"), inbox.join("link.json")).unwrap();
        assert!(!serve(&bots, ID));
        assert_eq!(fs::read_dir(inbox).unwrap().count(), 0);
        assert!(dir.path().join("elsewhere").exists());
        assert_eq!(hook(&home, "prompt", "not json"), None);
        assert_eq!(hook(&home, "unknown", &input("Stop")), None);
    }
}
