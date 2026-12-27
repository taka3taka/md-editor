//! The folder of a bot. The user and the bot own its character and memory; the
//! app only makes them when they are missing. A few other files are the app's.

use std::fs;
use std::path::{Path, PathBuf};

use super::folder::Folder;
use super::{Bot, quoted};
use crate::agent;

/// In `.mde`, names the bot that a folder belongs to.
const OWNER: &str = "bot";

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

pub fn create(dir: &Path, bot: &Bot, role: &str) -> Result<(), String> {
    text(fs::create_dir_all(dir))?;
    #[cfg(unix)]
    text(fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)))?;
    let role = match role.trim() {
        "" => "ここに、何をするボットか、どう話すか、してはいけないことを書きます。",
        role => role,
    };
    let home = text(Folder::open(dir, &[]))?;
    text(home.write_missing("SOUL.md", &format!("# {}\n\n{role}\n", bot.name)))?;
    text(home.write_missing("MEMORY.md", "# 記憶\n\n1 行に 1 つ、新しいものを上に書きます。長い内容は memory/<話題>.md に書きます。\n\n"))?;
    text(text(Folder::make(dir, &[".mde"]))?.write_missing(OWNER, &bot.id))?;
    renew(dir, bot)
}

/// What an agent reads by itself when it starts in the folder, and could run.
const STARTS_WITH: [&str; 8] = [".claude", ".agents", ".codex", ".mcp.json", "skills", "AGENTS.override.md", "CLAUDE.local.md", ".git"];

/// Put aside what another agent left. One could write there without asking what
/// lets the next one do more, such as a hook.
pub fn change_agent(dir: &Path) -> Result<(), String> {
    let now = text(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(std::io::Error::other))?.as_nanos();
    let aside = text(Folder::make(dir, &[".mde", &format!("before-{now}")]))?;
    let home = text(Folder::open(dir, &[]))?;
    STARTS_WITH.iter().try_for_each(|name| text(home.hand_over(name, &aside)))
}

/// Bring the files of the app up to date.
pub fn renew(dir: &Path, bot: &Bot) -> Result<(), String> {
    // Without the mark it is not the folder of this bot, whatever it is called
    let owner = Folder::open(dir, &[".mde"]).and_then(|folder| folder.read(OWNER, 100)).unwrap_or_default();
    if owner != bot.id.as_bytes() {
        return Err("missingFolder".into());
    }
    for steps in [&["memory"][..], &["skills"], &[".mde", "inbox"], &[".mde", "outbox"]] {
        text(Folder::make(dir, steps))?;
    }
    // Every agent looks for skills in a place of its own
    #[cfg(unix)]
    for agent in [".claude", ".agents"] {
        text(text(Folder::make(dir, &[agent]))?.link_missing("skills", "../skills"))?;
    }
    let agents = format!(
        "# {}\n\nここは、MD-E のボット「{}」のフォルダです。\n\n\
        - 会話のはじめに SOUL.md（人格と仕事の進め方）と MEMORY.md（記憶）の内容を渡されていなければ、まず読んでください。\n\
        - このファイルと CLAUDE.md は MD-E が書き直します。変えたいことは SOUL.md に書いてください。\n",
        bot.name, bot.name
    );
    let home = text(Folder::open(dir, &[]))?;
    text(home.write_changed("AGENTS.md", &agents))?;
    text(home.write_changed("CLAUDE.md", "@AGENTS.md\n"))
}

/// Where the command of the bots is.
pub fn command_path() -> PathBuf {
    agent::home_dir().unwrap_or_default().join(".md-e").join("bin").join("mde-bot")
}

/// Put the command that the hooks run in its place. It leads to this app
/// wherever that is, so that the hooks stay the same.
pub fn install_command() -> Result<PathBuf, String> {
    let command = command_path();
    let dir = command.parent().ok_or("No home folder")?;
    text(fs::create_dir_all(dir))?;
    let app = text(std::env::current_exe())?;
    let script = format!("#!/bin/sh\nexec {} {} \"$@\"\n", quoted(&app), super::mailbox::FLAG);
    if fs::read(&command).is_ok_and(|now| now == script.as_bytes()) {
        return Ok(command);
    }
    // Replaced as a whole, as a hook may be running it
    let mut new = text(tempfile::NamedTempFile::new_in(dir))?;
    text(std::io::Write::write_all(&mut new, script.as_bytes()))?;
    #[cfg(unix)]
    text(fs::set_permissions(new.path(), std::os::unix::fs::PermissionsExt::from_mode(0o755)))?;
    new.persist(&command).map_err(|e| e.to_string())?;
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
    fn another_agent_does_not_start_with_what_the_last_one_left() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let bot = Bot { id: ID.into(), name: "a".into(), ..Default::default() };
        create(dir, &bot, "role").unwrap();
        fs::write(dir.join(".claude/settings.json"), "{}").unwrap();
        fs::write(dir.join(".mcp.json"), "{}").unwrap();
        change_agent(dir).unwrap();
        renew(dir, &bot).unwrap();
        assert!(!dir.join(".claude/settings.json").exists() && !dir.join(".mcp.json").exists());
        assert!(dir.join(".claude/skills").is_dir());
        assert!(fs::read_to_string(dir.join("SOUL.md")).unwrap().contains("role"));
        let aside = fs::read_dir(dir.join(".mde")).unwrap().flatten().find(|entry| entry.file_name().to_string_lossy().starts_with("before-")).unwrap();
        assert!(aside.path().join(".claude/settings.json").is_file());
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
