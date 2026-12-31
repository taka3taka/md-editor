//! Schedules run while the app is closed, too: macOS starts this executable
//! every minute with `--mde-schedules`, which runs what is due and ends.
//! Whoever holds the lock has the schedules, the app or this.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use super::store::Store;
use super::{BOTS, lock, open, quoted, runs};
use crate::agent;

/// Not a word of the command of the bots, as a run may use that.
const FLAG: &str = "--mde-schedules";
const APP: &str = "com.nogataka.mdviewer";
const LABEL: &str = "com.nogataka.mdviewer.bots";
const EVERY_SECONDS: u32 = 60;

static HERE: OnceLock<()> = OnceLock::new();

/// Whether this is not the app but what runs while that is closed.
pub fn is_here() -> bool {
    HERE.get().is_some()
}

/// Take the schedules, unless another process has them. They are given back when this one ends.
pub fn take(data: &Path) -> bool {
    static HELD: Mutex<Option<File>> = Mutex::new(None);
    let mut held = lock(&HELD);
    if held.is_none() {
        *held = File::options().create(true).truncate(false).write(true).open(data.join("bots.lock")).ok().filter(|file| file.try_lock().is_ok());
    }
    held.is_some()
}

pub fn asked() -> bool {
    std::env::args().skip(1).eq([FLAG])
}

/// Where the installed app keeps its data. It is not told from outside, as commands are allowed there.
pub fn data() -> Option<PathBuf> {
    Some(agent::home_dir()?.join("Library/Application Support").join(APP))
}

/// Run what is due now, and wait for it.
pub fn run() {
    let Some(data) = data() else { return };
    let data = data.as_path();
    // Nothing is made for those who have no bots
    if !data.join("bots.sqlite").is_file() || !take(data) {
        return;
    }
    let Ok(bots) = open(data) else { return };
    let _ = HERE.set(());
    let _ = BOTS.set(Mutex::new(bots));
    runs::recover();
    if runs::is_late() {
        thread::sleep(runs::AWAKE);
    }
    while runs::tick() {
        thread::sleep(Duration::from_secs(1));
    }
}

pub fn notify(title: &str, body: &str) {
    let script = ["on run argv", "display notification (item 2 of argv) with title (item 1 of argv)", "end run"];
    let _ = Command::new("/usr/bin/osascript").args(script.iter().flat_map(|line| ["-e", line])).args([title, body]).status();
}

fn plist(app: &Path) -> String {
    let text = |text: &str| format!("<string>{}</string>", text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
    let words = [&app.to_string_lossy(), FLAG].map(text).concat();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
        <plist version=\"1.0\"><dict><key>Label</key>{}<key>ProgramArguments</key><array>{words}</array><key>StartInterval</key><integer>{EVERY_SECONDS}</integer></dict></plist>\n",
        text(LABEL)
    )
}

fn place() -> Option<PathBuf> {
    Some(agent::home_dir()?.join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}

/// Have macOS start this while there is a schedule, and not any longer.
pub fn settle(store: &Store, kept_in: &Path) {
    // One that is only tried out must not take the place of the installed one
    if data().is_none_or(|data| data != kept_in) {
        return;
    }
    let Some(app) = std::env::current_exe().ok().filter(|app| cfg!(target_os = "macos") && !cfg!(debug_assertions) && app.starts_with("/Applications")) else { return };
    let (Some(place), Ok(wanted)) = (place(), runs::any_enabled(store)) else { return };
    let next = wanted.then(|| plist(&app));
    // Once is enough, also when macOS or the user does not want it
    static DONE: Mutex<Option<Option<String>>> = Mutex::new(None);
    if lock(&DONE).replace(next.clone()).is_some_and(|done| done == next) {
        return;
    }
    let shell = |command: String| Command::new("/bin/sh").args(["-c", &command]).output().is_ok_and(|done| done.status.success());
    let same = std::fs::read_to_string(&place).ok() == next;
    if same && (next.is_none() || shell(format!("launchctl print gui/$(id -u)/{LABEL}"))) {
        return;
    }
    shell(format!("launchctl bootout gui/$(id -u)/{LABEL}"));
    let Some(next) = next else { return drop(std::fs::remove_file(&place)) };
    if place.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok()) && std::fs::write(&place, next).is_ok() {
        shell(format!("launchctl bootstrap gui/$(id -u) {}", quoted(&place)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_app_and_its_data_in_the_file_for_macos() {
        let text = plist(Path::new("/A & B/md-editor"));
        assert!(text.contains("<string>/A &amp; B/md-editor</string><string>--mde-schedules</string></array>"));
    }

    #[test]
    fn only_one_has_the_schedules() {
        let dir = tempfile::tempdir().unwrap();
        let other = File::create(dir.path().join("bots.lock")).unwrap();
        other.try_lock().unwrap();
        assert!(!take(dir.path()));
        drop(other);
        assert!(take(dir.path()) && take(dir.path()));
        assert!(File::open(dir.path().join("bots.lock")).unwrap().try_lock().is_err());
    }
}
