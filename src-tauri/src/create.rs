//! What the user asks an agent to make: where it is put, and the rules for it.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const FILE: &str = "create.json";
const MAX_NAME: usize = 40;
const RULES: &str = "作ったものは、開始フォルダの中に置いてください。外への公開や送信は、する前に確かめてください。";

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateSettings {
    /// Gets a folder for everything that is made.
    pub folder: String,
    /// Other folders the agent may use, one per line.
    pub add_dirs: String,
    /// Told to the agent together with what to make.
    pub rules: String,
}

fn read(file: &Path, documents: &Path) -> CreateSettings {
    let found: CreateSettings = std::fs::read_to_string(file).ok().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    let or = |text: String, other: String| if text.trim().is_empty() { other } else { text };
    CreateSettings { folder: or(found.folder, documents.join("MD-E").to_string_lossy().into_owned()), rules: or(found.rules, RULES.into()), ..found }
}

fn settings(app: &AppHandle) -> Result<(PathBuf, CreateSettings), String> {
    let paths = app.path();
    let data = paths.app_data_dir().map_err(|e| e.to_string())?;
    let documents = paths.document_dir().map_err(|e| e.to_string())?;
    let file = data.join(FILE);
    let found = read(&file, &documents);
    Ok((file, found))
}

/// A new folder in `folder` whose name starts with `name`.
fn make(folder: &Path, name: &str) -> Result<PathBuf, String> {
    if !folder.is_absolute() {
        return Err(format!("Not a full path: {}", folder.display()));
    }
    let clean: String = name.chars().map(|c| if c.is_control() || c.is_whitespace() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).take(MAX_NAME).collect();
    let clean = clean.trim_matches(['-', '.']);
    let clean = if clean.is_empty() { "new" } else { clean };
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    for number in 1..100 {
        let dir = folder.join(if number == 1 { clean.to_string() } else { format!("{clean}-{number}") });
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Too many folders with this name".into())
}

/// Where an agent may be started when something else than the user named the folder: where it
/// really is, but not one that holds everything of the user, and nothing hidden.
pub fn workplace(folder: &Path) -> Option<PathBuf> {
    if !folder.is_absolute() {
        return None;
    }
    let real = folder.canonicalize().ok().filter(|real| real.is_dir())?;
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).and_then(|home| Path::new(&home).canonicalize().ok());
    // The system has other names for the same folders in `/System`
    let too_wide = real.components().count() < 4 || real.starts_with("/System") || home.as_deref().is_some_and(|home| {
        let library = home.join("Library");
        home.ancestors().any(|folder| is_same(folder, &real)) || real.ancestors().any(|folder| is_same(folder, &library))
    });
    let hidden = real.components().any(|part| part.as_os_str().as_encoded_bytes().starts_with(b"."));
    // Folders are told to agents as lines
    let plain = real.to_str().is_some_and(|name| !name.contains(['\n', '\t']) && crate::bot::is_visible(name));
    (!too_wide && !hidden && plain).then_some(real)
}

/// Whether both are the same folder, however they are written.
fn is_same(one: &Path, other: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((one.metadata(), other.metadata()), (Ok(one), Ok(other)) if (one.dev(), one.ino()) == (other.dev(), other.ino()))
    }
    #[cfg(not(unix))]
    {
        one == other
    }
}

/// Where things are made, when that is there.
pub fn place(app: &AppHandle) -> Option<PathBuf> {
    Path::new(settings(app).ok()?.1.folder.trim()).canonicalize().ok()
}

#[tauri::command]
pub async fn create_settings(app: AppHandle) -> Result<CreateSettings, String> {
    Ok(settings(&app)?.1)
}

/// Keep the settings and make the folder. Tells where it is.
#[tauri::command]
pub async fn create_folder(app: AppHandle, settings: CreateSettings, name: String) -> Result<String, String> {
    let (file, before) = self::settings(&app)?;
    let dir = make(Path::new(settings.folder.trim()), &name)?;
    if settings != before {
        std::fs::create_dir_all(file.parent().ok_or("No data folder")?).map_err(|e| e.to_string())?;
        let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
        std::fs::write(file, json).map_err(|e| e.to_string())?;
    }
    Ok(dir.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_folder_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("works");
        let name = |name: &str| make(&base, name).unwrap().strip_prefix(&base).unwrap().to_string_lossy().into_owned();
        assert_eq!(name("20270102-備品 の/表"), "20270102-備品-の-表");
        assert_eq!(name("20270102-備品 の/表"), "20270102-備品-の-表-2");
        assert_eq!(name("../.."), "new");
        assert_eq!(name(&"あ".repeat(90)).chars().count(), MAX_NAME);
        assert!(make(Path::new("works"), "a").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn starts_agents_only_in_a_folder_of_a_project() {
        let dir = tempfile::Builder::new().prefix("work").tempdir().unwrap();
        let real = dir.path().canonicalize().unwrap();
        assert_eq!(workplace(dir.path()), Some(real.clone()));
        std::fs::create_dir(real.join(".ssh")).unwrap();
        std::os::unix::fs::symlink(real.join(".ssh"), real.join("keys")).unwrap();
        std::fs::create_dir(real.join("two\nlines")).unwrap();
        std::os::unix::fs::symlink(real.join("two\nlines"), real.join("plain")).unwrap();
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let alias = Path::new("/System/Volumes/Data").join(home.strip_prefix("/").unwrap());
        let upper = PathBuf::from(home.to_string_lossy().to_uppercase());
        for wrong in [Path::new("/"), Path::new("/Users"), Path::new("relative"), &home, &home.join("Library"), &real.join(".ssh"), &real.join("keys"), &real.join("plain"), &alias, &alias.join("Library"), &upper, &upper.join("LIBRARY/Caches"), &real.join("missing")] {
            assert_eq!(workplace(wrong), None, "{}", wrong.display());
        }
    }

    #[test]
    fn fills_in_what_is_not_set() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let first = read(&file, dir.path());
        assert!(first.folder.ends_with("MD-E") && first.rules == RULES);
        std::fs::write(&file, r#"{"folder":"/works","addDirs":"/sites"}"#).unwrap();
        assert_eq!(read(&file, dir.path()), CreateSettings { folder: "/works".into(), add_dirs: "/sites".into(), rules: RULES.into() });
    }
}
