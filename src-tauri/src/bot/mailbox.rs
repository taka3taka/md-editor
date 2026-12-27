//! How the hooks of a bot reach the app: this executable, run with `--mde-bot`,
//! puts a question into the folder of the bot and waits for the answer.
//!
//! Files work from inside the sandbox of an agent too, and the folder a
//! question lies in tells which bot asks. An agent runs as the same user as the
//! app, so this keeps bots apart but does not lock one in.

use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use super::folder::Folder;
use super::{BOTS, Bots, changed, chats, context, lock};
use crate::agent::is_uuid;

pub const FLAG: &str = "--mde-bot";
/// Tells the command in which folder its bot lives.
pub const HOME: &str = "MDE_BOT_HOME";

const INBOX: [&str; 2] = [".mde", "inbox"];
const OUTBOX: [&str; 2] = [".mde", "outbox"];
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// The user waits while a hook runs.
const PATIENCE: Duration = Duration::from_secs(2);
/// Whoever asked longer ago has given up, and must not count as told.
const TOO_OLD: Duration = Duration::from_millis(1_500);
const MAX_BYTES: u64 = 64 * 1024;
const MAX_AT_ONCE: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Hook {
    /// A conversation started, went on, or was cut short.
    Start,
    /// The same, for the memory.
    Memory,
    /// The user said something.
    Prompt,
    /// The answer is finished.
    Stop,
    /// The answer failed or was stopped by the user.
    Broken,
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

fn ask(home: &Path, question: &Question) -> Option<Answer> {
    let name = format!("{}-{}.json", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos());
    let (inbox, outbox) = (Folder::open(home, &INBOX).ok()?, Folder::open(home, &OUTBOX).ok()?);
    inbox.write(&name, &serde_json::to_vec(question).ok()?).ok()?;
    let since = Instant::now();
    while since.elapsed() < PATIENCE {
        if let Ok(json) = outbox.read(&name, MAX_BYTES) {
            let _ = outbox.remove(&name);
            return serde_json::from_slice(&json).ok();
        }
        thread::sleep(Duration::from_millis(20));
    }
    let _ = inbox.remove(&name);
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
        Hook::Memory => Some(context::start_memory(&bots.store, &bot, home, session)?),
        Hook::Prompt => {
            // Hooks that were trusted only now missed the start
            bots.store.set_chat(id, session)?;
            bots.store.count_prompt(id)?;
            context::update(&bots.store, &bot, home, session)?
        }
        Hook::Stop => {
            // The first answer is only the greeting
            bots.store.end_first_run(id)?;
            None
        }
        Hook::Broken => None,
        Hook::Compact => {
            bots.store.forget_given(id)?;
            None
        }
    };
    Ok(Answer { text })
}

/// None for what is no file, or comes from the future.
fn age(folder: &Folder, name: &str) -> Option<Duration> {
    folder.changed(name).ok()?.elapsed().ok()
}

/// Answer what lies in the folder of one bot. Tells whether there was anything.
fn serve(bots: &Bots, id: &str) -> bool {
    let Ok(Some(bot)) = bots.store.bot(id) else { return false };
    let home = bots.root.join(&bot.folder);
    let (Ok(inbox), Ok(outbox)) = (Folder::open(&home, &INBOX), Folder::open(&home, &OUTBOX)) else { return false };
    let mut names = inbox.names().unwrap_or_default();
    names.retain(|name| name.ends_with(".json"));
    names.sort();
    let mut any = false;
    // The rest has its turn when the other bots had theirs
    for name in names.into_iter().take(MAX_AT_ONCE) {
        let fresh = age(&inbox, &name).is_some_and(|age| age < TOO_OLD);
        let json = if fresh { inbox.read(&name, MAX_BYTES).ok() } else { None };
        // What cannot be removed would be answered again and again
        if inbox.remove(&name).is_err() {
            continue;
        }
        let Some(question) = json.and_then(|json| serde_json::from_slice::<Question>(&json).ok()).filter(|question| is_uuid(&question.session)) else { continue };
        any = true;
        let answer = answer(bots, id, &home, &question).unwrap_or_default();
        let _ = serde_json::to_vec(&answer).map(|json| outbox.write(&name, &json));
    }
    any
}

/// Remove what was left behind when nobody waited any more.
fn tidy(home: &Path) {
    for folder in [INBOX, OUTBOX].iter().filter_map(|steps| Folder::open(home, steps).ok()) {
        for name in folder.names().unwrap_or_default() {
            if age(&folder, &name).is_some_and(|age| age > Duration::from_secs(60)) {
                let _ = folder.remove(&name);
            }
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
    use std::fs;
    use std::path::PathBuf;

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
        // The greeting, an answer that failed, and one that was given
        for (hook, event, first) in [("stop", "Stop", true), ("broken", "StopFailure", true), ("stop", "Stop", false)] {
            assert_eq!(asked(&bots, &home, hook, event), None);
            assert_eq!(bots.store.bot(ID).unwrap().unwrap().first_run, first);
            asked(&bots, &home, "prompt", "UserPromptSubmit");
        }
        for dir in [INBOX, OUTBOX] {
            assert_eq!(fs::read_dir(home.join(dir.join("/"))).unwrap().count(), 0);
        }
    }

    #[test]
    fn gives_up_when_the_app_does_not_answer() {
        let dir = tempfile::tempdir().unwrap();
        let (bots, home) = setup(dir.path());
        let begin = Instant::now();
        assert_eq!(hook(&home, "prompt", &input("UserPromptSubmit")), None);
        assert!(begin.elapsed() < PATIENCE + Duration::from_secs(1));
        assert_eq!(fs::read_dir(home.join(INBOX.join("/"))).unwrap().count(), 0);
        // One that nobody waits for does not count as told
        let left = home.join(INBOX.join("/")).join("left.json");
        fs::write(&left, format!(r#"{{"hook":"start","session":"{SESSION}"}}"#)).unwrap();
        fs::File::open(&left).unwrap().set_modified(SystemTime::now() - Duration::from_secs(10)).unwrap();
        assert!(!serve(&bots, ID));
        assert!(!left.exists());
        assert_eq!(bots.store.bot(ID).unwrap().unwrap().chat_session_id, "");
    }

    #[test]
    fn ignores_what_is_no_question() {
        let dir = tempfile::tempdir().unwrap();
        let (bots, home) = setup(dir.path());
        let inbox = home.join(INBOX.join("/"));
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
