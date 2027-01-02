//! Closes the app and opens it again, from the menu bar or a phone. When a newer build is
//! ready, it takes the place of this one meanwhile.
//!
//! Where newer builds are put is only told by a file on this computer, `restart.json` with
//! `{"newBuild": "/path/to/MD-E.app"}`. One counts only when it is this app, with a
//! certificate that Apple gave to the same team.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use tauri::{AppHandle, Manager};

const LOOK_EVERY: Duration = Duration::from_secs(10);
/// So that a phone gets its answer first.
const LEAVE_AFTER: Duration = Duration::from_millis(800);

static NEWER: AtomicBool = AtomicBool::new(false);
static BEGUN: AtomicBool = AtomicBool::new(false);

/// Runs on after the app: waits until it has ended, puts the newer build in its place if there
/// is one, and opens it. What fails leaves the app as it was.
const SCRIPT: &str = r#"
pid=$1; app=$2; new=$3; wanted=$4
n=0; while kill -0 "$pid" 2>/dev/null; do n=$((n+1)); [ $n -gt 300 ] && exit 1; sleep 0.2; done
if [ -n "$new" ] && [ -n "$wanted" ]; then
  next="$app.next"; last="$app.last"
  [ -e "$next" ] && /usr/bin/trash "$next"
  [ -e "$last" ] && /usr/bin/trash "$last"
  if [ ! -e "$next" ] && [ ! -e "$last" ] && /usr/bin/ditto "$new" "$next" && /usr/bin/codesign --verify --deep --strict -R "$wanted" "$next" && /bin/mv "$app" "$last"; then
    if /bin/mv "$next" "$app"; then /usr/bin/trash "$last"; else /bin/mv "$last" "$app"; fi
  fi
fi
[ -n "$5" ] || /usr/bin/open "$app"
"#;

/// The bundle this runs from. There is none while it is being developed.
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

fn executable(app: &Path) -> Option<PathBuf> {
    Some(app.join("Contents/MacOS").join(std::env::current_exe().ok()?.file_name()?))
}

/// Whether nothing was changed since it was signed, and it is what `wanted` says.
fn is_signed(app: &Path, wanted: &str) -> bool {
    Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict", "-R", wanted]).arg(app).stderr(Stdio::null()).status().is_ok_and(|status| status.success())
}

/// What a newer build has to be: this app, signed with a certificate that Apple gave to the team
/// of this one. What a signature says about itself could be made up. None when this one is not
/// signed like that.
fn requirement(current: &Path, identifier: &str) -> Option<String> {
    let about = Command::new("/usr/bin/codesign").arg("-dv").arg(current).output().ok()?;
    let about = String::from_utf8_lossy(&about.stderr).into_owned();
    let team = about.lines().find_map(|line| line.strip_prefix("TeamIdentifier="))?;
    let plain = |text: &str, others: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || others.contains(c));
    if !plain(team, "") || !plain(identifier, ".-") {
        return None;
    }
    let wanted = format!("=identifier \"{identifier}\" and anchor apple generic and certificate leaf[subject.OU] = \"{team}\"");
    is_signed(current, &wanted).then_some(wanted)
}

fn new_build(data: &Path) -> Option<PathBuf> {
    let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("restart.json")).ok()?).ok()?;
    let app = PathBuf::from(settings["newBuild"].as_str()?);
    (app.is_absolute() && app.extension()? == "app" && app.is_dir()).then_some(app)
}

/// Tells one state of a file from others.
fn mark(file: &Path) -> Option<(u64, SystemTime)> {
    let about = std::fs::metadata(file).ok()?;
    Some((about.len(), about.modified().ok()?))
}

fn differs(new: &Path, current: &Path) -> bool {
    match (std::fs::read(new), std::fs::read(current)) {
        (Ok(new), Ok(current)) => new != current,
        _ => false,
    }
}

/// Look for a newer build from time to time.
pub fn start(app: &AppHandle) {
    let (Some(current), Ok(data)) = (bundle(), app.path().app_data_dir()) else { return };
    let identifier = app.config().identifier.clone();
    std::thread::spawn(move || {
        let Some(own) = executable(&current) else { return };
        let Some(wanted) = requirement(&current, &identifier) else { return };
        let mut known = None;
        loop {
            let found = new_build(&data).and_then(|new| Some((executable(&new)?, new)));
            let now = found.as_ref().and_then(|(file, _)| Some((mark(file)?, mark(&own)?)));
            match &found {
                Some((file, new)) if now.is_some() => {
                    if known != now {
                        let is_other = differs(file, &own);
                        let fits = is_other && is_signed(new, &wanted);
                        NEWER.store(fits, Ordering::SeqCst);
                        // While it is being copied it does not fit yet
                        known = now.filter(|_| fits || !is_other);
                    }
                }
                _ => {
                    known = None;
                    NEWER.store(false, Ordering::SeqCst);
                }
            }
            std::thread::sleep(LOOK_EVERY);
        }
    });
}

/// Whether the app can be started again, and whether a newer one takes its place then.
pub fn state() -> Option<bool> {
    bundle().map(|_| NEWER.load(Ordering::SeqCst))
}

/// Close the app in a moment. Returns false when it stays.
pub fn begin(app: &AppHandle) -> bool {
    let Some(current) = bundle() else { return false };
    if BEGUN.swap(true, Ordering::SeqCst) {
        return true;
    }
    let data = app.path().app_data_dir().ok();
    let new = data.filter(|_| NEWER.load(Ordering::SeqCst)).and_then(|data| Some((new_build(&data)?, requirement(&current, &app.config().identifier)?)));
    let (new, wanted) = new.unwrap_or_default();
    if run(std::process::id(), &current, &new, &wanted, false).is_err() {
        BEGUN.store(false, Ordering::SeqCst);
        return false;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LEAVE_AFTER);
        app.exit(0);
    });
    true
}

fn run(pid: u32, app: &Path, new: &Path, wanted: &str, quiet: bool) -> std::io::Result<std::process::Child> {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", SCRIPT, "restart", &pid.to_string()]).arg(app).arg(new).arg(wanted).arg(if quiet { "quiet" } else { "" });
    // Not ended together with the app
    command.process_group(0).current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(dir: &Path, name: &str, content: &str) -> PathBuf {
        let app = dir.join(name);
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join("Contents/MacOS/x"), content).unwrap();
        app
    }

    #[test]
    fn waits_for_the_end_and_keeps_the_app_when_the_new_one_is_not_signed() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (app(dir.path(), "a b.app", "old"), app(dir.path(), "new.app", "new"));
        let mut running = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let mut script = run(running.id(), &old, &new, "=anchor apple generic", true).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        assert!(script.try_wait().unwrap().is_none());
        running.kill().unwrap();
        running.wait().unwrap();
        assert!(script.wait().unwrap().success());
        assert_eq!(std::fs::read_to_string(old.join("Contents/MacOS/x")).unwrap(), "old");
        assert!(!dir.path().join("a b.app.last").exists());
    }

    #[test]
    fn takes_only_a_whole_path_to_an_app() {
        let dir = tempfile::tempdir().unwrap();
        let new = app(dir.path(), "new.app", "new");
        let set = |path: &str| std::fs::write(dir.path().join("restart.json"), serde_json::json!({ "newBuild": path }).to_string()).unwrap();
        assert_eq!(new_build(dir.path()), None);
        set(new.to_str().unwrap());
        assert_eq!(new_build(dir.path()), Some(new.clone()));
        for path in ["new.app", "/no/such.app", dir.path().to_str().unwrap()] {
            set(path);
            assert_eq!(new_build(dir.path()), None, "{path}");
        }
        assert_eq!(requirement(&new, "a.b"), None);
        // Signed by nobody
        assert!(Command::new("/usr/bin/codesign").args(["-s", "-", "--force"]).arg(&new).stderr(Stdio::null()).status().is_ok());
        assert_eq!(requirement(&new, "a.b"), None);
    }
}
