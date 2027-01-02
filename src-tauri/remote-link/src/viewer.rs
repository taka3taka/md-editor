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
use crate::proto::{Answer, Ask, FromMac, FromPhone, Kind, MAX_WISH, MAX_ANSWER, MAX_PICTURE, MAX_SAVED, MacMessage, PICTURE_PART, Shown, TEXT_PART, Terminal, Why, pack_answer, picture_part, text_part};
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
    /// Something about the files on the Mac, with the text to be saved. The answer is as of
    /// `pack_answer`. The first of `root` is found out with `Ask::Folder`.
    File { root: Option<String>, ask: Ask, text: Vec<u8>, done: oneshot::Sender<Vec<u8>> },
    /// Close the editor on the Mac and open it again. Not done later when there is no connection.
    Restart,
    /// Have an agent make something. Not done later either.
    Make(Kind, String),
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

struct FileJob {
    n: u64,
    root: Option<String>,
    ask: Ask,
    /// Sent before `ask`.
    text: Vec<u8>,
    done: oneshot::Sender<Vec<u8>>,
    /// When something last came of it.
    moved: SystemTime,
    sent: bool,
}

/// Questions about files that were not answered yet. One at a time is on its way. Asked again
/// after the connection was lost: saving the same twice changes nothing.
#[derive(Default)]
struct Filing {
    n: u64,
    jobs: VecDeque<FileJob>,
    on_its_way: bool,
    /// So much of the text of the first one was sent over this connection.
    uploaded: usize,
    answer: Vec<u8>,
}

impl Filing {
    fn add(&mut self, root: Option<String>, ask: Ask, text: Vec<u8>, done: oneshot::Sender<Vec<u8>>) {
        if text.len() > MAX_SAVED {
            let _ = done.send(pack_answer(&Answer::Failed { why: Why::TooLarge }, &[]));
            return;
        }
        if !matches!(ask, Ask::Save { .. }) {
            self.drop_looks();
        }
        self.n += 1;
        self.jobs.push_back(FileJob { n: self.n, root, ask, text, done, moved: SystemTime::now(), sent: false });
    }

    /// The user looks at something else by now. What is saved is not given up.
    fn drop_looks(&mut self) {
        let is_look = |job: &FileJob| !matches!(job.ask, Ask::Save { .. });
        if self.jobs.front().is_some_and(is_look) {
            self.restart();
        }
        for job in std::mem::take(&mut self.jobs) {
            if is_look(&job) {
                let _ = job.done.send(pack_answer(&Answer::Failed { why: Why::Unknown }, &[]));
            } else {
                self.jobs.push_back(job);
            }
        }
    }

    /// Begin again with the first one.
    fn restart(&mut self) {
        (self.on_its_way, self.uploaded) = (false, 0);
        self.answer.clear();
    }

    fn end(&mut self, why: impl Fn(&FileJob) -> Why) {
        if let Some(job) = self.jobs.pop_front() {
            let why = why(&job);
            let _ = job.done.send(pack_answer(&Answer::Failed { why }, &[]));
        }
        self.restart();
    }

    fn lost(job: &FileJob) -> Why {
        if job.sent { Why::Unknown } else { Why::NotSent }
    }

    fn give_up_old(&mut self) {
        while self.jobs.front().is_some_and(|job| job.moved.elapsed().is_ok_and(|age| age > STALE)) {
            self.end(Self::lost);
            // The next one has only waited for it
            self.touch();
        }
    }

    fn give_up_all(&mut self) {
        while !self.jobs.is_empty() {
            self.end(Self::lost);
        }
    }

    fn touch(&mut self) {
        if let Some(job) = self.jobs.front_mut() {
            job.moved = SystemTime::now();
        }
    }

    fn next_part(&mut self) -> Option<Vec<u8>> {
        let job = self.jobs.front()?;
        let rest = &job.text[self.uploaded..];
        let part = &rest[..rest.len().min(TEXT_PART)];
        if part.is_empty() {
            return None;
        }
        self.uploaded += part.len();
        let part = text_part(job.n, part);
        self.touch();
        Some(part)
    }

    fn next(&mut self) -> Option<FromPhone> {
        let job = self.jobs.front_mut()?;
        if self.on_its_way || self.uploaded != job.text.len() {
            return None;
        }
        (job.sent, self.on_its_way) = (true, true);
        Some(FromPhone::File { n: job.n, root: job.root.clone(), ask: job.ask.clone() })
    }

    fn answered(&mut self, n: u64, last: bool, data: &[u8]) -> Result<(), Error> {
        // It may have been given up
        if self.jobs.front().is_none_or(|job| job.n != n) {
            return Ok(());
        }
        if self.answer.len() + data.len() > MAX_ANSWER {
            return Err("The answer is too large".into());
        }
        self.answer.extend(data);
        if last && let Some(job) = self.jobs.pop_front() {
            let _ = job.done.send(std::mem::take(&mut self.answer));
            self.restart();
        }
        self.touch();
        Ok(())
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
    /// The terminals, whether this phone may type, and the files that were shown on the Mac.
    List(Vec<Terminal>, bool, Vec<Shown>),
    /// Before each list: whether the editor can be started again from here, whether a newer one
    /// takes its place then, and whether it can be asked to make something.
    Able { restarts: bool, newer: bool, makes: bool },
    /// Whether the editor is being started again, as it was asked to.
    Restarting(bool),
    /// The same for what is to be made.
    Making(bool),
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
    let mut filing = Filing::default();
    let mut wait = WAIT;
    loop {
        on(Event::State(State::Connecting));
        let mut was_live = false;
        let error = match session(to, keys, commands, &mut watching, &mut editor, &mut fit, &mut notify, &mut typing, &mut filing, |event| {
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
        filing.restart();
        wait = if was_live { WAIT } else { (wait * 2).min(MAX_WAIT) };
        let until = Instant::now() + wait;
        loop {
            typing.give_up_old();
            filing.give_up_old();
            match tokio::time::timeout_at(until.into(), commands.recv()).await {
                Err(_) => break,
                Ok(None) => return,
                Ok(Some(Command::Watch(id))) => watching = Some(id),
                Ok(Some(Command::Unwatch)) => watching = None,
                Ok(Some(Command::Fit(size))) => fit = size,
                Ok(Some(Command::Scroll(..))) => {}
                Ok(Some(Command::Restart)) => on(Event::Restarting(false)),
                Ok(Some(Command::Make(..))) => on(Event::Making(false)),
                Ok(Some(Command::Notify(token))) => notify = Some(token),
                Ok(Some(Command::Type(id, input, done))) => typing.add(id, input, done),
                Ok(Some(Command::Picture(id, picture, done))) => typing.add_picture(id, picture, done),
                Ok(Some(Command::File { root, ask, text, done })) => filing.add(root, ask, text, done),
                Ok(Some(Command::Away)) => {
                    typing.give_up_all();
                    filing.give_up_all();
                }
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
    filing: &mut Filing,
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
    let mut filed = 0;
    let mut live = false;
    let (mut scrolls, mut erases, mut pictures, mut files, mut restarts, mut makes) = (false, false, false, false, false, false);
    // When the parts of a picture were sent that the Mac has not answered yet
    let mut parts = VecDeque::new();
    let mut clock = None;
    let mut screen = Vec::new();
    loop {
        typing.give_up_old();
        filing.give_up_old();
        if live {
            typing.refuse_unknown(erases, pictures);
            while !files && !filing.jobs.is_empty() {
                filing.end(|_| Why::TooOld);
            }
            while parts.len() < PARTS && let Some(part) = typing.next_part().or_else(|| filing.next_part()) {
                socket.send(Message::binary(sealed.seal(&part)?)).await?;
                let at = start.elapsed().as_micros() as u64;
                say(&mut socket, &mut sealed, &FromPhone::Ping { at, received, filed }).await?;
                parts.push_back(at);
            }
            if let Some(message) = filing.next() {
                say(&mut socket, &mut sealed, &message).await?;
            }
        }
        if live && let Some(message) = clock.and_then(|clock| typing.next(editor, clock)) {
            say(&mut socket, &mut sealed, &message).await?;
        }
        tokio::select! {
            _ = tick.tick() => {
                let at = start.elapsed().as_micros() as u64;
                say(&mut socket, &mut sealed, &FromPhone::Ping { at, received, filed }).await?;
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
                Some(Command::Restart) => {
                    if live && restarts { say(&mut socket, &mut sealed, &FromPhone::Restart { run: editor.clone() }).await? } else { on(Event::Restarting(false)) }
                }
                Some(Command::Make(kind, text)) => {
                    if live && makes && text.len() <= MAX_WISH { say(&mut socket, &mut sealed, &FromPhone::Make { run: editor.clone(), kind, text }).await? } else { on(Event::Making(false)) }
                }
                Some(Command::Notify(token)) => {
                    *notify = Some(token.clone());
                    if live { say(&mut socket, &mut sealed, &FromPhone::Notify { token }).await? }
                }
                Some(Command::Type(id, input, done)) => typing.add(id, input, done),
                Some(Command::Picture(id, picture, done)) => typing.add_picture(id, picture, done),
                Some(Command::File { root, ask, text, done }) => filing.add(root, ask, text, done),
                Some(Command::Away) => {
                    typing.give_up_all();
                    filing.give_up_all();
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
                    MacMessage::Control(FromMac::List { run, terminals, may_type, scrolls: can_scroll, erases: can_erase, pictures: can_see, files: can_file, shown, restarts: can_restart, newer, makes: can_make }) => {
                        (scrolls, erases, pictures, files, restarts, makes) = (can_scroll, can_erase, can_see, can_file, can_restart, can_make);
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
                        on(Event::Able { restarts, newer, makes });
                        on(Event::List(terminals, may_type, shown));
                    }
                    MacMessage::Control(FromMac::Typed { n, outcome }) => typing.answered(n, outcome),
                    MacMessage::Control(FromMac::Restarting { begun }) => on(Event::Restarting(begun)),
                    MacMessage::Control(FromMac::Making { begun }) => on(Event::Making(begun)),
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
                    MacMessage::File { n, last, data } => {
                        filed += data.len() as u64;
                        filing.answered(n, last, data)?;
                        // At once, so that the Mac goes on with the next part
                        let at = start.elapsed().as_micros() as u64;
                        say(&mut socket, &mut sealed, &FromPhone::Ping { at, received, filed }).await?;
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
    fn looks_only_at_the_latest_but_saves_everything() {
        let mut filing = Filing::default();
        let add = |filing: &mut Filing, ask: Ask, text: &[u8]| {
            let (done, answer) = oneshot::channel();
            filing.add(None, ask, text.to_vec(), done);
            answer
        };
        let read = |path: &str| Ask::Read { path: path.into() };
        let asked = |filing: &mut Filing| match filing.next() {
            Some(FromPhone::File { n, .. }) => n,
            other => panic!("{other:?}"),
        };
        let mut first = add(&mut filing, read("a"), b"");
        assert_eq!(asked(&mut filing), 1);
        filing.answered(1, false, b"half").unwrap();
        let mut save = add(&mut filing, Ask::Save { path: "b".into(), hash: String::new(), size: 1 }, b"x");
        let mut second = add(&mut filing, read("c"), b"");
        assert!(first.try_recv().is_ok() && save.try_recv().is_err());
        // What was still on its way
        filing.answered(1, true, b"rest").unwrap();
        assert!(filing.next_part().is_some());
        assert_eq!(asked(&mut filing), 2);
        filing.answered(2, true, b"saved").unwrap();
        assert_eq!(save.try_recv().unwrap(), b"saved");
        assert_eq!(asked(&mut filing), 3);
        filing.answered(3, true, b"text").unwrap();
        assert_eq!(second.try_recv().unwrap(), b"text");
    }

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
