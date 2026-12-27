//! The side of the phone.

use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::tungstenite::Message;

use crate::code::Code;
use crate::keys::{self, Keys};
use crate::noise::{Handshake, Role, Sealed};
use crate::proto::{FromMac, FromPhone, MacMessage, Terminal};
use crate::relay::{self, Enter, FromRelay, Refusal, Socket};
use crate::Error;

const PING: Duration = Duration::from_secs(1);
/// Without an answer for this long the connection is given up.
const DEAD: Duration = Duration::from_secs(3);
/// The same after the app was put away for a while, when it probably is.
const DEAD_AFTER_WAKING: Duration = Duration::from_millis(1500);
const HANDSHAKE: Duration = Duration::from_secs(10);
/// The Mac gives its user two minutes.
const PAIRING: Duration = Duration::from_secs(130);
const WAIT: Duration = Duration::from_millis(300);
const MAX_WAIT: Duration = Duration::from_secs(5);

/// The Mac this phone was added to.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Registration {
    pub relay: String,
    /// What the relay recognizes the Mac by.
    pub host: String,
    /// The key of the Mac.
    pub mac: String,
    pub name: String,
}

pub enum Command {
    Watch(u32),
    Unwatch,
    /// The app is on screen again.
    Wake,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Connecting,
    /// The relay is there, but not the Mac.
    Offline,
    /// The Mac does not let this phone in, any more or yet.
    Denied,
    Live,
    Lost,
}

pub enum Event {
    State(State),
    List(Vec<Terminal>),
    Screen { id: u32, cols: u16, rows: u16, data: Vec<u8> },
    Output { id: u32, data: Vec<u8> },
    Gone(u32),
    /// How long a message takes there and back.
    Round(Duration),
}

async fn receive(socket: &mut Socket) -> Result<Vec<u8>, Error> {
    loop {
        match socket.next().await.ok_or("The connection was closed")?? {
            Message::Binary(message) => return Ok(message.into()),
            Message::Text(text) => match serde_json::from_str(&text)? {
                FromRelay::Offline => return Err(Refusal::Offline.into()),
                FromRelay::Denied => return Err(Refusal::Denied.into()),
                _ => return Err("Unexpected message of the relay".into()),
            },
            Message::Close(_) => return Err("The connection was closed".into()),
            _ => {}
        }
    }
}

async fn say(socket: &mut Socket, sealed: &mut Sealed, message: &FromPhone) -> Result<(), Error> {
    let message = sealed.seal(&serde_json::to_vec(message)?)?;
    Ok(socket.send(Message::binary(message)).await?)
}

/// Add this phone to the Mac that shows `code`. Returns after its user has
/// agreed, for which `check` gets the number that the Mac shows as well.
pub async fn pair(code: &Code, keys: &Keys, name: &str, check: impl FnOnce(String)) -> Result<Registration, Error> {
    let host = hex::encode(code.host);
    let mut socket = relay::connect(&code.relay, |_| Ok(Enter::Pair { host: host.clone(), ticket: code.secret.ticket() })).await?;
    let mut sealed = tokio::time::timeout(HANDSHAKE, async {
        let mut handshake = Handshake::new_phone(Role::Phone, &keys.noise_private()?, &code.secret.psk())?;
        socket.send(Message::binary(handshake.write()?)).await?;
        handshake.read(&receive(&mut socket).await?)?;
        if handshake.peer() != Some(&code.mac[..]) {
            return Err(Error::from("This is not the Mac that showed the code"));
        }
        socket.send(Message::binary(handshake.write()?)).await?;
        handshake.finish()
    })
    .await??;
    say(&mut socket, &mut sealed, &FromPhone::Pair { name: name.into(), relay_key: keys.relay_public()? }).await?;
    let number = tokio::time::timeout(HANDSHAKE, receive(&mut socket)).await??;
    let number = sealed.open(&number)?;
    let MacMessage::Control(FromMac::Check { number }) = MacMessage::decode(&number)? else { return Err("Unexpected answer of the Mac".into()) };
    check(number);
    let answer = tokio::time::timeout(PAIRING, receive(&mut socket)).await??;
    let answer = sealed.open(&answer)?;
    let MacMessage::Control(FromMac::Paired { mac: name }) = MacMessage::decode(&answer)? else { return Err("Unexpected answer of the Mac".into()) };
    Ok(Registration { relay: code.relay.clone(), host, mac: hex::encode(code.mac), name })
}

/// Stay connected for as long as `commands` is open.
pub async fn run(to: &Registration, keys: &Keys, commands: &mut UnboundedReceiver<Command>, mut on: impl FnMut(Event)) {
    let mut watching = None;
    let mut editor = String::new();
    let mut wait = WAIT;
    loop {
        on(Event::State(State::Connecting));
        let mut was_live = false;
        let error = match session(to, keys, commands, &mut watching, &mut editor, |event| {
            was_live |= matches!(event, Event::State(State::Live));
            on(event);
        })
        .await
        {
            Ok(()) => return,
            Err(error) => error,
        };
        on(Event::State(match error.downcast_ref() {
            Some(Refusal::Offline) => State::Offline,
            Some(Refusal::Denied) => State::Denied,
            None => State::Lost,
        }));
        wait = if was_live { WAIT } else { (wait * 2).min(MAX_WAIT) };
        let until = Instant::now() + wait;
        loop {
            match tokio::time::timeout_at(until.into(), commands.recv()).await {
                Err(_) => break,
                Ok(None) => return,
                Ok(Some(Command::Watch(id))) => watching = Some(id),
                Ok(Some(Command::Unwatch)) => watching = None,
                Ok(Some(Command::Wake)) => break,
            }
        }
    }
}

/// Ends without an error only when `commands` is closed.
async fn session(
    to: &Registration,
    keys: &Keys,
    commands: &mut UnboundedReceiver<Command>,
    watching: &mut Option<u32>,
    editor: &mut String,
    mut on: impl FnMut(Event),
) -> Result<(), Error> {
    let mut socket = relay::connect_phone(&to.relay, &to.host, keys).await?;
    let mut sealed = tokio::time::timeout(HANDSHAKE, async {
        let mut handshake = Handshake::known(Role::Phone, &keys.noise_private()?, &keys::key(&to.mac)?)?;
        socket.send(Message::binary(handshake.write()?)).await?;
        handshake.read(&receive(&mut socket).await?)?;
        handshake.finish()
    })
    .await??;
    say(&mut socket, &mut sealed, &FromPhone::Hello).await?;

    let start = Instant::now();
    let mut tick = tokio::time::interval(PING);
    let mut deadline = Instant::now() + HANDSHAKE;
    let mut received = 0;
    let mut live = false;
    let mut screen = Vec::new();
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let at = start.elapsed().as_micros() as u64;
                say(&mut socket, &mut sealed, &FromPhone::Ping { at, received }).await?;
            }
            _ = tokio::time::sleep_until(deadline.into()) => return Err("No answer".into()),
            command = commands.recv() => match command {
                None => return Ok(()),
                Some(Command::Watch(id)) => {
                    *watching = Some(id);
                    if live { say(&mut socket, &mut sealed, &FromPhone::Watch { id }).await? }
                }
                Some(Command::Unwatch) => {
                    *watching = None;
                    if live { say(&mut socket, &mut sealed, &FromPhone::Unwatch).await? }
                }
                Some(Command::Wake) => {
                    deadline = deadline.min(Instant::now() + DEAD_AFTER_WAKING);
                    tick.reset_immediately();
                }
            },
            message = receive(&mut socket) => {
                let message = sealed.open(&message?)?;
                deadline = Instant::now() + DEAD;
                match MacMessage::decode(&message)? {
                    MacMessage::Control(FromMac::List { run, terminals }) => {
                        // The numbers of an editor that was started again mean other terminals
                        if *editor != run {
                            if !editor.is_empty() && let Some(id) = watching.take() { on(Event::Gone(id)) }
                            *editor = run;
                        }
                        if !live {
                            live = true;
                            on(Event::State(State::Live));
                            if let Some(id) = *watching { say(&mut socket, &mut sealed, &FromPhone::Watch { id }).await? }
                        }
                        on(Event::List(terminals));
                    }
                    MacMessage::Control(FromMac::Gone { id }) => {
                        if *watching == Some(id) { *watching = None }
                        on(Event::Gone(id));
                    }
                    MacMessage::Control(FromMac::Pong { at }) => {
                        on(Event::Round(start.elapsed().saturating_sub(Duration::from_micros(at))));
                    }
                    MacMessage::Control(FromMac::Paired { .. } | FromMac::Check { .. }) => return Err("Unexpected message of the Mac".into()),
                    MacMessage::Screen { id, last, cols, rows, data } => {
                        received += data.len() as u64;
                        screen.extend(data);
                        if last {
                            let data = std::mem::take(&mut screen);
                            if *watching == Some(id) { on(Event::Screen { id, cols, rows, data }) }
                        }
                    }
                    MacMessage::Output { id, data } => {
                        received += data.len() as u64;
                        if *watching == Some(id) { on(Event::Output { id, data: data.to_vec() }) }
                    }
                }
            }
        }
    }
}
