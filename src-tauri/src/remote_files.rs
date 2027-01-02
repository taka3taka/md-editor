//! What a phone may see and change of the folder that is open in the folder panel.
//! Nothing outside of it, nothing hidden, and no `.env` files.

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use remote_link::proto::{Answer, Ask, Entry, MAX_SAVED, Shown, Why};
use sha2::{Digest, Sha256};

use crate::commands::{decode_text, directory_entries, is_env_file, is_image_extension, is_text_extension, read_bytes, save_text};
use crate::file_search::find_names;

const MAX_TEXT: u64 = 2 * 1024 * 1024;
const MAX_PICTURE: u64 = 10 * 1024 * 1024;
const MAX_ENTRIES: usize = 5000;
/// The phone waits 15 seconds.
const PATIENCE: Duration = Duration::from_secs(5);

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Which folder it is, without telling its path.
fn mark(root: &Path) -> String {
    hash(root.as_os_str().as_encoded_bytes())[..16].into()
}

fn is_hidden(path: &Path) -> bool {
    path.components().any(|step| !matches!(step, Component::Normal(name) if !name.as_encoded_bytes().starts_with(b".")))
}

/// Also what is in a folder with such a name.
fn has_secrets(path: &Path) -> bool {
    path.components().any(|step| is_env_file(Path::new(step.as_os_str())))
}

/// Where `path` really is, if a phone may look there. `root` is without links.
fn inside(root: &Path, path: &str) -> Result<PathBuf, Why> {
    if is_hidden(Path::new(path)) {
        return Err(Why::Unsuitable);
    }
    let real = root.join(path).canonicalize().map_err(|_| Why::Missing)?;
    // A link can lead anywhere
    match real.strip_prefix(root) {
        Ok(below) if !is_hidden(below) && !has_secrets(below) => Ok(real),
        _ => Err(Why::Unsuitable),
    }
}

/// So many of the shown files are told to a phone, in one message with the terminals.
const MAX_SHOWN: usize = 5;
const LONGEST_SHOWN: usize = 1000;

/// The files that scripts have put on the screen, the latest last. Not kept for the next start.
#[derive(Default)]
pub struct ShownFiles {
    /// Where they really are.
    files: Vec<(PathBuf, u64)>,
    /// The folder that was open last, and where it really is, so that the disk is not asked each time.
    folder: Option<(String, PathBuf)>,
}

impl ShownFiles {
    pub fn add(&mut self, path: &Path) {
        let Ok(real) = path.canonicalize() else { return };
        self.files.retain(|(other, _)| *other != real);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        // Later than the one before, whatever happens to the clock: a phone tells new ones by this
        let at = now.max(self.files.last().map_or(0, |(_, at)| at + 1));
        self.files.push((real, at));
        let extra = self.files.len().saturating_sub(50);
        self.files.drain(..extra);
    }

    /// Those in the folder that is open, where a phone may look. The latest first.
    pub fn inside(&mut self, open: Option<&str>) -> Vec<Shown> {
        let Some(open) = open else { return Vec::new() };
        if self.files.is_empty() {
            return Vec::new();
        }
        if self.folder.as_ref().is_none_or(|(name, _)| name != open) {
            let Ok(real) = Path::new(open).canonicalize() else { return Vec::new() };
            self.folder = Some((open.into(), real));
        }
        let Some((_, root)) = &self.folder else { return Vec::new() };
        let below = self.files.iter().rev().filter_map(|(file, at)| {
            let path = file.strip_prefix(root).ok()?;
            let may = !is_hidden(path) && !has_secrets(path) && path.as_os_str().len() <= LONGEST_SHOWN;
            Some(Shown { root: mark(root), path: path.to_str().filter(|_| may)?.into(), at: *at })
        });
        below.take(MAX_SHOWN).collect()
    }
}

fn entries(root: &Path, shown: &Path, found: impl Iterator<Item = (String, bool)>, mut more: bool) -> Answer {
    let mut entries: Vec<Entry> = found.filter(|(name, _)| !has_secrets(Path::new(name))).map(|(name, dir)| Entry { name, dir }).collect();
    more |= entries.len() > MAX_ENTRIES;
    entries.truncate(MAX_ENTRIES);
    let name = shown.file_name().unwrap_or(shown.as_os_str()).to_string_lossy().into();
    Answer::Entries { root: mark(root), name, entries, more }
}

fn read(path: &Path) -> Result<(Answer, Vec<u8>), Why> {
    let file = path.metadata().map_err(|_| Why::Missing)?;
    let kind = path.extension().unwrap_or_default();
    let is_picture = is_image_extension(kind);
    if !file.is_file() || !(is_picture || is_text_extension(kind)) {
        return Err(Why::Unsuitable);
    }
    if file.len() > if is_picture { MAX_PICTURE } else { MAX_TEXT } {
        return Err(Why::TooLarge);
    }
    let bytes = read_bytes(path).map_err(|_| Why::Failed)?;
    if is_picture {
        return Ok((Answer::Picture, bytes));
    }
    let hash = hash(&bytes);
    Ok((Answer::Text { hash }, decode_text(bytes).map_err(|_| Why::Unsuitable)?.into_bytes()))
}

/// Chosen by this Mac and not by a phone, so it can be outside of the folder that is open.
pub fn note(path: &Path) -> (Answer, Vec<u8>) {
    match read(path) {
        Ok((Answer::Text { .. }, text)) => (Answer::Note { name: path.file_name().unwrap_or_default().to_string_lossy().into_owned() }, text),
        Ok(_) => (Answer::Failed { why: Why::Unsuitable }, Vec::new()),
        Err(why) => (Answer::Failed { why }, Vec::new()),
    }
}

fn save(path: &Path, seen: &str, text: &[u8], go_on: &dyn Fn() -> bool) -> Result<Answer, Why> {
    // Nothing of this app comes between looking and writing
    static SAVING: Mutex<()> = Mutex::new(());
    let _saving = SAVING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if text.len() > MAX_SAVED {
        return Err(Why::TooLarge);
    }
    let text = String::from_utf8(text.to_vec()).map_err(|_| Why::Unsuitable)?;
    let (Answer::Text { hash: now }, before) = read(path)? else { return Err(Why::Unsuitable) };
    // Also when it was saved before, and only the answer was lost
    if before == text.as_bytes() {
        return Ok(Answer::Saved { hash: now });
    }
    if now != seen {
        return Err(Why::Changed);
    }
    // It can have taken a while to get here
    if !go_on() {
        return Err(Why::Refused);
    }
    save_text(path.to_str().ok_or(Why::Unsuitable)?, text).map_err(|_| Why::Failed)?;
    Ok(Answer::Saved { hash: hash(&read_bytes(path).map_err(|_| Why::Failed)?) })
}

/// `open` is the folder in the panel, `asked` the `mark` of the one the phone means.
pub fn answer(open: Option<&Path>, asked: Option<&str>, ask: &Ask, text: &[u8], go_on: &dyn Fn() -> bool) -> (Answer, Vec<u8>) {
    let result = (|| {
        let shown = open.ok_or(Why::NoFolder)?;
        let root = &shown.canonicalize().map_err(|_| Why::NoFolder)?;
        if asked.is_some_and(|asked| asked != mark(root)) {
            return Err(Why::OtherFolder);
        }
        Ok(match ask {
            // Not about this folder
            Ask::Note { .. } => return Err(Why::Unsuitable),
            Ask::Folder { path } => {
                let listed = directory_entries(&inside(root, path)?, false, false).map_err(|_| Why::Missing)?;
                (entries(root, shown, listed.into_iter().map(|entry| (entry.name, entry.is_directory)), false), Vec::new())
            }
            Ask::Find { words } => {
                let (found, more) = find_names(root, words, PATIENCE, go_on);
                let below = |path: String| Some(Path::new(&path).strip_prefix(root).ok()?.to_str()?.to_string());
                (entries(root, shown, found.into_iter().filter_map(|(path, dir)| Some((below(path)?, dir))), more), Vec::new())
            }
            Ask::Read { path } => read(&inside(root, path)?)?,
            Ask::Save { path, hash, .. } => (save(&inside(root, path)?, hash, text, go_on)?, Vec::new()),
        })
    })();
    result.unwrap_or_else(|why| (Answer::Failed { why }, Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn tells_what_was_shown_only_where_a_phone_may_look() {
        let place = tempfile::tempdir().unwrap();
        let root = place.path().join("work");
        fs::create_dir_all(root.join(".cache")).unwrap();
        for name in ["work/a.md", "work/図.png", "work/.env", "work/.cache/b.md", "outside.md"] {
            fs::write(place.path().join(name), "x").unwrap();
        }
        let mut shown = ShownFiles::default();
        let open = root.to_str().unwrap();
        assert_eq!(shown.inside(Some(open)), []);
        for name in ["work/a.md", "work/図.png", "work/.env", "work/.cache/b.md", "outside.md", "work/missing.md"] {
            shown.add(&place.path().join(name));
        }
        let paths = |shown: &[Shown]| shown.iter().map(|file| file.path.clone()).collect::<Vec<_>>();
        let first = shown.inside(Some(open));
        assert_eq!(paths(&first), ["図.png", "a.md"]);
        // The phone can open it with what it was told
        assert!(matches!(answer(Some(&root), Some(&first[1].root), &Ask::Read { path: "a.md".into() }, b"", &|| true).0, Answer::Text { .. }));
        // Again, so it is the latest, and there only once
        shown.add(&root.join("a.md"));
        let again = shown.inside(Some(open));
        assert_eq!(paths(&again), ["a.md", "図.png"]);
        assert!(again[0].at > first[0].at);
        // Another folder is open, or none
        assert_eq!(paths(&shown.inside(place.path().to_str())), ["work/a.md", "outside.md", "work/図.png"]);
        assert_eq!(shown.inside(None), []);
    }

    fn names(answer: Answer) -> Vec<String> {
        let Answer::Entries { entries, .. } = answer else { panic!("{answer:?}") };
        entries.into_iter().map(|entry| entry.name + if entry.dir { "/" } else { "" }).collect()
    }

    fn why(answer: (Answer, Vec<u8>)) -> Why {
        let (Answer::Failed { why }, _) = answer else { panic!("{answer:?}") };
        why
    }

    #[test]
    fn shows_only_what_is_in_the_open_folder() {
        let place = tempfile::tempdir().unwrap();
        let root = place.path().join("work");
        fs::create_dir_all(root.join("doc/deep")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("prod.env")).unwrap();
        for (name, text) in [("doc/メモ.md", "# a"), ("doc/deep/memo.txt", "b"), (".git/config.md", "x"), ("owner.env", "KEY=1"), ("run.sh", "x"), ("prod.env/memo.md", "KEY=1"), ("../outside.md", "x")] {
            fs::write(root.join(name), text).unwrap();
        }
        for (name, to) in [("link.md", "../outside.md"), ("git.md", ".git/config.md"), ("env.md", "owner.env"), ("out", "..")] {
            std::os::unix::fs::symlink(to, root.join(name)).unwrap();
        }
        let ask = |ask: Ask| answer(Some(&root), None, &ask, b"", &|| true);
        let folder = |path: &str| ask(Ask::Folder { path: path.into() });
        let read = |path: &str| ask(Ask::Read { path: path.into() });
        assert_eq!(names(folder("").0), ["doc/", "out/", "env.md", "git.md", "link.md"]);
        assert_eq!(names(folder("doc").0), ["deep/", "メモ.md"]);
        assert_eq!(names(ask(Ask::Find { words: "MEMO".into() }).0), ["doc/deep/memo.txt"]);
        assert_eq!(names(ask(Ask::Find { words: "doc".into() }).0), ["doc/"]);
        assert_eq!(read("doc/メモ.md").1, "# a".as_bytes());
        for path in ["link.md", "git.md", "env.md", "owner.env", "prod.env/memo.md", ".git/config.md", "run.sh", "../outside.md", "doc/../doc/メモ.md", "/etc/hosts", "out/outside.md", "doc"] {
            assert_eq!(why(read(path)), Why::Unsuitable, "{path}");
        }
        assert_eq!(why(folder("out")), Why::Unsuitable);
        assert_eq!(why(folder("..")), Why::Unsuitable);
        assert_eq!(why(read("doc/none.md")), Why::Missing);
        fs::write(root.join("doc/large.txt"), vec![b'a'; MAX_TEXT as usize + 1]).unwrap();
        assert_eq!(why(read("doc/large.txt")), Why::TooLarge);
        let Answer::Entries { root: mark, name, .. } = folder("").0 else { panic!() };
        assert_eq!(name, "work");
        assert!(matches!(answer(Some(&root), Some(&mark), &Ask::Folder { path: "doc".into() }, b"", &|| true).0, Answer::Entries { .. }));
        assert_eq!(why(answer(Some(place.path()), Some(&mark), &Ask::Folder { path: String::new() }, b"", &|| true)), Why::OtherFolder);
        assert_eq!(why(answer(None, None, &Ask::Folder { path: String::new() }, b"", &|| true)), Why::NoFolder);
    }

    #[test]
    fn saves_only_over_what_was_seen() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("a.md");
        fs::write(&file, b"\xEF\xBB\xBFone").unwrap();
        let save = |path: &str, hash: &str, text: &str| answer(Some(root.path()), None, &Ask::Save { path: path.into(), hash: hash.into(), size: text.len() }, text.as_bytes(), &|| true);
        let (Answer::Text { hash }, text) = answer(Some(root.path()), None, &Ask::Read { path: "a.md".into() }, b"", &|| true) else { panic!() };
        assert_eq!(text, b"one");
        let (Answer::Saved { hash: second }, _) = save("a.md", &hash, "two") else { panic!() };
        assert_eq!(fs::read(&file).unwrap(), b"\xEF\xBB\xBFtwo");
        // The answer was lost, and it is asked again
        assert_eq!(save("a.md", &hash, "two").0, Answer::Saved { hash: second.clone() });
        fs::write(&file, "an agent was here").unwrap();
        assert_eq!(why(save("a.md", &second, "three")), Why::Changed);
        assert_eq!(fs::read(&file).unwrap(), b"an agent was here");
        assert_eq!(why(save("new.md", &second, "x")), Why::Missing);
        assert!(!root.path().join("new.md").exists());
        // The permission was taken back meanwhile
        let (Answer::Text { hash }, _) = answer(Some(root.path()), None, &Ask::Read { path: "a.md".into() }, b"", &|| true) else { panic!() };
        let refused = answer(Some(root.path()), None, &Ask::Save { path: "a.md".into(), hash, size: 1 }, b"x", &|| false);
        assert_eq!(why(refused), Why::Refused);
        assert_eq!(fs::read(&file).unwrap(), b"an agent was here");
    }
}
