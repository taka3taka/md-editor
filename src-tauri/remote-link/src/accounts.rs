//! The account of a person: which devices are theirs. A relay can have accounts, and then tells
//! where. A device shows who it is with the key the relay knows it by, so nothing else is kept.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Error, keys::Keys, relay};

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_ANSWER: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The editor.
    Mde,
    /// What looks at the editor.
    Mdr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub key: String,
    pub kind: Kind,
    pub name: String,
    /// Milliseconds since 1970.
    pub added: u64,
    pub seen: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Me {
    /// Of the person.
    pub name: String,
    pub devices: Vec<Device>,
}

/// To be compared with what the browser shows at `url`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Login {
    pub code: String,
    pub url: String,
}

/// What is signed. The same as in `devices.ts` of the accounts.
fn statement(action: &str, origin: &str, key: &str, at: u64, about: &str) -> String {
    let host = origin.split_once("://").map_or(origin, |(_, host)| host);
    format!("md-editor-accounts/1\n{action}\n{host}\n{key}\n{at}\n{about}")
}

/// Only a site with TLS and nothing behind its name. `localhost` is for tests.
fn check_origin(origin: &str) -> Result<(), Error> {
    let name = |host: &str| host.contains('.') && host.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    let local = origin.strip_prefix("http://localhost:").is_some_and(|port| port.parse::<u16>().is_ok());
    if local || origin.strip_prefix("https://").is_some_and(name) { Ok(()) } else { Err("The address of the accounts is not valid".into()) }
}

pub(crate) fn client() -> Result<reqwest::Client, Error> {
    relay::install_tls();
    Ok(reqwest::Client::builder().timeout(TIMEOUT).redirect(reqwest::redirect::Policy::none()).build()?)
}

async fn read<T: DeserializeOwned>(mut answer: reqwest::Response) -> Result<T, Error> {
    if !answer.status().is_success() {
        return Err(format!("The accounts answered {}", answer.status().as_u16()).into());
    }
    let mut bytes = Vec::new();
    while let Some(part) = answer.chunk().await? {
        bytes.extend(part);
        if bytes.len() > MAX_ANSWER {
            return Err("The answer is too large".into());
        }
    }
    Ok(serde_json::from_slice(&bytes)?)
}

/// Where the accounts of this relay are, when it has any.
pub async fn origin(relay: &str) -> Result<Option<String>, Error> {
    #[derive(Deserialize)]
    struct About {
        accounts: Option<String>,
    }
    let answer = client()?.get(relay::page(relay, "/about")?).send().await?;
    // A relay of before does not know the question
    if answer.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let About { accounts } = read(answer).await?;
    accounts.filter(|origin| !origin.is_empty()).map(|origin| check_origin(&origin).map(|()| origin)).transpose()
}

async fn ask<T: DeserializeOwned>(origin: &str, keys: &Keys, action: &str, about: &str, more: serde_json::Value) -> Result<T, Error> {
    check_origin(origin)?;
    let (key, at) = (keys.relay_public()?, SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64);
    let mut body = serde_json::json!({ "signature": keys.sign(&statement(action, origin, &key, at, about))?, "key": key, "at": at });
    if let (Some(body), serde_json::Value::Object(more)) = (body.as_object_mut(), more) {
        body.extend(more);
    }
    let answer = client()?.post(format!("{origin}/device/{action}")).header("content-type", "application/json").body(body.to_string()).send().await?;
    read(answer).await
}

/// Ask to be added. The person allows it in the browser.
pub async fn begin(origin: &str, keys: &Keys, kind: Kind, name: &str) -> Result<Login, Error> {
    let kind = match kind {
        Kind::Mde => "mde",
        Kind::Mdr => "mdr",
    };
    let login: Login = ask(origin, keys, "begin", &format!("{kind}\n{name}"), serde_json::json!({ "kind": kind, "name": name })).await?;
    // It is opened in the browser
    if login.url.strip_prefix(origin).is_none_or(|rest| !rest.starts_with("/add?id=")) || login.url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Unexpected answer of the accounts".into());
    }
    Ok(login)
}

/// Whose device this is. None when nobody's, or when it was stopped.
pub async fn me(origin: &str, keys: &Keys) -> Result<Option<Me>, Error> {
    #[derive(Deserialize)]
    struct Answer {
        me: Option<Me>,
    }
    Ok(ask::<Answer>(origin, keys, "me", "", serde_json::Value::Null).await?.me)
}

pub async fn leave(origin: &str, keys: &Keys) -> Result<(), Error> {
    ask::<serde_json::Value>(origin, keys, "leave", "", serde_json::Value::Null).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_what_the_accounts_expect() {
        assert_eq!(statement("begin", "https://a.example", "k", 5, "mde\nMac"), "md-editor-accounts/1\nbegin\na.example\nk\n5\nmde\nMac");
    }

    #[test]
    fn goes_only_to_a_site() {
        for good in ["https://a.example", "http://localhost:5480"] {
            assert!(check_origin(good).is_ok(), "{good}");
        }
        for bad in ["http://a.example", "https://a.example/", "https://a.example@b.example", "https://localhost", "file:///x", "https://a.example:1", ""] {
            assert!(check_origin(bad).is_err(), "{bad}");
        }
        assert_eq!(relay::page("relay.example.com", "/about").unwrap(), "https://relay.example.com/about");
    }
}
