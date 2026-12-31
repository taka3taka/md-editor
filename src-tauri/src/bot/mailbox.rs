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
use super::guard::{self, Decision, Use};
use super::memory::{self, Cause};
use super::runs::working_bots;
use super::{BOTS, Bot, Bots, Phase, background, changed, chats, context, lock, orders};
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
const MAX_ANSWERS: usize = 6_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Hook {
    /// A conversation started, went on, or was cut short.
    Start,
    /// The same, for the memory.
    Memory,
    /// And for the open items.
    Work,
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
enum Question {
    Hook { hook: Hook, session: String },
    /// What the bot wants the app to do.
    Order {
        args: Vec<String>,
        /// By a run, which its conversation does not see.
        run: bool,
    },
    /// Whether a run may use a tool.
    Use(Use),
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Answer {
    /// To be added to the conversation, or what became of an order.
    text: Option<String>,
    /// It was refused, for this reason.
    refused: Option<String>,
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
    let text = ask(home, &Question::Hook { hook, session })?.text?;
    if hook == Hook::Stop {
        // The bot goes on with it
        return Some(serde_json::json!({ "decision": "block", "reason": text }).to_string());
    }
    let event = input["hook_event_name"].as_str()?;
    Some(serde_json::json!({ "hookSpecificOutput": { "hookEventName": event, "additionalContext": text } }).to_string())
}

/// Whether a run may use the tool that `input` tells of. Without an answer it may not.
fn guard(home: &Path, agent: &str, input: &str) -> Option<String> {
    let input: serde_json::Value = serde_json::from_str(input).unwrap_or_default();
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_string();
    let given = &input["tool_input"];
    let tool = text(&input["tool_name"]);
    let command = match tool.as_str() {
        name if name.starts_with("mcp__") => given.to_string(),
        "Glob" => text(&given["pattern"]),
        _ => text(&given["command"]),
    };
    // The pattern of Glob is a path as well, that of Grep is not
    let named = ["file_path", "path", "notebook_path", if tool == "Glob" { "pattern" } else { "" }];
    let paths = named.iter().filter_map(|name| given[name].as_str()).map(str::to_string).collect();
    let answer = ask(home, &Question::Use(Use { tool, command, paths, cwd: text(&input["cwd"]) }));
    let answer = answer.unwrap_or(Answer { text: None, refused: Some("MD-E が応答しないため、使えません。".into()) });
    let decision = match answer.refused {
        None if answer.text.is_none() => return None,
        Some(reason) => serde_json::json!({ "hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": reason }),
        // Codex decides by itself about what is not refused
        None if agent == "codex" => return None,
        None => serde_json::json!({ "hookEventName": "PreToolUse", "permissionDecision": "allow" }),
    };
    Some(serde_json::json!({ "hookSpecificOutput": decision }).to_string())
}

/// Run as the command of a bot when asked to; returns false for a normal start.
pub fn run_command() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(FLAG) {
        return false;
    }
    let args: Vec<String> = args.collect();
    if let [word, data] = args.as_slice() && word == background::WORD {
        background::run(Path::new(data));
        return true;
    }
    let home = std::env::var_os(HOME).unwrap_or_default();
    let home = Path::new(&home);
    let run = std::env::var(super::runs::RUN).ok();
    if !matches!(args.first().map(String::as_str), Some("hook" | "guard")) {
        return order(home, args, run.is_some());
    }
    // Read to the end, or the agent fails to write it
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let answer = match (args[0].as_str(), args.get(1), run) {
        // A run was told everything when it started
        ("hook", Some(name), None) => hook(home, name, &input),
        ("guard", _, Some(agent)) => guard(home, &agent, &input),
        _ => None,
    };
    if let Some(answer) = answer {
        println!("{answer}");
    }
    true
}

fn order(home: &Path, args: Vec<String>, run: bool) -> bool {
    let refused = match ask(home, &Question::Order { args, run }) {
        Some(Answer { refused: None, text }) => {
            println!("{}", text.unwrap_or_default());
            return true;
        }
        Some(Answer { refused: Some(reason), .. }) => reason,
        None if home.as_os_str().is_empty() => "このコマンドは、MD-E のボットの会話の中で使います。".into(),
        None => "MD-E が応答しません。".into(),
    };
    eprintln!("{refused}");
    std::process::exit(1)
}

fn answer(bots: &Bots, bot: &Bot, home: &Path, question: &Question) -> rusqlite::Result<Answer> {
    let result = match question {
        Question::Hook { hook, session } => return hooked(bots, bot, home, *hook, session).map(|text| Answer { text, refused: None }),
        Question::Order { args, run } => {
            let done = orders::perform(bots, bot, home, args);
            if !run {
                context::knows_work(&bots.store, bot)?;
            }
            done
        }
        Question::Use(wanted) => {
            match guard::decide(&bots.store, &bots.root, bot, &super::home::command_path(), wanted) {
                Decision::Allow => Ok(String::new()),
                Decision::Leave => return Ok(Answer::default()),
                Decision::Refuse(reason) => {
                    guard::note_denied(&bots.store, &bot.id, wanted)?;
                    Err(reason)
                }
            }
        }
    };
    Ok(match result {
        Ok(text) => Answer { text: Some(text), refused: None },
        Err(reason) => Answer { text: None, refused: Some(reason) },
    })
}

/// The conversation in a terminal, for the guard of the memory.
const CHAT: &str = "chat";

fn hooked(bots: &Bots, bot: &Bot, home: &Path, hook: Hook, session: &str) -> rusqlite::Result<Option<String>> {
    let id = bot.id.as_str();
    let text = match hook {
        Hook::Start => {
            bots.store.set_chat(id, session)?;
            // Also when it was cut short in the middle of an answer
            super::began(id);
            Some(context::start(&bots.store, bot, home, session)?)
        }
        Hook::Memory => Some(context::start_memory(&bots.store, bot, home, session)?),
        Hook::Work => context::start_work(&bots.store, bot, session)?,
        Hook::Prompt => {
            // Hooks that were trusted only now missed the start
            bots.store.set_chat(id, session)?;
            bots.store.count_prompt(id)?;
            super::phase(id, Phase::Busy);
            memory::begin(&bots.store, bot, home, CHAT)?;
            context::update(&bots.store, bot, home, session)?
        }
        Hook::Stop => {
            // The first answer is only the greeting
            bots.store.end_first_run(id)?;
            memory::finish(&bots.store, bot, home, CHAT, Cause::Bot)?;
            // Answers that came meanwhile; it goes on with them
            let told = bots.store.take_untold(id, true, MAX_ANSWERS)?;
            match told {
                Some(_) => memory::begin(&bots.store, bot, home, CHAT)?,
                None => super::phase(id, Phase::Ready),
            }
            told
        }
        Hook::Broken => {
            memory::finish(&bots.store, bot, home, CHAT, Cause::Bot)?;
            super::phase(id, Phase::Ready);
            None
        }
        Hook::Compact => {
            bots.store.forget_given(id)?;
            None
        }
    };
    Ok(text)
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
        let question = json.and_then(|json| serde_json::from_slice::<Question>(&json).ok());
        // Conversations are open in the app, which has to know what they do
        if background::is_here() && matches!(question, Some(Question::Hook { .. })) {
            continue;
        }
        // What cannot be removed would be answered again and again
        if inbox.remove(&name).is_err() {
            continue;
        }
        let Some(question) = question.filter(|question| !matches!(question, Question::Hook { session, .. } if !is_uuid(session))) else { continue };
        any = true;
        // An order before this one may have changed the bot
        let Ok(Some(bot)) = bots.store.bot(id) else { return any };
        let answer = answer(bots, &bot, &home, &question).unwrap_or_else(|error| Answer { text: None, refused: Some(error.to_string()) });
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
                    open.extend(working_bots());
                    if open.is_empty() {
                        thread::park();
                        continue;
                    }
                    open.sort();
                    open.dedup();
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
    use crate::bot::create;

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

    #[test]
    fn a_conversation_hears_what_a_run_did_but_not_what_it_did_itself() {
        let dir = tempfile::tempdir().unwrap();
        let (bots, home) = setup(dir.path());
        asked(&bots, &home, "prompt", "UserPromptSubmit").unwrap();
        let add = |title: &str, run: bool| {
            let bot = bots.store.bot(ID).unwrap().unwrap();
            let args = ["item", "add", "--title", title].map(String::from).to_vec();
            assert_eq!(answer(&bots, &bot, &home, &Question::Order { args, run }).unwrap().refused, None);
        };
        add("own", false);
        assert_eq!(asked(&bots, &home, "prompt", "UserPromptSubmit"), None);
        add("by a run", true);
        let told = asked(&bots, &home, "prompt", "UserPromptSubmit").unwrap();
        assert!(told.to_string().contains("by a run"));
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
        fs::write(&left, format!(r#"{{"hook":{{"hook":"start","session":"{SESSION}"}}}}"#)).unwrap();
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
        fs::write(inbox.join("session.json"), r#"{"hook":{"hook":"start","session":"../x"}}"#).unwrap();
        fs::write(dir.path().join("elsewhere"), "kept").unwrap();
        std::os::unix::fs::symlink(dir.path().join("elsewhere"), inbox.join("link.json")).unwrap();
        assert!(!serve(&bots, ID));
        assert_eq!(fs::read_dir(inbox).unwrap().count(), 0);
        assert!(dir.path().join("elsewhere").exists());
        assert_eq!(hook(&home, "prompt", "not json"), None);
        assert_eq!(hook(&home, "unknown", &input("Stop")), None);
    }
}
