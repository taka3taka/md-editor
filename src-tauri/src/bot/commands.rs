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

/// What a command would run now: the files it names, with all that lies next to
/// them, as a script brings others along. Of the program only the file, and
/// only when it is a script, as an update of node must not stop everything.
fn seal(command: &str) -> Told<String> {
    let words = split(command).ok_or("invalidCommand")?;
    let (program, args) = words.split_first().ok_or("invalidCommand")?;
    let program = Path::new(program);
    if !program.is_absolute() || !program.is_file() {
        return Err("invalidCommand".into());
    }
    let mut files = Vec::new();
    let text = |e: std::io::Error| e.to_string();
    if starts_as_script(program) {
        files.push(program.canonicalize().map_err(text)?);
    }
    for arg in args {
        let path = Path::new(arg);
        // Where that is depends on the folder it runs in
        if path.is_relative() && !arg.starts_with('-') && arg.contains('/') {
            return Err("invalidCommand".into());
        }
        if path.is_absolute() && path.is_file() {
            let folder = path.canonicalize().map_err(text)?.parent().ok_or("invalidCommand")?.to_path_buf();
            gather(&folder, &mut files)?;
        }
    }
    files.sort();
    files.dedup();
    let mut size = 0;
    let mut hash = Sha256::new();
    for file in files {
        size += file.symlink_metadata().map_err(text)?.len();
        if size > MAX_BYTES {
            return Err("commandFolder".into());
        }
        let content = if file.is_symlink() { std::fs::read_link(&file).map_err(text)?.to_string_lossy().into_owned().into_bytes() } else { std::fs::read(&file).map_err(text)? };
        let name = file.to_string_lossy();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        hash.update((content.len() as u64).to_le_bytes());
        hash.update(&content);
    }
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

fn starts_as_script(program: &Path) -> bool {
    let mut start = [0; 2];
    std::fs::File::open(program).is_ok_and(|mut file| std::io::Read::read_exact(&mut file, &mut start).is_ok()) && &start == b"#!"
}

fn gather(folder: &Path, files: &mut Vec<PathBuf>) -> Told<()> {
    for entry in std::fs::read_dir(folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name == "node_modules" || name == ".git" || name == ".DS_Store" {
            continue;
        }
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            gather(&entry.path(), files)?;
        } else {
            files.push(entry.path());
        }
        if files.len() > MAX_FILES {
            return Err("commandFolder".into());
        }
    }
    Ok(())
}

/// The user allows it, or allows it again after a change.
pub fn add(store: &Store, bot: &Bot, command: &str) -> Told<()> {
    // The sandbox of Codex lets a run reach neither the network nor other folders
    if bot.agent != AgentKind::Claude {
        return Err("commandAgent".into());
    }
    let command = command.trim();
    if command.chars().count() > MAX_LENGTH {
        return Err("invalidCommand".into());
    }
    let seal = seal(command)?;
    let sql = |e: rusqlite::Error| e.to_string();
    let others: i64 = store.db().query_row("SELECT count(*) FROM commands WHERE bot_id = ?1 AND command <> ?2", [&bot.id, command], |row| row.get(0)).map_err(sql)?;
    if others >= MAX_COMMANDS {
        return Err("tooMany".into());
    }
    store
        .db()
        .execute("INSERT INTO commands (bot_id, command, seal) VALUES (?1, ?2, ?3) ON CONFLICT (bot_id, command) DO UPDATE SET seal = excluded.seal", [&bot.id, command, &seal])
        .map(|_| ())
        .map_err(sql)
}

pub fn remove(store: &Store, bot: &str, id: i64) -> Told<()> {
    store.db().execute("DELETE FROM commands WHERE bot_id = ?1 AND id = ?2", params![bot, id]).map(|_| ()).map_err(|e| e.to_string())
}

pub fn all(store: &Store, bot: &str) -> Result<Vec<Registered>> {
    let mut query = store.db().prepare("SELECT id, command, seal FROM commands WHERE bot_id = ?1 ORDER BY id")?;
    query
        .query_map([bot], |row| {
            let (command, kept): (String, String) = (row.get(1)?, row.get(2)?);
            Ok(Registered { id: row.get(0)?, changed: seal(&command).ok().as_ref() != Some(&kept), command })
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
    kept.map(|kept| seal(command).is_ok_and(|now| now == kept))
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
        add(&store, &bot, &format!(" {command} ")).unwrap();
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
            add(&store, &bot, &command).unwrap();
            assert_eq!(unchanged(&store, "a", &command), Some(true));
        }
        let [one] = all(&store, "a").unwrap().try_into().unwrap();
        std::fs::remove_file(&script).unwrap();
        assert_eq!(unchanged(&store, "a", &command), Some(false));
        remove(&store, "b", one.id).unwrap();
        assert_eq!(all(&store, "a").unwrap().len(), 1);
        remove(&store, "a", one.id).unwrap();
        assert_eq!(unchanged(&store, "a", &command), None);
    }

    #[test]
    fn refuses_what_a_shell_would_change_or_that_depends_on_the_folder() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let bot = Bot { id: "a".into(), ..Default::default() };
        store.add(&bot).unwrap();
        for command in ["", "ls", "sh x.sh", "./x.sh", "/no/such/program", "/bin/ls; /bin/rm x", "/bin/ls > x", "/bin/ls $HOME", "/bin/ls *", "/bin/sh memory/x.md", "/bin/sh ../x", "X=1 /bin/ls", "/bin/ls\n/bin/rm x"] {
            assert_eq!(add(&store, &bot, command).unwrap_err(), "invalidCommand", "{command}");
        }
        assert_eq!(add(&store, &Bot { agent: AgentKind::Codex, ..bot.clone() }, "/bin/ls").unwrap_err(), "commandAgent");
        add(&store, &bot, "/bin/ls -l").unwrap();
    }
}
