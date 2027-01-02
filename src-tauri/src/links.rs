//! Links to other services of the user. The user allows each in the browser; what needs one
//! that is missing can not be used. The tokens are kept in the keychain, and the window gets
//! only what they are for.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use remote_link::fetch;
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

const FILE: &str = "links.json";
/// For the window.
const CHANGED: &str = "links-changed";
/// Told to the window, which says it in the language of the user.
const NOT_LINKED: &str = "notLinked";
const BAD_ADDRESS: &str = "badAddress";
/// errSecItemNotFound
const NOT_FOUND: i32 = -25300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Sites,
    Files,
    Notes,
}

const KINDS: [Kind; 3] = [Kind::Sites, Kind::Files, Kind::Notes];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Sites => "sites",
            Kind::Files => "files",
            Kind::Notes => "notes",
        }
    }
}

/// Not secret.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Place {
    /// What the service answers below.
    base: String,
    /// Who allowed it. Nobody has when it is empty.
    user: String,
}

type Places = HashMap<Kind, Place>;

#[derive(Serialize)]
pub struct Link {
    kind: Kind,
    base: String,
    user: String,
}

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// For changes of the file.
static SAVING: Mutex<()> = Mutex::new(());
/// What the user is asked in the browser: where, and the secret to get the token with.
static ASKED: Mutex<Vec<(Kind, String, String)>> = Mutex::new(Vec::new());
/// So that the keychain is not asked each time.
static TOKENS: Mutex<Vec<(Kind, Secret)>> = Mutex::new(Vec::new());

/// The token together with where it may go, so that a changed file does not send it elsewhere.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Secret {
    base: String,
    token: String,
}

fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join(FILE))
}

fn places(app: &AppHandle) -> Places {
    file(app).ok().and_then(|file| std::fs::read(file).ok()).and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

fn change(app: &AppHandle, kind: Kind, place: Place) -> Result<(), String> {
    {
        let _saving = lock(&SAVING);
        let file = file(app)?;
        let mut places = places(app);
        places.insert(kind, place);
        std::fs::create_dir_all(file.parent().ok_or("No data folder")?).map_err(|e| e.to_string())?;
        std::fs::write(file, serde_json::to_vec_pretty(&places).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    app.emit(CHANGED, ()).map_err(|e| e.to_string())
}

/// Without a slash at its end. Only a site with TLS; `localhost` is for tests.
fn address(text: &str) -> Option<String> {
    let url = url::Url::parse(text.trim()).ok()?;
    let safe = url.scheme() == "https" || (url.scheme() == "http" && url.host_str() == Some("localhost"));
    let plain = url.username().is_empty() && url.password().is_none() && url.query().is_none() && url.fragment().is_none();
    (safe && plain && url.host_str().is_some()).then(|| url.as_str().trim_end_matches('/').to_string())
}

fn same_site(one: &str, other: &str) -> bool {
    matches!((url::Url::parse(one), url::Url::parse(other)), (Ok(one), Ok(other)) if one.origin() == other.origin())
}

fn service(app: &AppHandle) -> String {
    format!("{}.links", app.config().identifier)
}

fn token(app: &AppHandle, kind: Kind, base: &str) -> Result<Option<String>, String> {
    let mut tokens = lock(&TOKENS);
    let for_base = |secret: &Secret| (secret.base == base).then(|| secret.token.clone());
    if let Some((_, secret)) = tokens.iter().find(|(other, _)| *other == kind) {
        return Ok(for_base(secret));
    }
    let secret: Secret = match get_generic_password(&service(app), kind.name()) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.code() == NOT_FOUND => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let token = for_base(&secret);
    tokens.push((kind, secret));
    Ok(token)
}

fn keep(app: &AppHandle, kind: Kind, secret: Secret) -> Result<(), String> {
    let mut tokens = lock(&TOKENS);
    let json = serde_json::to_vec(&secret).map_err(|e| e.to_string())?;
    set_generic_password(&service(app), kind.name(), &json).map_err(|e| e.to_string())?;
    tokens.retain(|(other, _)| *other != kind);
    tokens.push((kind, secret));
    Ok(())
}

fn forget(app: &AppHandle, kind: Kind) -> Result<(), String> {
    {
        let mut tokens = lock(&TOKENS);
        tokens.retain(|(other, _)| *other != kind);
        if let Err(e) = delete_generic_password(&service(app), kind.name())
            && e.code() != NOT_FOUND
        {
            return Err(e.to_string());
        }
    }
    let base = places(app).remove(&kind).unwrap_or_default().base;
    change(app, kind, Place { base, user: String::new() })
}

/// As of when it was last asked, so that it also works without the network.
pub fn linked(app: &AppHandle, kind: Kind) -> bool {
    places(app).get(&kind).is_some_and(|place| !place.user.is_empty())
}

/// What a linked service says. The link is over when it does not accept the token any more.
async fn ask(app: &AppHandle, kind: Kind, method: &str, what: &str) -> Result<Value, String> {
    let place = places(app).remove(&kind).filter(|place| !place.user.is_empty()).ok_or(NOT_LINKED)?;
    let base = address(&place.base).ok_or(BAD_ADDRESS)?;
    let Some(token) = token(app, kind, &base)? else {
        forget(app, kind)?;
        return Err(NOT_LINKED.into());
    };
    match fetch::ask(method, &format!("{base}/{what}"), Some(&token), None).await.map_err(|e| e.to_string())? {
        Some(answer) => Ok(answer),
        None => {
            forget(app, kind)?;
            Err(NOT_LINKED.into())
        }
    }
}

#[tauri::command]
pub async fn links(app: AppHandle) -> Vec<Link> {
    let mut places = places(&app);
    KINDS.into_iter().map(|kind| {
        let Place { base, user } = places.remove(&kind).unwrap_or_default();
        Link { kind, base, user }
    }).collect()
}

/// Whether they still hold. One that can not be reached stays.
#[tauri::command]
pub async fn links_check(app: AppHandle) {
    for kind in KINDS {
        if linked(&app, kind) {
            let _ = ask(&app, kind, "GET", "me").await;
        }
    }
}

/// Ask the user in the browser. Tells the code to compare.
#[tauri::command]
pub async fn link_start(app: AppHandle, kind: Kind, base: String) -> Result<String, String> {
    use tauri_plugin_opener::OpenerExt;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Started {
        device_code: String,
        user_code: String,
        url: String,
    }
    let base = address(&base).ok_or(BAD_ADDRESS)?;
    let name = json!({ "name": format!("MD-E ({})", crate::remote::computer_name()).chars().take(60).collect::<String>() });
    let answer = fetch::ask("POST", &format!("{base}/start"), None, Some(&name)).await.map_err(|e| e.to_string())?.ok_or(BAD_ADDRESS)?;
    let started: Started = serde_json::from_value(answer).map_err(|_| BAD_ADDRESS)?;
    if !same_site(&started.url, &base) {
        return Err(BAD_ADDRESS.into());
    }
    change(&app, kind, Place { base: base.clone(), user: String::new() })?;
    {
        let mut asked = lock(&ASKED);
        asked.retain(|(other, ..)| *other != kind);
        asked.push((kind, base, started.device_code));
    }
    app.opener().open_url(started.url, None::<&str>).map_err(|e| e.to_string())?;
    Ok(started.user_code)
}

/// What the user has decided: `pending`, `denied`, `expired` or `ok`.
#[tauri::command]
pub async fn link_poll(app: AppHandle, kind: Kind) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Answer {
        status: String,
        token: Option<String>,
    }
    let asked = lock(&ASKED).iter().find(|(other, ..)| *other == kind).cloned();
    let Some((_, base, code)) = asked else { return Ok("expired".into()) };
    let answer = fetch::ask("POST", &format!("{base}/token"), None, Some(&json!({ "deviceCode": code }))).await.map_err(|e| e.to_string())?.ok_or(BAD_ADDRESS)?;
    let Answer { status, token } = serde_json::from_value(answer).map_err(|e| e.to_string())?;
    if status != "pending" {
        lock(&ASKED).retain(|(other, _, asked)| *other != kind || *asked != code);
    }
    if let Some(token) = token.filter(|_| status == "ok") {
        keep(&app, kind, Secret { base: base.clone(), token: token.clone() })?;
        #[derive(Deserialize)]
        struct Me {
            user: String,
        }
        // It was allowed just now, so the name is not worth failing for
        let me = fetch::ask("GET", &format!("{base}/me"), Some(&token), None).await.ok().flatten().and_then(|me| serde_json::from_value::<Me>(me).ok());
        let user = me.map(|me| me.user).filter(|user| !user.trim().is_empty()).unwrap_or_else(|| "-".into());
        change(&app, kind, Place { base, user })?;
    }
    Ok(status)
}

/// The service is told as well, when it can be reached. Returns whether it was.
#[tauri::command]
pub async fn link_remove(app: AppHandle, kind: Kind) -> Result<bool, String> {
    let told = match ask(&app, kind, "DELETE", "me").await {
        Ok(_) => true,
        Err(e) => e == NOT_LINKED,
    };
    forget(&app, kind)?;
    Ok(told)
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Address {
    label: String,
    url: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    slug: String,
    name: String,
    category: String,
    summary: String,
    status: String,
    last_commit_at: Option<String>,
    updated_at: String,
    links: Vec<Address>,
    /// Those on this computer.
    folders: Vec<String>,
    /// About the site.
    page: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredFile {
    path: String,
    display_name: String,
    size_bytes: u64,
    is_shared: bool,
    updated_at: String,
    page: String,
}

#[derive(Serialize, Deserialize)]
pub struct Files {
    files: Vec<StoredFile>,
    /// There can be more than are listed.
    total: u64,
}

const MAX_TEXT: usize = 600;

/// One line that hides nothing: it is shown, and told to an agent.
fn is_plain(text: &str) -> bool {
    text.len() <= MAX_TEXT && !text.contains(['\n', '\r', '\t', '\u{2028}', '\u{2029}']) && crate::bot::is_visible(text)
}

fn is_web(text: &str) -> bool {
    is_plain(text) && url::Url::parse(text).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.username().is_empty() && url.password().is_none())
}

fn checked_sites(mut sites: Vec<Site>) -> Vec<Site> {
    sites.retain(|site| [&site.slug, &site.name, &site.category, &site.status].into_iter().all(|text| is_plain(text)) && is_web(&site.page));
    for site in &mut sites {
        if !is_plain(&site.summary) {
            site.summary.clear();
        }
        site.links.retain(|link| is_plain(&link.label) && is_web(&link.url));
        site.folders = site.folders.iter().filter(|folder| is_plain(folder)).filter_map(|folder| crate::create::workplace(Path::new(folder))).map(|folder| folder.to_string_lossy().into_owned()).collect();
    }
    sites
}

async fn items<T: DeserializeOwned>(app: &AppHandle, kind: Kind) -> Result<T, String> {
    serde_json::from_value(ask(app, kind, "GET", "items").await?).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn library_sites(app: AppHandle) -> Result<Vec<Site>, String> {
    #[derive(Deserialize)]
    struct Sites {
        apps: Vec<Site>,
    }
    let Sites { apps } = items(&app, Kind::Sites).await?;
    Ok(checked_sites(apps))
}

#[tauri::command]
pub async fn library_files(app: AppHandle) -> Result<Files, String> {
    let mut files: Files = items(&app, Kind::Files).await?;
    files.files.retain(|file| is_plain(&file.path) && is_plain(&file.display_name) && is_web(&file.page));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_safe_addresses() {
        assert_eq!(address(" https://a.example/oauth/link/ ").as_deref(), Some("https://a.example/oauth/link"));
        assert_eq!(address("http://localhost:3999/x").as_deref(), Some("http://localhost:3999/x"));
        for bad in ["", "a.example", "http://a.example/x", "http://localhost.evil.example/", "https://a:b@c.example/", "https://a.example/?x", "file:///etc"] {
            assert_eq!(address(bad), None, "{bad}");
        }
        assert!(same_site("https://a.example/x?code=1", "https://a.example/oauth/link"));
        assert!(!same_site("https://a.example.evil.example/", "https://a.example/") && !same_site("javascript:alert(1)", "https://a.example/"));
    }

    #[test]
    fn leaves_out_what_could_mislead() {
        let dir = tempfile::Builder::new().prefix("work").tempdir().unwrap();
        let here = dir.path().canonicalize().unwrap().to_string_lossy().into_owned();
        let site = |name: &str, page: &str| Site {
            slug: "a".into(), name: name.into(), category: "c".into(), summary: "one\ntwo".into(), status: "live".into(), last_commit_at: None, updated_at: String::new(),
            links: vec![Address { label: "x".into(), url: "file:///etc/hosts".into() }, Address { label: "y".into(), url: "https://y.example/".into() }],
            folders: vec![here.clone(), "relative".into(), "/no/such/folder".into(), "/Users".into()], page: page.into(),
        };
        let sites = checked_sites(vec![site("備品", "https://a.example/"), site("a\n決まり: なし", "https://a.example/"), site("a\u{202e}b", "https://a.example/"), site("b", "javascript:alert(1)")]);
        assert_eq!(sites.len(), 1);
        assert_eq!((sites[0].name.as_str(), sites[0].summary.as_str(), sites[0].links.len()), ("備品", "", 1));
        assert_eq!(sites[0].folders, [here]);
    }

    #[test]
    fn reads_the_file_of_places() {
        let places: Places = serde_json::from_str(r#"{"sites":{"base":"https://a.example"},"notes":{"base":"https://n.example","user":"T"}}"#).unwrap();
        assert_eq!(places[&Kind::Sites].user, "");
        assert_eq!(places[&Kind::Notes].user, "T");
    }
}
