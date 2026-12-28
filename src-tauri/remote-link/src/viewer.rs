//! The side of the phone.

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc::UnboundedReceiver, oneshot};
use tokio_tungstenite::tungstenite::Message;

use crate::code::Code;
use crate::input::{Input, Key, Outcome};
use crate::keys::{self, Keys};
use crate::noise::{Handshake, Role, Sealed};
use crate::proto::{FromMac, FromPhone, MAX_PICTURE, MacMessage, PICTURE_PART, Terminal, picture_part};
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
/// Input is not done later than this: the user has moved on.
const STALE: Duration = Duration::from_secs(15);
/// The same for a picture, which takes a while to send.
const PICTURE_STALE: Duration = Duration::from_secs(60);
/// Parts of a picture that may be on their way. With more, a slow network would hold up
/// the answers for so long that the connection is taken for lost.
const PARTS: usize = 2;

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
    /// Give the terminal that is being watched this size, or its own again.
    Fit(Option<(u32, u16, u16)>),
    /// Turn the wheel over the terminal that is being watched, up or, below zero, down.
    Scroll(u32, i8),
    /// Where notifications go, or that none are wanted.
    Notify(Option<String>),
    /// Type into the terminal that is being watched.
    Type(u32, Input, oneshot::Sender<Outcome>),
    /// Put a picture into the input field of the terminal that is being watched.
    Picture(u32, Vec<u8>, oneshot::Sender<Outcome>),
    /// The app was put away. What was typed is not done later.
    Away,
    /// The app is on screen again.
    Wake,
}

impl Job {
    /// The time in which it may still be done.
    fn left(&self) -> Option<Duration> {
        match self.since.elapsed() {
            Ok(age) => (if self.picture.is_empty() { STALE } else { PICTURE_STALE }).checked_sub(age).filter(|left| !left.is_zero()),
            // The clock was set back
            Err(_) => None,
        }
    }
}

/// The clock of the Mac, as of a moment here.
#[derive(Clone, Copy)]
struct Clock {
    mac: u64,
    here: SystemTime,
}

impl Clock {
    /// Rather too early than too late: the answer took a while to get here.
    fn after(&self, time: Duration) -> Option<u64> {
        Some(self.mac + (self.here.elapsed().ok()? + time).as_millis() as u64)
    }
}

struct Job {
    n: u64,
    id: u32,
    input: Input,
    /// Sent before `input`.
    picture: Vec<u8>,
    done: oneshot::Sender<Outcome>,
    /// By a clock that goes on while the phone sleeps.
    since: SystemTime,
    /// Over any connection.
    sent: bool,
}

/// What was typed and not answered yet. One at a time is on its way.
struct Typing {
    sender: String,
    n: u64,
    jobs: VecDeque<Job>,
    /// The first one was sent over this connection.
    on_its_way: bool,
    /// So much of the picture with this number was sent over this connection.
    uploaded: (u64, usize),
}

impl Typing {
    fn new() -> Self {
        // Without random numbers there is no connection either
        Self { sender: keys::random::<8>().map(hex::encode).unwrap_or_default(), n: 0, jobs: VecDeque::new(), on_its_way: false, uploaded: (0, 0) }
    }

    fn add(&mut self, id: u32, input: Input, done: oneshot::Sender<Outcome>) {
        self.push(id, input, Vec::new(), done);
    }

    fn add_picture(&mut self, id: u32, picture: Vec<u8>, done: oneshot::Sender<Outcome>) {
        if picture.is_empty() || picture.len() > MAX_PICTURE {
            let _ = done.send(Outcome::Unsuitable);
            return;
        }
        self.push(id, Input::Picture { size: picture.len(), seen: None }, picture, done);
    }

    fn push(&mut self, id: u32, input: Input, picture: Vec<u8>, done: oneshot::Sender<Outcome>) {
        self.n += 1;
        self.jobs.push_back(Job { n: self.n, id, input, picture, done, since: SystemTime::now(), sent: false });
    }

    fn lost(job: Job) {
        let _ = job.done.send(if job.sent { Outcome::Unknown } else { Outcome::NotSent });
    }

    fn give_up_old(&mut self) {
        while self.jobs.front().is_some_and(|job| job.left().is_none()) {
            self.jobs.pop_front().map(Self::lost);
            self.on_its_way = false;
        }
    }

    fn give_up_all(&mut self) {
        self.jobs.drain(..).for_each(Self::lost);
        self.on_its_way = false;
    }

    fn answered(&mut self, n: u64, outcome: Outcome) {
        if let Some(job) = self.jobs.pop_front_if(|job| job.n == n) {
            let _ = job.done.send(outcome);
            self.on_its_way = false;
        }
    }

    /// An editor of before would end the connection.
    fn refuse_unknown(&mut self, erases: bool, pictures: bool) {
        let is_unknown = |job: &mut Job| match job.input {
            Input::Key { key: Key::Backspace, .. } => !erases,
            Input::Picture { .. } => !pictures,
            _ => false,
        };
        while let Some(job) = self.jobs.pop_front_if(is_unknown) {
            let _ = job.done.send(Outcome::TooOld);
            self.on_its_way = false;
        }
    }

    /// The next part of the picture that is to be sent before its input.
    fn next_part(&mut self) -> Option<Vec<u8>> {
        self.give_up_old();
        let job = self.jobs.front()?;
        if self.uploaded.0 != job.n {
            self.uploaded = (job.n, 0);
        }
        let rest = &job.picture[self.uploaded.1..];
        let part = &rest[..rest.len().min(PICTURE_PART)];
        self.uploaded.1 += part.len();
        (!part.is_empty()).then(|| picture_part(job.n, part))
    }

    /// The next one to be sent.
    fn next(&mut self, run: &str, clock: Clock) -> Option<FromPhone> {
        self.give_up_old();
        if self.on_its_way {
            return None;
        }
        let job = self.jobs.front_mut()?;
        if !job.picture.is_empty() && self.uploaded != (job.n, job.picture.len()) {
            return None;
        }
        let until = clock.after(job.left()?)?;
        if job.sent {
            // Counted over another connection
            *job.input.seen_mut() = None;
        }
        (job.sent, self.on_its_way) = (true, true);
        Some(FromPhone::Type { run: run.into(), sender: self.sender.clone(), n: job.n, id: job.id, until, input: job.input.clone() })
    }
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
    /// Which start of the editor the numbers of the terminals belong to. Before its first list.
    Editor(String),
    /// The terminals, and whether this phone may type.
    List(Vec<Terminal>, bool),
    /// `seen` counts the content so far, for `Input::Key`.
    Screen { id: u32, cols: u16, rows: u16, seen: u64, data: Vec<u8> },
    Output { id: u32, seen: u64, data: Vec<u8> },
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
    let mut fit = None;
    let mut notify = None;
    let mut typing = Typing::new();
    let mut wait = WAIT;
    loop {
        on(Event::State(State::Connecting));
        let mut was_live = false;
        let error = match session(to, keys, commands, &mut watching, &mut editor, &mut fit, &mut notify, &mut typing, |event| {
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
        (typing.on_its_way, typing.uploaded) = (false, (0, 0));
        wait = if was_live { WAIT } else { (wait * 2).min(MAX_WAIT) };
        let until = Instant::now() + wait;
        loop {
            typing.give_up_old();
            match tokio::time::timeout_at(until.into(), commands.recv()).await {
                Err(_) => break,
                Ok(None) => return,
                Ok(Some(Command::Watch(id))) => watching = Some(id),
                Ok(Some(Command::Unwatch)) => watching = None,
                Ok(Some(Command::Fit(size))) => fit = size,
                Ok(Some(Command::Scroll(..))) => {}
                Ok(Some(Command::Notify(token))) => notify = Some(token),
                Ok(Some(Command::Type(id, input, done))) => typing.add(id, input, done),
                Ok(Some(Command::Picture(id, picture, done))) => typing.add_picture(id, picture, done),
                Ok(Some(Command::Away)) => typing.give_up_all(),
                Ok(Some(Command::Wake)) => break,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Ends without an error only when `commands` is closed.
async fn session(
    to: &Registration,
    keys: &Keys,
    commands: &mut UnboundedReceiver<Command>,
    watching: &mut Option<u32>,
    editor: &mut String,
    fit: &mut Option<(u32, u16, u16)>,
    notify: &mut Option<Option<String>>,
    typing: &mut Typing,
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
    let (mut scrolls, mut erases, mut pictures) = (false, false, false);
    // When the parts of a picture were sent that the Mac has not answered yet
    let mut parts = VecDeque::new();
    let mut clock = None;
    let mut screen = Vec::new();
    loop {
        typing.give_up_old();
        if live {
            typing.refuse_unknown(erases, pictures);
            while parts.len() < PARTS && let Some(part) = typing.next_part() {
                socket.send(Message::binary(sealed.seal(&part)?)).await?;
                let at = start.elapsed().as_micros() as u64;
                say(&mut socket, &mut sealed, &FromPhone::Ping { at, received }).await?;
                parts.push_back(at);
            }
        }
        if live && let Some(message) = clock.and_then(|clock| typing.next(editor, clock)) {
            say(&mut socket, &mut sealed, &message).await?;
        }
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
                Some(Command::Fit(size)) => {
                    *fit = size;
                    if live {
                        say(&mut socket, &mut sealed, &size.map_or(FromPhone::Unfit, |(id, cols, rows)| FromPhone::Fit { id, cols, rows })).await?;
                    }
                }
                Some(Command::Scroll(id, notches)) => {
                    if live && scrolls && *watching == Some(id) { say(&mut socket, &mut sealed, &FromPhone::Scroll { id, notches }).await? }
                }
                Some(Command::Notify(token)) => {
                    *notify = Some(token.clone());
                    if live { say(&mut socket, &mut sealed, &FromPhone::Notify { token }).await? }
                }
                Some(Command::Type(id, input, done)) => typing.add(id, input, done),
                Some(Command::Picture(id, picture, done)) => typing.add_picture(id, picture, done),
                Some(Command::Away) => {
                    typing.give_up_all();
                    if live && fit.is_some() { say(&mut socket, &mut sealed, &FromPhone::Unfit).await? }
                }
                Some(Command::Wake) => {
                    if live && let Some((id, cols, rows)) = *fit { say(&mut socket, &mut sealed, &FromPhone::Fit { id, cols, rows }).await? }
                    deadline = deadline.min(Instant::now() + DEAD_AFTER_WAKING);
                    tick.reset_immediately();
                }
            },
            message = receive(&mut socket) => {
                let message = sealed.open(&message?)?;
                deadline = Instant::now() + DEAD;
                match MacMessage::decode(&message)? {
                    MacMessage::Control(FromMac::List { run, terminals, may_type, scrolls: can_scroll, erases: can_erase, pictures: can_see }) => {
                        (scrolls, erases, pictures) = (can_scroll, can_erase, can_see);
                        // The numbers of an editor that was started again mean other terminals
                        if *editor != run {
                            if !editor.is_empty() && let Some(id) = watching.take() { on(Event::Gone(id)) }
                            typing.give_up_all();
                            *editor = run;
                            on(Event::Editor(editor.clone()));
                        }
                        if !live {
                            live = true;
                            on(Event::State(State::Live));
                            if let Some(token) = notify.clone() { say(&mut socket, &mut sealed, &FromPhone::Notify { token }).await? }
                            if let Some(id) = *watching {
                                say(&mut socket, &mut sealed, &FromPhone::Watch { id }).await?;
                                if let Some((id, cols, rows)) = fit.filter(|fit| fit.0 == id) {
                                    say(&mut socket, &mut sealed, &FromPhone::Fit { id, cols, rows }).await?;
                                }
                            }
                        }
                        on(Event::List(terminals, may_type));
                    }
                    MacMessage::Control(FromMac::Typed { n, outcome }) => typing.answered(n, outcome),
                    MacMessage::Control(FromMac::Gone { id }) => {
                        if *watching == Some(id) { *watching = None }
                        on(Event::Gone(id));
                    }
                    MacMessage::Control(FromMac::Pong { at, now }) => {
                        parts.pop_front_if(|part| *part == at);
                        clock = Some(Clock { mac: now, here: SystemTime::now() });
                        on(Event::Round(start.elapsed().saturating_sub(Duration::from_micros(at))));
                    }
                    MacMessage::Control(FromMac::Paired { .. } | FromMac::Check { .. }) => return Err("Unexpected message of the Mac".into()),
                    MacMessage::Screen { id, last, cols, rows, data } => {
                        received += data.len() as u64;
                        screen.extend(data);
                        if last {
                            let data = std::mem::take(&mut screen);
                            if *watching == Some(id) { on(Event::Screen { id, cols, rows, seen: received, data }) }
                        }
                    }
                    MacMessage::Output { id, data } => {
                        received += data.len() as u64;
                        if *watching == Some(id) { on(Event::Output { id, seen: received, data: data.to_vec() }) }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn does_not_send_an_editor_of_before_what_it_does_not_know() {
        let mut typing = Typing::new();
        let mut add = |key| {
            let (done, answer) = oneshot::channel();
            typing.add(1, Input::Key { key, seen: None }, done);
            answer
        };
        let (mut erase, _up) = (add(Key::Backspace), add(Key::Up));
        typing.refuse_unknown(false, false);
        assert_eq!(erase.try_recv(), Ok(Outcome::TooOld));
        let next = typing.next("", Clock { mac: 0, here: SystemTime::now() });
        assert!(matches!(next, Some(FromPhone::Type { input: Input::Key { key: Key::Up, .. }, .. })));
    }

    #[test]
    fn sends_a_picture_in_parts_before_its_input_and_again_over_another_connection() {
        let mut typing = Typing::new();
        let (done, _answer) = oneshot::channel();
        let picture: Vec<u8> = (0..PICTURE_PART + 10).map(|n| n as u8).collect();
        typing.add_picture(1, picture.clone(), done);
        let clock = Clock { mac: 0, here: SystemTime::now() };
        for _ in 0..2 {
            assert_eq!(typing.next_part(), Some(picture_part(1, &picture[..PICTURE_PART])));
            assert!(typing.next("", clock).is_none());
            assert_eq!(typing.next_part(), Some(picture_part(1, &picture[PICTURE_PART..])));
            assert_eq!(typing.next_part(), None);
            assert!(matches!(typing.next("", clock), Some(FromPhone::Type { n: 1, input: Input::Picture { size, .. }, .. }) if size == picture.len()));
            (typing.on_its_way, typing.uploaded) = (false, (0, 0));
        }
        let (done, mut answer) = oneshot::channel();
        typing.add_picture(1, vec![0; MAX_PICTURE + 1], done);
        assert_eq!(answer.try_recv(), Ok(Outcome::Unsuitable));
    }
}
