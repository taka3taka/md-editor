//! Asks a service of the user.

use reqwest::{Method, StatusCode};
use serde_json::Value;

use crate::{Error, accounts::client};

const MAX_ANSWER: usize = 8 * 1024 * 1024;

/// What the service says, or `None` when it does not accept the token. That goes only to `url`:
/// redirects are not followed.
pub async fn ask(method: &str, url: &str, token: Option<&str>, body: Option<&Value>) -> Result<Option<Value>, Error> {
    if !url.starts_with("https://") && !url.starts_with("http://localhost:") {
        return Err("The address has to begin with https://".into());
    }
    let mut request = client()?.request(Method::from_bytes(method.as_bytes())?, url);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    if let Some(body) = body {
        request = request.header("content-type", "application/json").body(body.to_string());
    }
    let mut answer = request.send().await?;
    if answer.status() == StatusCode::UNAUTHORIZED {
        return Ok(None);
    }
    if !answer.status().is_success() {
        return Err(format!("The service answered {}", answer.status().as_u16()).into());
    }
    let mut bytes = Vec::new();
    while let Some(part) = answer.chunk().await? {
        bytes.extend(part);
        if bytes.len() > MAX_ANSWER {
            return Err("The answer is too large".into());
        }
    }
    Ok(Some(serde_json::from_slice(&bytes)?))
}
