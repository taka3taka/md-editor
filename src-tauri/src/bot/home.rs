//! The folder of a bot. The user and the bot own its character and memory; the
//! app only makes them when they are missing. A few other files are the app's.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Bot, quoted};
use crate::agent;

/// Names the bot that a folder belongs to.
const OWNER: &str = ".mde/bot";

fn text<T>(result: std::io::Result<T>) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

/// A folder name that is not taken: from the name when that is plain, else from the id.
pub fn free_folder(root: &Path, name: &str, id: &str) -> String {
    let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'));
    let words: Vec<String> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase).collect();
    let base = if plain && !words.is_empty() { words.join("-") } else { format!("bot-{}", &id[..8]) };
    // A deleted bot leaves its folder behind
    std::iter::once(base.clone())
        .chain((2..).map(|number| format!("{base}-{number}")))
        .find(|folder| !root.join(folder).exists())
        .unwrap_or(base)
}

fn write_missing(file: &Path, content: &str) -> std::io::Result<()> {
    match fs::OpenOptions::new().write(true).create_new(true).open(file) {
        Ok(mut new) => std::io::Write::write_all(&mut new, content.as_bytes()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

fn write_changed(file: &Path, content: &str) -> std::io::Result<()> {
    if fs::read(file).is_ok_and(|now| now == content.as_bytes()) { Ok(()) } else { fs::write(file, content) }
}

pub fn create(dir: &Path, bot: &Bot, role: &str) -> Result<(), String> {
    text(fs::create_dir_all(dir))?;
    #[cfg(unix)]
    text(fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)))?;
    let role = match role.trim() {
        "" => "ここに、何をするボットか、どう話すか、してはいけないことを書きます。",
        role => role,
    };
    text(write_missing(&dir.join("SOUL.md"), &format!("# {}\n\n{role}\n", bot.name)))?;
    text(write_missing(&dir.join("MEMORY.md"), "# 記憶\n\n1 行に 1 つ、新しいものを上に書きます。長い内容は memory/<話題>.md に書きます。\n\n"))?;
    text(fs::create_dir_all(dir.join(".mde")))?;
    text(write_missing(&dir.join(OWNER), &bot.id))?;
    renew(dir, bot)
}

/// Bring the files of the app up to date.
pub fn renew(dir: &Path, bot: &Bot) -> Result<(), String> {
    // Without the mark it is not the folder of this bot, whatever it is called
    if fs::read_to_string(dir.join(OWNER)).ok().as_deref().map(str::trim) != Some(&bot.id) {
        return Err("missingFolder".into());
    }
    for name in ["memory", "skills", ".claude", ".agents", ".mde/inbox", ".mde/outbox"] {
        text(fs::create_dir_all(dir.join(name)))?;
    }
    // Every agent looks for skills in a place of its own
    #[cfg(unix)]
    for agent in [".claude", ".agents"] {
        let link = dir.join(agent).join("skills");
        if fs::symlink_metadata(&link).is_err() {
            text(std::os::unix::fs::symlink("../skills", link))?;
        }
    }
    let agents = format!(
        "# {}\n\nここは、MD-E のボット「{}」のフォルダです。\n\n\
        - 会話のはじめに SOUL.md（人格と仕事の進め方）と MEMORY.md（記憶）の内容を渡されていなければ、まず読んでください。\n\
        - このファイルと CLAUDE.md は MD-E が書き直します。変えたいことは SOUL.md に書いてください。\n",
        bot.name, bot.name
    );
    text(write_changed(&dir.join("AGENTS.md"), &agents))?;
    text(write_changed(&dir.join("CLAUDE.md"), "@AGENTS.md\n"))
}

/// Put the command that the hooks run in its place. It leads to this app
/// wherever that is, so that the hooks stay the same.
pub fn install_command() -> Result<PathBuf, String> {
    let dir = agent::home_dir().ok_or("No home folder")?.join(".md-e").join("bin");
    text(fs::create_dir_all(&dir))?;
    let command = dir.join("mde-bot");
    let app = text(std::env::current_exe())?;
    let script = format!("#!/bin/sh\nexec {} {} \"$@\"\n", quoted(&app), super::mailbox::FLAG);
    if fs::read(&command).is_ok_and(|now| now == script.as_bytes()) {
        return Ok(command);
    }
    // Replaced as a whole, as a hook may be running it
    let new = dir.join("mde-bot.new");
    text(fs::write(&new, script))?;
    #[cfg(unix)]
    text(fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(0o755)))?;
    text(fs::rename(new, &command))?;
    Ok(command)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";

    #[test]
    fn folders_have_plain_names_that_are_not_taken() {
        let root = tempfile::tempdir().unwrap();
        let folder = |name: &str| free_folder(root.path(), name, ID);
        assert_eq!(folder("Release Notes"), "release-notes");
        for name in ["秘書ミナ", "a/../b", "..", "ミナ 2", "-"] {
            assert_eq!(folder(name), "bot-01234567", "{name}");
        }
        fs::create_dir(root.path().join("mina")).unwrap();
        fs::create_dir(root.path().join("mina-2")).unwrap();
        assert_eq!(folder("Mina"), "mina-3");
    }

    #[test]
    fn never_overwrites_the_character_and_the_memory() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("mina");
        let bot = Bot { id: ID.into(), name: "ミナ".into(), ..Default::default() };
        create(&dir, &bot, " 週報を書く ").unwrap();
        assert_eq!(fs::read_to_string(dir.join("SOUL.md")).unwrap(), "# ミナ\n\n週報を書く\n");
        fs::write(dir.join("SOUL.md"), "mine").unwrap();
        fs::write(dir.join("AGENTS.md"), "changed").unwrap();
        fs::write(dir.join("skills").join("x.md"), "").unwrap();
        renew(&dir, &bot).unwrap();
        create(&dir, &bot, "other").unwrap();
        assert_eq!(fs::read_to_string(dir.join("SOUL.md")).unwrap(), "mine");
        assert!(fs::read_to_string(dir.join("AGENTS.md")).unwrap().contains("ミナ"));
        assert!(dir.join(".claude/skills/x.md").is_file() && dir.join(".agents/skills/x.md").is_file());
    }

    #[test]
    fn a_folder_of_another_bot_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let bot = Bot { id: ID.into(), name: "a".into(), ..Default::default() };
        create(root.path(), &bot, "").unwrap();
        assert!(renew(root.path(), &Bot { id: "other".into(), ..bot.clone() }).is_err());
        // One that is gone does not come back empty
        assert!(renew(&root.path().join("gone"), &bot).is_err());
        assert!(!root.path().join("gone").exists());
    }
}
