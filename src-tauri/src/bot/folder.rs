//! Files in the folder of a bot. Its agent may be locked into that folder while
//! this app is not, so a link that the agent put there must never lead the app
//! to another place. Everything is reached from an open folder, step by step.

use std::io;
use std::path::Path;
use std::time::SystemTime;

/// An agent that fills a folder must not keep the app busy.
const MAX_NAMES: usize = 200;

pub struct Folder(imp::Dir);

impl Folder {
    /// Open `path`, which the agent cannot replace, and go into `steps` below it.
    pub fn open(path: &Path, steps: &[&str]) -> io::Result<Self> {
        steps.iter().try_fold(Self(imp::open(path)?), |folder, step| imp::enter(&folder.0, step).map(Self))
    }

    /// The same, making the folders that are missing.
    pub fn make(path: &Path, steps: &[&str]) -> io::Result<Self> {
        steps.iter().try_fold(Self(imp::open(path)?), |folder, step| {
            imp::make(&folder.0, step)?;
            imp::enter(&folder.0, step).map(Self)
        })
    }

    /// The names of what is in it, some of them when it is full.
    pub fn names(&self) -> io::Result<Vec<String>> {
        imp::names(&self.0)
    }

    /// When a plain file was changed.
    pub fn changed(&self, name: &str) -> io::Result<SystemTime> {
        imp::file(&self.0, name)?.metadata()?.modified()
    }

    /// The content of a plain file, at most `max` bytes of it.
    pub fn read(&self, name: &str, max: u64) -> io::Result<Vec<u8>> {
        let mut content = Vec::new();
        io::Read::read_to_end(&mut io::Read::take(imp::file(&self.0, name)?, max), &mut content)?;
        Ok(content)
    }

    /// Seen by others only when it is complete. Takes the place of what is there, a link too.
    pub fn write(&self, name: &str, content: &[u8]) -> io::Result<()> {
        let new = format!("{name}.new");
        let _ = self.remove(&new);
        io::Write::write_all(&mut imp::create(&self.0, &new)?, content)?;
        imp::rename(&self.0, &new, name)
    }

    pub fn write_changed(&self, name: &str, content: &str) -> io::Result<()> {
        if self.read(name, content.len() as u64 + 1).is_ok_and(|now| now == content.as_bytes()) { Ok(()) } else { self.write(name, content.as_bytes()) }
    }

    /// Unless there is something with that name.
    pub fn write_missing(&self, name: &str, content: &str) -> io::Result<()> {
        match imp::create(&self.0, name) {
            Ok(mut new) => io::Write::write_all(&mut new, content.as_bytes()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub fn remove(&self, name: &str) -> io::Result<()> {
        imp::remove(&self.0, name)
    }

    /// Put what has this name, whatever it is, into another folder.
    pub fn hand_over(&self, name: &str, to: &Self) -> io::Result<()> {
        match imp::hand_over(&self.0, name, &to.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    #[cfg(unix)]
    pub fn link_missing(&self, name: &str, target: &str) -> io::Result<()> {
        match rustix::fs::symlinkat(target, &self.0, name) {
            Err(rustix::io::Errno::EXIST) => Ok(()),
            result => Ok(result?),
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::fs::File;
    use std::io;
    use std::path::Path;

    use rustix::fs::{AtFlags, CWD, Mode, OFlags, mkdirat, openat, renameat, unlinkat};

    pub type Dir = rustix::fd::OwnedFd;

    const DIR: OFlags = OFlags::DIRECTORY.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    pub fn open(path: &Path) -> io::Result<Dir> {
        Ok(openat(CWD, path, DIR, Mode::empty())?)
    }

    pub fn enter(dir: &Dir, name: &str) -> io::Result<Dir> {
        Ok(openat(dir, name, DIR, Mode::empty())?)
    }

    pub fn make(dir: &Dir, name: &str) -> io::Result<()> {
        match mkdirat(dir, name, Mode::RWXU) {
            Err(rustix::io::Errno::EXIST) => Ok(()),
            result => Ok(result?),
        }
    }

    pub fn names(dir: &Dir) -> io::Result<Vec<String>> {
        let entries = rustix::fs::Dir::read_from(dir)?;
        Ok(entries.flatten().filter_map(|entry| entry.file_name().to_str().ok().map(String::from)).filter(|name| name != "." && name != "..").take(super::MAX_NAMES).collect())
    }

    /// A pipe would wait for somebody to write, so opening does not.
    pub fn file(dir: &Dir, name: &str) -> io::Result<File> {
        let file = File::from(openat(dir, name, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty())?);
        if file.metadata()?.is_file() { Ok(file) } else { Err(io::ErrorKind::InvalidInput.into()) }
    }

    pub fn create(dir: &Dir, name: &str) -> io::Result<File> {
        Ok(openat(dir, name, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::RUSR | Mode::WUSR)?.into())
    }

    pub fn rename(dir: &Dir, from: &str, to: &str) -> io::Result<()> {
        Ok(renameat(dir, from, dir, to)?)
    }

    pub fn hand_over(from: &Dir, name: &str, to: &Dir) -> io::Result<()> {
        Ok(renameat(from, name, to, name)?)
    }

    pub fn remove(dir: &Dir, name: &str) -> io::Result<()> {
        Ok(unlinkat(dir, name, AtFlags::empty())?)
    }
}

/// Bots are only offered on the Mac so far, so this only has to compile.
#[cfg(not(unix))]
mod imp {
    use std::fs::{self, File};
    use std::io;
    use std::path::{Path, PathBuf};

    pub type Dir = PathBuf;

    pub fn open(path: &Path) -> io::Result<Dir> {
        if fs::symlink_metadata(path)?.is_dir() { Ok(path.into()) } else { Err(io::ErrorKind::InvalidInput.into()) }
    }

    pub fn enter(dir: &Dir, name: &str) -> io::Result<Dir> {
        open(&dir.join(name))
    }

    pub fn make(dir: &Dir, name: &str) -> io::Result<()> {
        fs::create_dir_all(dir.join(name))
    }

    pub fn names(dir: &Dir) -> io::Result<Vec<String>> {
        Ok(fs::read_dir(dir)?.flatten().filter_map(|entry| entry.file_name().into_string().ok()).take(super::MAX_NAMES).collect())
    }

    pub fn file(dir: &Dir, name: &str) -> io::Result<File> {
        let path = dir.join(name);
        if fs::symlink_metadata(&path)?.is_file() { File::open(path) } else { Err(io::ErrorKind::InvalidInput.into()) }
    }

    pub fn create(dir: &Dir, name: &str) -> io::Result<File> {
        fs::OpenOptions::new().write(true).create_new(true).open(dir.join(name))
    }

    pub fn rename(dir: &Dir, from: &str, to: &str) -> io::Result<()> {
        fs::rename(dir.join(from), dir.join(to))
    }

    pub fn hand_over(from: &Dir, name: &str, to: &Dir) -> io::Result<()> {
        fs::rename(from.join(name), to.join(name))
    }

    pub fn remove(dir: &Dir, name: &str) -> io::Result<()> {
        fs::remove_file(dir.join(name))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn links_lead_nowhere() {
        let dir = tempfile::tempdir().unwrap();
        let (home, other) = (dir.path().join("home"), dir.path().join("other"));
        for made in [&home, &other] {
            fs::create_dir(made).unwrap();
        }
        fs::write(other.join("a"), "secret").unwrap();
        symlink(&other, home.join("inbox")).unwrap();
        symlink(other.join("a"), home.join("a")).unwrap();
        symlink(other.join("a"), home.join("a.new")).unwrap();
        assert!(Folder::open(&home, &["inbox"]).is_err());
        assert!(Folder::make(&home, &["inbox"]).is_err());
        assert!(Folder::make(&home, &["inbox", "deeper"]).is_err());
        let folder = Folder::open(&home, &[]).unwrap();
        assert!(folder.read("a", 100).is_err());
        folder.write_missing("a", "x").unwrap();
        folder.write("a", b"mine").unwrap();
        assert_eq!(fs::read_to_string(home.join("a")).unwrap(), "mine");
        assert_eq!(fs::read_to_string(other.join("a")).unwrap(), "secret");
        assert_eq!(fs::read_dir(&other).unwrap().count(), 1);
    }

    #[test]
    fn a_pipe_does_not_hold_anything_up() {
        let dir = tempfile::tempdir().unwrap();
        assert!(std::process::Command::new("mkfifo").arg(dir.path().join("p")).status().unwrap().success());
        assert!(Folder::open(dir.path(), &[]).unwrap().read("p", 1).is_err());
    }
}
