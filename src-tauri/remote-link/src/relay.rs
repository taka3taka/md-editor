//! Getting to the relay and past its entrance check.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::{Error, keys::Keys};

pub type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// The connection of a phone has a number in front of its messages on the way to and from the Mac.
pub const ID_BYTES: usize = 4;
const MAX_MESSAGE: usize = 65_535 + ID_BYTES;
const TIMEOUT: Duration = Duration::from_secs(10);

/// The first message to the relay. Keys and tickets are not in the address, which servers log.
#[derive(Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Enter {
    Host { key: String, signature: String },
    Phone { host: String, key: String, signature: String },
    /// A phone that is being added.
    Pair { host: String, ticket: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum FromRelay {
    Challenge { nonce: String },
    Welcome,
    /// The Mac is not there.
    Offline,
    Denied,
    /// To the Mac: a phone came. Without a key it is one that is being added.
    Open { id: u32, key: Option<String> },
    Close { id: u32 },
}

/// From the Mac.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToRelay {
    /// The phones to let in, instead of the ones before.
    Allow { phones: Vec<String>, ticket: Option<String> },
    Drop { id: u32 },
    /// A notification with a fixed text for a phone that is not connected.
    Push { token: String, alert: Alert },
}

/// What a notification says. Nothing about which terminal: it passes through others.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Alert {
    /// An agent waits for an answer.
    Waiting,
    Done,
    /// It is done or waits: this agent does not tell which.
    Stopped,
}

/// What is signed. It names the relay, so that another one cannot pass on the challenge of this one.
pub fn statement(role: &str, relay: &str, host: &str, nonce: &str) -> String {
    format!("md-editor-relay/1\n{role}\n{relay}\n{host}\n{nonce}")
}

/// Where the relay answers questions that need no proof.
pub fn page(relay: &str, path: &str) -> Result<String, Error> {
    let url = url(relay)?;
    let base = url.strip_suffix("/ws").ok_or("The address of the relay is not valid")?;
    Ok(format!("http{}{path}", base.strip_prefix("ws").ok_or("The address of the relay is not valid")?))
}

/// Only a name, always with TLS. `localhost` with a port is for tests.
pub fn url(relay: &str) -> Result<String, Error> {
    let port = relay.strip_prefix("localhost:").filter(|port| port.parse::<u16>().is_ok());
    if let Some(port) = port {
        return Ok(format!("ws://127.0.0.1:{port}/ws"));
    }
    let part = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if relay.len() > 253 || !relay.contains('.') || !relay.split('.').all(part) {
        return Err("The address of the relay is not valid".into());
    }
    Ok(format!("wss://{relay}/ws"))
}

pub async fn send(socket: &mut Socket, message: &impl Serialize) -> Result<(), Error> {
    Ok(socket.send(Message::text(serde_json::to_string(message)?)).await?)
}

async fn receive(socket: &mut Socket) -> Result<FromRelay, Error> {
    loop {
        match socket.next().await.ok_or("The relay closed the connection")?? {
            Message::Text(text) => return Ok(serde_json::from_str(&text)?),
            Message::Close(_) => return Err("The relay closed the connection".into()),
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Refusal {
    Offline,
    Denied,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Offline => "The Mac is not connected",
            Self::Denied => "The relay does not know this device",
        })
    }
}
impl std::error::Error for Refusal {}

/// Connect, and answer the challenge with what `enter` makes of it.
pub async fn connect(relay: &str, enter: impl FnOnce(&str) -> Result<Enter, Error>) -> Result<Socket, Error> {
    install_tls();
    let url = url(relay)?;
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    tokio::time::timeout(TIMEOUT, async {
        let (mut socket, _) = tokio_tungstenite::connect_async_with_config(url, Some(config), true).await?;
        let FromRelay::Challenge { nonce } = receive(&mut socket).await? else { return Err("Unexpected answer of the relay".into()) };
        send(&mut socket, &enter(&nonce)?).await?;
        match receive(&mut socket).await? {
            FromRelay::Welcome => Ok(socket),
            FromRelay::Offline => Err(Refusal::Offline.into()),
            FromRelay::Denied => Err(Refusal::Denied.into()),
            _ => Err("Unexpected answer of the relay".into()),
        }
    })
    .await?
}

/// Without this rustls does not know which one to use. Only the first call counts.
// The replacement needs a C toolchain on every platform. What passes through is encrypted with Noise as well.
#[allow(deprecated)]
pub(crate) fn install_tls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub async fn connect_host(relay: &str, keys: &Keys) -> Result<Socket, Error> {
    connect(relay, |nonce| {
        let key = keys.relay_public()?;
        Ok(Enter::Host { signature: keys.sign(&statement("host", relay, &key, nonce))?, key })
    })
    .await
}

pub async fn connect_phone(relay: &str, host: &str, keys: &Keys) -> Result<Socket, Error> {
    connect(relay, |nonce| {
        Ok(Enter::Phone { host: host.into(), key: keys.relay_public()?, signature: keys.sign(&statement("phone", relay, host, nonce))? })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::url;

    #[test]
    fn only_goes_to_a_name_with_tls() {
        assert_eq!(url("relay.example.com").unwrap(), "wss://relay.example.com/ws");
        assert_eq!(url("localhost:8080").unwrap(), "ws://127.0.0.1:8080/ws");
        for wrong in ["", "relay", "http://a.b", "a.b/c", "a.b:80", "a..b", "a.b?c", "user@a.b", "localhost:x", "a b.c"] {
            assert!(url(wrong).is_err(), "{wrong}");
        }
    }
}
