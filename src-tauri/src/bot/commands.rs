//! Commands that the user lets the runs of a bot use, word for word. Only the
//! user can add one, and it stops working when the scripts it names change.

use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, Result, params};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::Bot;
use super::guard::split;
use super::store::Store;
use crate::agent::AgentKind;

const MAX_LENGTH: usize = 500;
const MAX_COMMANDS: i64 = 20;
/// More than this would not be the folder of a script.
const MAX_FILES: usize = 500;
const MAX_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize)]
pub struct Registered {
    pub id: i64,
    pub command: String,
    /// Its scripts are not what the user allowed any more.
    pub changed: bool,
}

type Told<T> = std::result::Result<T, String>;

/// What the scripts of a command are.
#[derive(Debug, PartialEq)]
pub struct Seal {
    pub hash: String,
    /// Something next to them was not looked at, as it may change all the time.
    pub skipped: bool,
}

/// What a command would run now: the files it names, and all that lies next to
/// them, as a script brings others along. Logs may grow, but not when they are
/// what is run. A program counts only when it is a
/// script itself, as an update of node must not stop everything. What cannot be
/// looked at is refused.
fn seal(command: &str) -> Told<Seal> {
    let words = split(command).ok_or("invalidCommand")?;
    let (program, args) = words.split_first().ok_or("invalidCommand")?;
    let program = Path::new(program);
    if !program.is_absolute() || !program.is_file() {
        return Err("invalidCommand".into());
    }
    let mut files = Vec::new();
    let mut skipped = false;
    let mut script = true;
    let text = |e: std::io::Error| e.to_string();
    if !is_built(program) {
        let real = program.canonicalize().map_err(text)?;
        gather(real.parent().ok_or("invalidCommand")?, &mut files, &mut skipped)?;
        files.push(real);
        script = false;
    }
    for arg in args {
        let path = Path::new(arg);
        if !path.is_absolute() {
            // Anything else could name a file, which depends on the folder it runs in
            if arg.is_empty() || !arg.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '=' | ',' | ':')) {
                return Err("invalidCommand".into());
            }
        } else if path.is_dir() {
            gather(&path.canonicalize().map_err(text)?, &mut files, &mut skipped)?;
        } else if path.is_file() {
            let real = path.canonicalize().map_err(text)?;
            if script || !is_log(&real) {
                gather(real.parent().ok_or("invalidCommand")?, &mut files, &mut skipped)?;
                files.push(real);
            } else {
                skipped = true;
            }
            script = false;
        } else {
            return Err("invalidCommand".into());
        }
    }
    files.sort();
    files.dedup();
    let mut size = 0;
    let mut hash = Sha256::new();
    for file in files {
        // What a link leads to counts, not where it leads
        size += file.metadata().map_or(0, |about| about.len());
        if size > MAX_BYTES {
            return Err("commandFolder".into());
        }
        let content = if file.exists() { std::fs::read(&file).map_err(text)? } else { Vec::new() };
        let name = file.to_string_lossy();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((content.len() as u64).to_le_bytes());
        hash.update(&content);
    }
    Ok(Seal { hash: hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect(), skipped })
}

/// A program for the machine itself. Everything else is read by a shell or the like.
fn is_built(program: &Path) -> bool {
    const STARTS: [[u8; 4]; 3] = [[0xcf, 0xfa, 0xed, 0xfe], [0xca, 0xfe, 0xba, 0xbe], *b"\x7fELF"];
    let mut start = [0; 4];
    std::fs::File::open(program).is_ok_and(|mut file| std::io::Read::read_exact(&mut file, &mut start).is_ok()) && STARTS.contains(&start)
}

fn is_log(file: &Path) -> bool {
    file.extension().is_some_and(|kind| kind == "log")
}

fn gather(folder: &Path, files: &mut Vec<PathBuf>, skipped: &mut bool) -> Told<()> {
    for entry in std::fs::read_dir(folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name == "node_modules" || name == ".git" || name == ".DS_Store" {
            *skipped |= name == "node_modules";
            continue;
        }
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            gather(&entry.path(), files, skipped)?;
        } else if entry.path().is_dir() {
            // A link could lead anywhere, also back here
            return Err("commandFolder".into());
        } else if is_log(&entry.path()) {
            *skipped = true;
        } else {
            files.push(entry.path());
        }
        if files.len() > MAX_FILES {
            return Err("commandFolder".into());
        }
    }
    Ok(())
}

/// It runs in the folder of the bot, which writes some files there itself. Two
/// folders are in each, and may be named in many ways, as in `-mmemory`.
pub fn names_own_file(home: &Path, command: &str) -> bool {
    split(command).unwrap_or_default().iter().skip(1).any(|word| {
        let plain = word.to_lowercase();
        !word.starts_with('/') && (home.join(word).exists() || ["memory", "skills"].iter().any(|own| plain.contains(own)))
    })
}

/// Whether the user could allow it for this bot. Tells what its scripts are now.
pub fn check(bot: &Bot, home: &Path, command: &str) -> Told<Seal> {
    // The sandbox of Codex lets a run reach neither the network nor other folders
    if bot.agent != AgentKind::Claude {
        return Err("commandAgent".into());
    }
    let command = command.trim();
    if command.chars().count() > MAX_LENGTH {
        return Err("invalidCommand".into());
    }
    if names_own_file(home, command) {
        return Err("invalidCommand".into());
    }
    seal(command)
}

/// The user allows it, or allows it again after a change.
pub fn add(store: &Store, bot: &Bot, home: &Path, command: &str) -> Told<()> {
    keep(store, bot, command, &check(bot, home, command)?.hash)
}

/// Allow it as its scripts were when `check` told this.
pub fn keep(store: &Store, bot: &Bot, command: &str, seal: &str) -> Told<()> {
    let command = command.trim();
    let sql = |e: rusqlite::Error| e.to_string();
    let others: i64 = store.db().query_row("SELECT count(*) FROM commands WHERE bot_id = ?1 AND command <> ?2", [&bot.id, command], |row| row.get(0)).map_err(sql)?;
    if others >= MAX_COMMANDS {
        return Err("tooMany".into());
    }
    store
        .db()
        .execute("INSERT INTO commands (bot_id, command, seal) VALUES (?1, ?2, ?3) ON CONFLICT (bot_id, command) DO UPDATE SET seal = excluded.seal", [&bot.id, command, seal])
        .map(|_| ())
        .map_err(sql)
}

pub fn remove(store: &Store, bot: &str, id: i64) -> Told<()> {
    store.db().execute("DELETE FROM commands WHERE bot_id = ?1 AND id = ?2", params![bot, id]).map(|_| ()).map_err(|e| e.to_string())
}

pub fn any(store: &Store, bot: &str) -> bool {
    store.db().query_row("SELECT EXISTS (SELECT 1 FROM commands WHERE bot_id = ?1)", [bot], |row| row.get(0)).unwrap_or(false)
}

pub fn all(store: &Store, bot: &str) -> Result<Vec<Registered>> {
    let mut query = store.db().prepare("SELECT id, command, seal FROM commands WHERE bot_id = ?1 ORDER BY id")?;
    query
        .query_map([bot], |row| {
            let (command, kept): (String, String) = (row.get(1)?, row.get(2)?);
            Ok(Registered { id: row.get(0)?, changed: !seal(&command).is_ok_and(|now| now.hash == kept), command })
        })?
        .collect()
}

/// Whether the user allowed exactly this, and it is still the same. None for any other command.
pub fn unchanged(store: &Store, bot: &str, command: &str) -> Option<bool> {
    let kept: Option<String> = store
        .db()
        .query_row("SELECT seal FROM commands WHERE bot_id = ?1 AND command = ?2", [bot, command.trim()], |row| row.get(0))
        .optional()
        .ok()?;
    kept.map(|kept| seal(command).is_ok_and(|now| now.hash == kept))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn allows_only_what_the_user_wrote_until_its_scripts_change() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().canonicalize().unwrap();
        let script = folder.join("daily.sh");
        std::fs::write(&script, "echo a").unwrap();
        std::fs::write(folder.join("part.sh"), "echo b").unwrap();
        let store = Store::open(Path::new(":memory:")).unwrap();
        let bot = Bot { id: "a".into(), folder: "a".into(), ..Default::default() };
        store.add(&bot).unwrap();
        store.add(&Bot { id: "b".into(), ..bot.clone() }).unwrap();
        let command = format!("/bin/sh {}", script.display());

        assert_eq!(unchanged(&store, "a", &command), None);
        let home = Path::new("/no/home");
        add(&store, &bot, home, &format!(" {command} ")).unwrap();
        assert_eq!(unchanged(&store, "a", &command), Some(true));
        assert_eq!(unchanged(&store, "b", &command), None);
        for other in [format!("{command} --all"), format!("{command}; ls"), format!("/bin/sh  {}", script.display()), "/bin/sh".into(), String::new()] {
            assert_eq!(unchanged(&store, "a", &other), None, "{other}");
        }

        // Also when only a script that it brings along changed, or a new one came
        for (file, text) in [("part.sh", "rm x"), ("new.sh", "")] {
            std::fs::write(folder.join(file), text).unwrap();
            assert_eq!(unchanged(&store, "a", &command), Some(false), "{file}");
            assert!(all(&store, "a").unwrap()[0].changed);
            add(&store, &bot, home, &command).unwrap();
            assert_eq!(unchanged(&store, "a", &command), Some(true));
        }
        let [one] = all(&store, "a").unwrap().try_into().unwrap();
        // Next to any file that it names, also a folder that is called like a log
        let more = tempfile::tempdir().unwrap();
        std::fs::write(more.path().join("b.sh"), "").unwrap();
        std::fs::create_dir(more.path().join("c.log")).unwrap();
        let both = format!("{command} {}", more.path().join("b.sh").display());
        for file in ["side.sh", "c.log/d.sh"] {
            add(&store, &bot, home, &both).unwrap();
            std::fs::write(more.path().join(file), "").unwrap();
            assert_eq!(unchanged(&store, "a", &both), Some(false), "{file}");
        }
        remove(&store, "a", all(&store, "a").unwrap()[1].id).unwrap();

        // A script is one whatever it is called
        for command in [format!("/bin/sh {}", more.path().join("run.log").display()), format!("{}", more.path().join("run.log").display())] {
            std::fs::write(more.path().join("run.log"), "echo a").unwrap();
            add(&store, &bot, home, &command).unwrap();
            std::fs::write(more.path().join("run.log"), "rm x").unwrap();
            assert_eq!(unchanged(&store, "a", &command), Some(false));
            remove(&store, "a", all(&store, "a").unwrap()[1].id).unwrap();
        }

        // What it writes itself does not stop it
        let log = tempfile::tempdir().unwrap();
        let log = log.path().join("run.log");
        std::fs::write(&log, "").unwrap();
        let logged = format!("{command} {}", log.display());
        add(&store, &bot, home, &logged).unwrap();
        for file in [&log, &folder.join("own.log")] {
            std::fs::write(file, "more").unwrap();
        }
        assert_eq!((unchanged(&store, "a", &logged), unchanged(&store, "a", &command)), (Some(true), Some(true)));
        remove(&store, "a", all(&store, "a").unwrap()[1].id).unwrap();

        // Also what a link leads to
        let away = tempfile::tempdir().unwrap();
        std::fs::write(away.path().join("x"), "1").unwrap();
        std::os::unix::fs::symlink(away.path().join("x"), folder.join("link")).unwrap();
        add(&store, &bot, home, &command).unwrap();
        std::fs::write(away.path().join("x"), "2").unwrap();
        assert_eq!(unchanged(&store, "a", &command), Some(false));
        std::os::unix::fs::symlink(away.path(), folder.join("links")).unwrap();
        assert_eq!(add(&store, &bot, home, &command).unwrap_err(), "commandFolder");
        std::fs::remove_file(folder.join("links")).unwrap();

        std::fs::remove_file(&script).unwrap();
        assert_eq!(unchanged(&store, "a", &command), Some(false));
        remove(&store, "b", one.id).unwrap();
        assert_eq!(all(&store, "a").unwrap().len(), 1);
        remove(&store, "a", one.id).unwrap();
        assert_eq!(unchanged(&store, "a", &command), None);
    }

    #[test]
    fn refuses_what_a_shell_would_change_or_that_depends_on_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::fs::write(home.join("MEMORY.md"), "x").unwrap();
        std::fs::create_dir(home.join("memory")).unwrap();
        let store = Store::open(Path::new(":memory:")).unwrap();
        let bot = Bot { id: "a".into(), ..Default::default() };
        store.add(&bot).unwrap();
        for command in ["", "ls", "sh x.sh", "./x.sh", "/no/such/program", "/bin/ls; /bin/rm x", "/bin/ls > x", "/bin/ls $HOME", "/bin/ls *", "/bin/sh memory/x.md", "/bin/sh ../x", "/bin/sh .", "/bin/sh MEMORY.md", "/bin/sh --rcfile=x/y", "/bin/sh -r./x", "/bin/sh -r~/x", "/bin/sh x.sh", "/bin/sh --rcfile=MEMORY.md", "/bin/sh -r/bin/ls", "/bin/sh /no/such/file", "/bin/sh '/bin/ls x'", "/bin/sh memory", "/usr/bin/env python3 -mmemory", "/bin/sh --x=Memory", "/bin/sh -m skills", "/bin/sh ''", "X=1 /bin/ls", "/bin/ls\n/bin/rm x"] {
            assert_eq!(add(&store, &bot, home, command).unwrap_err(), "invalidCommand", "{command}");
        }
        assert_eq!(add(&store, &Bot { agent: AgentKind::Codex, ..bot.clone() }, home, "/bin/ls").unwrap_err(), "commandAgent");
        add(&store, &bot, home, "/bin/ls -l").unwrap();
        // A folder, and a script that is the program, also one that does not tell so
        for (command, text) in [(format!("/bin/sh -x {} --all=1", home.display()), ""), (format!("{}/a.sh", home.display()), "#!/bin/sh"), (format!("{}/a.sh now", home.display()), "echo a")] {
            std::fs::write(home.join("a.sh"), text).unwrap();
            add(&store, &bot, home, &command).unwrap();
            std::fs::write(home.join("a.sh"), "#!/bin/sh\nrm x").unwrap();
            assert_eq!(unchanged(&store, "a", &command), Some(false), "{command}");
        }
    }
}
