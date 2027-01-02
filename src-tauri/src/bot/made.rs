//! What an agent made for the user: a site or a file. The agent reports it when it
//! is done, and the window shows it.

use std::path::Path;

use rusqlite::{Result, Row, params};
use serde::{Deserialize, Serialize};

use super::{Bots, proposals};

const MAX_TITLE: usize = 100;
const MAX_PLACE: usize = 2_000;
const MAX_SHOWN: i64 = 20;

#[derive(Debug, Default, Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Made {
    #[serde(skip_deserializing)]
    pub id: i64,
    pub title: String,
    /// Where it can be seen, for a site.
    pub url: String,
    /// Where it is on this computer.
    pub path: String,
    /// Seconds since 1970.
    #[serde(skip_deserializing)]
    pub at: i64,
}

fn is_line(text: &str) -> bool {
    !text.contains(['\n', '\t']) && proposals::is_visible(text)
}

/// Keep it for the user.
pub fn report(bots: &Bots, made: &Made) -> std::result::Result<i64, String> {
    let (title, address, path) = (made.title.trim(), made.url.trim(), made.path.trim());
    if title.is_empty() || title.chars().count() > MAX_TITLE || ![title, address, path].into_iter().all(is_line) || address.len().max(path.len()) > MAX_PLACE {
        return Err("invalidText".into());
    }
    if address.is_empty() && path.is_empty() {
        return Err("url か path のどちらかが要ります。".into());
    }
    let is_web = |address: &url::Url| matches!(address.scheme(), "http" | "https") && address.username().is_empty() && address.password().is_none();
    if !address.is_empty() && !url::Url::parse(address).is_ok_and(|address| is_web(&address)) {
        return Err("url は https:// で始まる URL にしてください。".into());
    }
    if !path.is_empty() && !(Path::new(path).is_absolute() && Path::new(path).exists()) {
        return Err("path は、今ある物の絶対パスにしてください。".into());
    }
    let db = bots.store.db();
    db.execute("INSERT INTO made (title, url, path) VALUES (?1, ?2, ?3)", params![title, address, path]).map_err(|e| e.to_string())?;
    Ok(db.last_insert_rowid())
}

fn read(row: &Row) -> Result<Made> {
    Ok(Made { id: row.get(0)?, title: row.get(1)?, url: row.get(2)?, path: row.get(3)?, at: row.get(4)? })
}

/// The newest first.
pub fn latest(bots: &Bots) -> Result<Vec<Made>> {
    bots.store.db().prepare("SELECT id, title, url, path, at FROM made ORDER BY id DESC LIMIT ?1")?.query_map([MAX_SHOWN], read)?.collect()
}

pub fn get(bots: &Bots, id: i64) -> Result<Made> {
    bots.store.db().query_row("SELECT id, title, url, path, at FROM made WHERE id = ?1", [id], read)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::bot::store::Store;

    #[test]
    fn keeps_what_can_be_opened() {
        let dir = tempfile::tempdir().unwrap();
        let bots = Bots { root: dir.path().join("bots"), store: Store::open(&dir.path().join("bots.sqlite")).unwrap() };
        let here = dir.path().to_string_lossy().into_owned();
        let made = |title: &str, url: &str, path: &str| report(&bots, &Made { title: title.into(), url: url.into(), path: path.into(), ..Default::default() });
        assert_eq!(made(" 備品 ", "https://a.example/", ""), Ok(1));
        assert_eq!(made("資料", "", &here), Ok(2));
        for (title, url, path) in [
            ("", "https://a.example/", ""), ("a", "", ""), ("a\nb", "https://a.example/", ""), ("a\u{202e}b", "https://a.example/", ""),
            ("a", "javascript:alert(1)", ""), ("a", "file:///etc/hosts", ""), ("a", "https://bank.example@evil.example/", ""),
            ("a", "", "relative.md"), ("a", "", "/no/such/file.md"),
        ] {
            assert!(made(title, url, path).is_err(), "{title} {url} {path}");
        }
        let all = latest(&bots).unwrap();
        assert_eq!(all.iter().map(|one| one.title.as_str()).collect::<Vec<_>>(), ["資料", "備品"]);
        assert_eq!(get(&bots, 2).unwrap(), all[0]);
    }
}
