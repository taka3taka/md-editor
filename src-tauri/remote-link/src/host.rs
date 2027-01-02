//! The side of the Mac: lets in the phones that were added, and shows them the terminals.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio_tungstenite::tungstenite::Message;

use crate::Error;
use crate::activity;
use crate::code::{Code, Secret};
use crate::input::{Input, Outcome, Typist};
use crate::keys::{self, Keys};
use crate::noise::{Handshake, MAX_PLAIN, Role, Sealed};
use crate::proto::{Answer, Ask, FromMac, FromPhone, Kind, MAX_PICTURE, MAX_SAVED, MAX_WISH, MacMessage, Place, Shown, Terminal, Why, pack_answer, read_picture_part, read_text_part};
use crate::relay::{self, Alert, FromRelay, ID_BYTES, Refusal, ToRelay};
use crate::tap::{Next, Terminals, Watch};

pub const MAX_DEVICES: usize = 5;
const PAIRING: Duration = Duration::from_secs(120);
const PAIRING_FAILURES: u32 = 3;
const HANDSHAKE: Duration = Duration::from_secs(10);
/// A phone that shows the app says something every second.
const PRESENT: Duration = Duration::from_secs(3);
/// After this long without a word the terminal is given back, and after `GONE` the phone is cut off.
const AWAY: Duration = Duration::from_secs(10);
const GONE: Duration = Duration::from_secs(60);
/// Changes of its token over one connection. Usually there is one at most.
const MAX_TOKENS: u32 = 4;
/// How often new output is sent.
const FLUSH: Duration = Duration::from_millis(16);
/// Bytes on the way to a phone, after which the rest waits here.
const WINDOW: u64 = 256 * 1024;
/// The same for files. Less, so that the answers to `Ping` are not held up for long.
const FILE_WINDOW: u64 = 64 * 1024;
/// A phone gives up when nothing has arrived completely for three seconds.
const FILE_CHUNK: usize = 16 * 1024;
/// Questions about files at the same time. A disk that does not answer must not take all threads.
const FILE_THREADS: usize = 4;
/// The relay is heard from every 25 seconds.
const SILENCE: Duration = Duration::from_secs(60);
const WAIT: Duration = Duration::from_secs(1);
const MAX_WAIT: Duration = Duration::from_secs(30);
/// Space for the header of a message with the content of a terminal.
const CHUNK: usize = MAX_PLAIN - 16;
const QUEUE: usize = 64;
/// More than the relay lets in.
const MAX_PEERS: usize = 8;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Device {
    pub name: String,
    /// The key of the phone.
    pub noise: String,
    /// What the relay recognizes the phone by.
    pub relay: String,
    /// Milliseconds since 1970.
    pub added: u64,
    /// Whether it may type, and not only look.
    #[serde(default)]
    pub may_type: bool,
    /// Where its notifications go.
    #[serde(default)]
    pub push: Option<String>,
}

/// What has to be kept secret and safe from changes.
#[derive(Clone, Serialize, Deserialize)]
pub struct Safe {
    pub keys: Keys,
    pub devices: Vec<Device>,
}

struct Pairing {
    /// Tells this code from the ones before.
    turn: u64,
    secret: Secret,
    until: Instant,
    failures: u32,
    /// The phone that waits for the answer of the user.
    asking: Option<Asking>,
    answer: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Asking {
    pub name: String,
    /// Shown on both screens. The name is up to the phone, this is not.
    pub number: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Connection {
    Off,
    Connecting,
    Online,
    /// The relay does not know this Mac.
    Denied,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStatus {
    pub name: String,
    pub key: String,
    pub added: u64,
    pub online: bool,
    pub may_type: bool,
    /// Removed, but it would be back after a restart.
    pub unsaved: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub connection: Connection,
    /// What the relay has to be told so that it lets this Mac in.
    pub number: String,
    pub devices: Vec<DeviceStatus>,
    pub pairing: bool,
    pub asking: Option<Asking>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Forbidden {
    Everything,
    Typing,
}

/// What the editor does for this.
pub trait Editor: Send + Sync {
    /// What has the keyboard of a shell.
    fn foreground(&self, id: u32) -> &'static str;
    /// When something last happened in a terminal, in milliseconds since 1970, or 0.
    fn updated(&self, id: u32) -> u64;
    /// Must not wait for the program in the terminal; fails when it does not read.
    fn write(&self, id: u32, bytes: &[u8]) -> Result<(), Error>;
    /// Keeps a picture from a phone for a while, and returns where. Fails when it is none.
    fn keep_picture(&self, picture: &[u8]) -> Result<String, Error>;
    /// Answers about the folder that is open, and nothing outside of it. `text` is the one to
    /// be saved. Returns the content of the file as well. May take a while, and is to stop
    /// as soon as `go_on` says no: the phone has moved on, or may not save any more.
    fn file(&self, root: Option<&str>, ask: &Ask, text: &[u8], go_on: &dyn Fn() -> bool) -> (Answer, Vec<u8>);
    /// Whether there is a note about what is worked on there. Asked for again and again, so it
    /// must not wait for the disk.
    fn has_note(&self, place: &Place) -> bool;
    /// That note, and nothing else. May take a while.
    fn note(&self, place: &Place) -> (Answer, Vec<u8>);
    /// What was shown lately of the folder that is open, the latest first. Asked for again and
    /// again, so it must not wait for the disk.
    fn shown(&self) -> Vec<Shown>;
    /// Whether it can be started again from a phone, and whether a newer one takes its place
    /// then. Asked for again and again as well.
    fn restarts(&self) -> Option<bool>;
    /// Close the editor in a moment, and open it again. Returns whether it has begun.
    fn restart(&self) -> bool;
    /// Have an agent make this, in a new terminal. Returns whether it was passed on.
    fn make(&self, kind: Kind, text: &str) -> bool;
    /// An agent has asked something since the last time.
    fn asked(&self, id: u32) -> bool;
    /// Gives a terminal the size of a phone, or its own again.
    fn fit(&self, id: u32, size: Option<(u16, u16)>);
    /// A phone has typed into this terminal.
    fn typed(&self, id: u32);
    /// May wait for the user.
    fn save(&self, safe: &Safe) -> Result<(), Error>;
    /// Notes at once what the phone with this key lost, so that it stays that
    /// way when `save` fails or the editor ends before it.
    fn forbid(&self, key: &str, what: Forbidden) -> Result<(), Error>;
    /// The user has let this phone in once more, and this was saved.
    fn readmit(&self, key: &str) -> Result<(), Error>;
    /// It may type, and this was saved.
    fn permit_typing(&self, key: &str) -> Result<(), Error>;
    /// The status is another one.
    fn changed(&self);
}

/// The last input of a phone, so that it is not done twice.
struct Typed {
    /// Tells this start of the phone app from others.
    sender: String,
    n: u64,
    /// Nothing while it is being done.
    outcome: Option<Outcome>,
}

pub struct Host {
    relay: String,
    name: String,
    terminals: Arc<Terminals>,
    safe: Arc<Mutex<Safe>>,
    pairing: Mutex<Option<Pairing>>,
    /// Phones whose removal could not be saved. They are not let in, and can be removed once more.
    unsaved: Mutex<Vec<Device>>,
    /// Held while saving, which may wait for the user. Taken before `safe`.
    saving: Arc<Mutex<()>>,
    /// A save of tokens waits already, and will see the latest.
    save_waits: Arc<AtomicBool>,
    connection: Mutex<Connection>,
    online: Mutex<BTreeSet<String>>,
    /// Tells this start of the editor from others.
    run: String,
    wake: Notify,
    /// By what the relay recognizes the phone by.
    typed: Arc<Mutex<HashMap<String, Typed>>>,
    /// One text at a time, also from several phones.
    typing: Arc<Mutex<()>>,
    /// Typing that has begun does not go on after this was turned off.
    on: Arc<AtomicBool>,
    /// Counts how often typing was forbidden, so that the latest answer of the user counts.
    denials: AtomicU64,
    fits: Arc<Fits>,
    files: Arc<Semaphore>,
    editor: Arc<dyn Editor>,
}

/// The terminals that have the size of a phone, with the number of the `Fit` that gave it.
#[derive(Default)]
struct Fits {
    next: AtomicU64,
    current: Mutex<HashMap<u32, u64>>,
}

/// Gives the terminal its own size again when the phone leaves, however that happens.
struct Fit {
    terminal: u32,
    number: u64,
    fits: Arc<Fits>,
    editor: Arc<dyn Editor>,
}

impl Fit {
    fn new(fits: &Arc<Fits>, editor: &Arc<dyn Editor>, terminal: u32, size: (u16, u16)) -> Self {
        let number = fits.next.fetch_add(1, Ordering::SeqCst);
        let mut current = lock(&fits.current);
        current.insert(terminal, number);
        editor.fit(terminal, Some(size));
        drop(current);
        Self { terminal, number, fits: fits.clone(), editor: editor.clone() }
    }
}

impl Drop for Fit {
    fn drop(&mut self) {
        let mut current = lock(&self.fits.current);
        // Another phone, or a new size, may have taken over
        if current.get(&self.terminal) == Some(&self.number) {
            current.remove(&self.terminal);
            self.editor.fit(self.terminal, None);
        }
    }
}

struct TurnOff(Arc<AtomicBool>);

impl Drop for TurnOff {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

/// Shown in a question to the user, so it must not look like anything else.
pub fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| c.is_alphanumeric() || " -_.()'’".contains(*c)).take(40).collect();
    if name.trim().is_empty() { "iPhone".into() } else { name.trim().into() }
}

impl Host {
    pub fn new(
        relay: String,
        name: String,
        terminals: Arc<Terminals>,
        safe: Safe,
        editor: Arc<dyn Editor>,
    ) -> Result<Self, Error> {
        relay::url(&relay)?;
        Ok(Self {
            relay,
            name,
            terminals,
            safe: Arc::new(Mutex::new(safe)),
            pairing: Mutex::default(),
            unsaved: Mutex::default(),
            saving: Arc::default(),
            save_waits: Arc::default(),
            connection: Mutex::new(Connection::Off),
            online: Mutex::default(),
            run: hex::encode(keys::random::<8>()?),
            wake: Notify::new(),
            typed: Arc::default(),
            typing: Arc::default(),
            on: Arc::default(),
            denials: AtomicU64::new(0),
            fits: Arc::default(),
            files: Arc::new(Semaphore::new(FILE_THREADS)),
            editor,
        })
    }

    /// Of this Mac.
    pub fn keys(&self) -> Keys {
        lock(&self.safe).keys.clone()
    }

    pub fn status(&self) -> Result<Status, Error> {
        let safe = lock(&self.safe).clone();
        let online = lock(&self.online).clone();
        let unsaved = lock(&self.unsaved).clone();
        let pairing = lock(&self.pairing);
        let status = |device: Device, unsaved: bool| DeviceStatus { online: !unsaved && online.contains(&device.relay), name: device.name, key: device.noise, added: device.added, may_type: device.may_type && !unsaved, unsaved };
        Ok(Status {
            connection: *lock(&self.connection),
            number: safe.keys.relay_public()?,
            devices: safe.devices.into_iter().map(|device| status(device, false)).chain(unsaved.into_iter().map(|device| status(device, true))).collect(),
            pairing: pairing.is_some(),
            asking: pairing.as_ref().and_then(|pairing| pairing.asking.clone()),
        })
    }

    /// Returns what the QR code says. A code from before stops working.
    pub fn start_pairing(&self) -> Result<String, Error> {
        let safe = lock(&self.safe).clone();
        if safe.devices.len() >= MAX_DEVICES {
            return Err("No more phones can be added".into());
        }
        let secret = Secret::generate()?;
        let turn = u64::from_be_bytes(keys::random()?);
        let code = Code {
            relay: self.relay.clone(),
            host: keys::key(&safe.keys.relay_public()?)?,
            mac: keys::key(safe.keys.noise_public())?,
            secret: secret.clone(),
        };
        *lock(&self.pairing) = Some(Pairing { turn, secret, until: Instant::now() + PAIRING, failures: 0, asking: None, answer: None });
        self.update();
        Ok(code.to_text())
    }

    pub fn cancel_pairing(&self) {
        *lock(&self.pairing) = None;
        self.update();
    }

    /// The answer of the user to the phone that was shown with this number, and to no other.
    pub fn answer(&self, number: &str, allow: bool) {
        if let Some(pairing) = lock(&self.pairing).as_mut().filter(|pairing| pairing.asking.as_ref().is_some_and(|asking| asking.number == number)) {
            pairing.answer = Some(allow);
        }
        self.wake.notify_one();
    }

    /// The phone with this key is not let in any more, and is cut off if it is there.
    pub fn revoke(&self, key: &str) -> Result<(), Error> {
        {
            let mut safe = lock(&self.safe);
            lock(&self.unsaved).extend(safe.devices.extract_if(.., |device| device.noise == key));
        }
        // Cut off first: saving may wait for the user, and may fail
        self.update();
        let noted = self.editor.forbid(key, Forbidden::Everything);
        let saving = lock(&self.saving);
        let (safe, removed) = {
            let safe = lock(&self.safe);
            (safe.clone(), lock(&self.unsaved).clone())
        };
        let saved = self.editor.save(&safe).or(noted);
        if saved.is_ok() {
            lock(&self.unsaved).retain(|device| !removed.contains(device));
        }
        drop(saving);
        self.editor.changed();
        saved
    }

    /// The same, for the key the relay knows it by. Nothing when there is no such phone.
    pub fn revoke_relay(&self, relay: &str) -> Result<(), Error> {
        // Those that could not be saved last time as well, or trying again would do nothing
        let find = |devices: &[Device]| devices.iter().filter(|device| device.relay == relay).map(|device| device.noise.clone()).collect::<Vec<_>>();
        let mut phones = find(&lock(&self.safe).devices);
        phones.extend(find(&lock(&self.unsaved)));
        phones.iter().try_for_each(|key| self.revoke(key))
    }

    /// Let a phone type, or only look again.
    pub fn allow_typing(&self, key: &str, allow: bool) -> Result<(), Error> {
        let mut noted = Ok(());
        if !allow {
            // At once: saving may wait for the user, and may fail
            self.denials.fetch_add(1, Ordering::SeqCst);
            self.set_typing(key, false);
            self.update();
            noted = self.editor.forbid(key, Forbidden::Typing);
        }
        let denials = self.denials.load(Ordering::SeqCst);
        let saving = lock(&self.saving);
        let mut safe = lock(&self.safe).clone();
        let device = safe.devices.iter_mut().find(|device| device.noise == key).ok_or("This phone was removed")?;
        device.may_type = allow;
        let mut saved = self.editor.save(&safe);
        if allow {
            saved = saved.and_then(|()| self.editor.permit_typing(key));
            let mut devices = lock(&self.safe);
            if saved.is_ok() && self.denials.load(Ordering::SeqCst) != denials {
                saved = Err("Typing was forbidden meanwhile".into());
            }
            match devices.devices.iter_mut().find(|device| device.noise == key) {
                Some(device) if saved.is_ok() => device.may_type = true,
                _ => {
                    let before = devices.clone();
                    drop(devices);
                    // Not allowed after all, so it must not be after a restart either
                    let _ = self.editor.forbid(key, Forbidden::Typing);
                    let _ = self.editor.save(&before);
                }
            }
        }
        drop(saving);
        self.update();
        if allow { saved } else { saved.or(noted) }
    }

    /// The user of the Mac wants the terminal in its own size.
    pub fn unfit(&self, terminal: u32) {
        let mut current = lock(&self.fits.current);
        if current.remove(&terminal).is_some() {
            self.editor.fit(terminal, None);
        }
    }

    fn may_type(&self, relay: Option<&String>) -> bool {
        lock(&self.safe).devices.iter().any(|device| device.may_type && Some(&device.relay) == relay)
    }

    /// Where the notifications of a phone go. Kept with the phone, so that they go on after a restart.
    fn set_push(&self, relay: Option<&String>, token: Option<String>, changes: &mut u32) -> Result<(), Error> {
        if token.as_ref().is_some_and(|token| !(64..=200).contains(&token.len()) || !token.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))) {
            return Err("Not a token".into());
        }
        {
            let mut safe = lock(&self.safe);
            let Some(device) = safe.devices.iter_mut().find(|device| Some(&device.relay) == relay) else { return Ok(()) };
            if device.push == token {
                return Ok(());
            }
            *changes += 1;
            if *changes > MAX_TOKENS {
                return Err("Too many tokens".into());
            }
            device.push = token.clone();
            // The same phone, added once more
            for other in safe.devices.iter_mut().filter(|other| Some(&other.relay) != relay && token.is_some() && other.push == token) {
                other.push = None;
            }
        }
        if self.save_waits.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let (saving, waits, safe, editor) = (self.saving.clone(), self.save_waits.clone(), self.safe.clone(), self.editor.clone());
        tokio::task::spawn_blocking(move || {
            let _saving = lock(&saving);
            waits.store(false, Ordering::SeqCst);
            let safe = lock(&safe).clone();
            // It works until the next start in any case, and the phone tells it again
            let _ = editor.save(&safe);
        });
        Ok(())
    }

    fn set_typing(&self, key: &str, allow: bool) {
        // It may have been removed meanwhile
        if let Some(device) = lock(&self.safe).devices.iter_mut().find(|device| device.noise == key) {
            device.may_type = allow;
        }
    }

    fn update(&self) {
        self.wake.notify_one();
        self.editor.changed();
    }

    fn set_connection(&self, connection: Connection) {
        *lock(&self.connection) = connection;
        lock(&self.online).clear();
        self.editor.changed();
    }

    /// Stay connected until the future is dropped.
    pub async fn run(&self) {
        self.on.store(true, Ordering::SeqCst);
        let _off = TurnOff(self.on.clone());
        let mut wait = WAIT;
        loop {
            self.set_connection(Connection::Connecting);
            let keys = lock(&self.safe).keys.clone();
            let result = match relay::connect_host(&self.relay, &keys).await {
                Ok(socket) => {
                    wait = WAIT;
                    self.set_connection(Connection::Online);
                    self.serve(socket).await
                }
                Err(error) => Err(error),
            };
            let denied = result.is_err_and(|error| error.downcast_ref() == Some(&Refusal::Denied));
            self.set_connection(if denied { Connection::Denied } else { Connection::Failed });
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(MAX_WAIT);
        }
    }

    async fn serve(&self, socket: relay::Socket) -> Result<(), Error> {
        // A phone that was asking left with the connection before
        lock(&self.pairing).take_if(|pairing| pairing.asking.is_some());
        let (mut sink, mut stream) = socket.split();
        let (out, mut queue) = mpsc::channel::<Message>(QUEUE);
        // On its own, so that a slow network only holds up what is sent
        let writer = async {
            while let Some(message) = queue.recv().await {
                sink.send(message).await?;
            }
            Ok::<_, Error>(())
        };
        let mut session = Session { host: self, out, peers: HashMap::new(), allowed: None };
        let reader = async {
            let mut flush = tokio::time::interval(FLUSH);
            let mut tick = tokio::time::interval(activity::TICK);
            let mut heard = Instant::now();
            session.update()?;
            loop {
                tokio::select! {
                    message = stream.next() => {
                        heard = Instant::now();
                        match message.ok_or("The relay closed the connection")?? {
                            Message::Text(text) => session.on_relay(serde_json::from_str(&text)?)?,
                            Message::Binary(message) => session.on_phone(&message)?,
                            Message::Close(_) => return Err("The relay closed the connection".into()),
                            _ => {}
                        }
                    }
                    _ = self.wake.notified() => session.update()?,
                    _ = flush.tick(), if !session.peers.is_empty() => session.flush()?,
                    _ = tick.tick() => {
                        if heard.elapsed() > SILENCE { return Err("The relay is silent".into()) }
                        session.tick()?;
                    }
                }
            }
        };
        tokio::select! {
            result = writer => result,
            result = reader => result,
        }
    }
}

enum Stage {
    /// Waits for the first message of a phone that was added.
    Known(Handshake),
    /// The phone is only proven to be there by the first message it encrypted.
    Unproven(Sealed),
    Live(Sealed),
    /// Two messages of a phone that is being added.
    New(Handshake),
    /// Knows the secret of the QR code, and has yet to tell its name.
    Nameless(Sealed, String),
    /// Waits for the answer of the user.
    Asking(Sealed, Device),
}

struct Peer {
    stage: Stage,
    since: Instant,
    heard: Instant,
    tokens: u32,
    /// What the relay recognizes the phone by, once it was added.
    relay: Option<String>,
    /// The code with which it is being added.
    turn: Option<u64>,
    watch: Option<Watch>,
    fit: Option<Fit>,
    /// The terminals it was told about, whether it may type, what was shown, and `Editor::restarts`.
    list: Option<(Vec<Terminal>, bool, Vec<Shown>, Option<bool>)>,
    /// The input it waits for.
    typing: Option<u64>,
    /// What has arrived of the picture for the input with this number.
    picture: (u64, Vec<u8>),
    /// Content of terminals, in bytes.
    sent: u64,
    received: u64,
    /// What has arrived of the text for the `File` with this number.
    text: (u64, Vec<u8>),
    file: Option<FileAnswer>,
    /// Like `sent` and `received`, for files.
    filed: u64,
    filed_received: u64,
}

/// The answer that a phone waits for.
struct FileAnswer {
    n: u64,
    /// Filled by the thread that finds it out.
    ready: Arc<Mutex<Option<Vec<u8>>>>,
    /// What is being sent, and how much of it was.
    body: Vec<u8>,
    at: usize,
}

/// The content of `FromPhone::Type`.
struct Request {
    run: String,
    sender: String,
    n: u64,
    terminal: u32,
    until: u64,
    input: Input,
    picture: Vec<u8>,
}

struct Session<'a> {
    host: &'a Host,
    out: mpsc::Sender<Message>,
    peers: HashMap<u32, Peer>,
    /// What the relay was told last.
    allowed: Option<(Vec<String>, Option<String>)>,
}

impl Session<'_> {
    fn send(&self, id: u32, message: Vec<u8>) -> Result<(), Error> {
        Ok(self.out.try_send(Message::binary([&id.to_be_bytes()[..], &message].concat()))?)
    }

    fn tell_relay(&self, message: &ToRelay) -> Result<(), Error> {
        Ok(self.out.try_send(Message::text(serde_json::to_string(message)?))?)
    }

    fn drop_peer(&mut self, id: u32) -> Result<(), Error> {
        self.forget(id);
        self.tell_relay(&ToRelay::Drop { id })
    }

    fn forget(&mut self, id: u32) {
        let Some(peer) = self.peers.remove(&id) else { return };
        if matches!(peer.stage, Stage::Asking(..)) {
            // Another phone may have taken its place, so the code must not work any more
            let mut pairing = lock(&self.host.pairing);
            if pairing.as_ref().map(|pairing| pairing.turn) == peer.turn {
                *pairing = None;
            }
            drop(pairing);
            self.host.wake.notify_one();
        }
        self.publish_online();
    }

    fn publish_online(&self) {
        *lock(&self.host.online) = self.peers.values().filter(|peer| matches!(peer.stage, Stage::Live(_))).filter_map(|peer| peer.relay.clone()).collect();
        self.host.editor.changed();
    }

    fn on_relay(&mut self, message: FromRelay) -> Result<(), Error> {
        match message {
            FromRelay::Open { id, key } => {
                if self.peers.len() >= MAX_PEERS {
                    return Err("Too many phones".into());
                }
                let safe = lock(&self.host.safe).clone();
                let private = safe.keys.noise_private()?;
                let handshake = match &key {
                    Some(key) => safe
                        .devices
                        .iter()
                        .find(|device| device.relay == *key)
                        .map(|device| Handshake::known(Role::Mac, &private, &keys::key(&device.noise)?).map(Stage::Known)),
                    None => lock(&self.host.pairing).as_ref().map(|pairing| Handshake::new_phone(Role::Mac, &private, &pairing.secret.psk()).map(Stage::New)),
                };
                let Some(stage) = handshake.transpose()? else { return self.tell_relay(&ToRelay::Drop { id }) };
                let turn = if key.is_none() { lock(&self.host.pairing).as_ref().map(|pairing| pairing.turn) } else { None };
                self.peers.insert(id, Peer { stage, since: Instant::now(), heard: Instant::now(), tokens: 0, relay: key, turn, watch: None, fit: None, list: None, typing: None, picture: Default::default(), sent: 0, received: 0, text: Default::default(), file: None, filed: 0, filed_received: 0 });
            }
            FromRelay::Close { id } => self.forget(id),
            _ => return Err("Unexpected message of the relay".into()),
        }
        Ok(())
    }

    fn on_phone(&mut self, message: &[u8]) -> Result<(), Error> {
        let (id, message) = message.split_first_chunk::<ID_BYTES>().ok_or("Unexpected message of the relay")?;
        let id = u32::from_be_bytes(*id);
        // It may have been dropped while this was on its way
        let Some(peer) = self.peers.remove(&id) else { return Ok(()) };
        let is_new = matches!(peer.stage, Stage::New(_) | Stage::Nameless(..));
        match self.advance(id, peer, message) {
            Ok(peer) => {
                let was_unproven = matches!(peer.stage, Stage::Live(_)) && peer.list.is_none();
                self.peers.insert(id, peer);
                if was_unproven {
                    self.drop_older(id)?;
                    self.publish_online();
                    self.send_list(id)?;
                }
                Ok(())
            }
            // Only this phone is given up, not the connection to the relay
            Err(_) => {
                if is_new {
                    self.count_failure();
                }
                self.publish_online();
                self.tell_relay(&ToRelay::Drop { id })
            }
        }
    }

    /// A phone has one connection. The relay is not relied on to close the ones
    /// before, over which it could pass on something it has held back.
    fn drop_older(&mut self, id: u32) -> Result<(), Error> {
        let Some(relay) = self.peers.get(&id).and_then(|peer| peer.relay.clone()) else { return Ok(()) };
        let older: Vec<u32> = self.peers.iter().filter(|(other, peer)| **other != id && peer.relay.as_ref() == Some(&relay)).map(|(other, _)| *other).collect();
        older.into_iter().try_for_each(|other| self.drop_peer(other))
    }

    fn count_failure(&mut self) {
        let mut pairing = lock(&self.host.pairing);
        if let Some(current) = pairing.as_mut() {
            current.failures += 1;
            if current.failures >= PAIRING_FAILURES {
                *pairing = None;
                drop(pairing);
                self.host.update();
            }
        }
    }

    /// What a message changes about a phone. After an error it is dropped.
    fn advance(&mut self, id: u32, mut peer: Peer, message: &[u8]) -> Result<Peer, Error> {
        peer.stage = match peer.stage {
            Stage::Known(mut handshake) => {
                handshake.read(message)?;
                self.send(id, handshake.write()?)?;
                Stage::Unproven(handshake.finish()?)
            }
            Stage::New(mut handshake) => {
                handshake.read(message)?;
                if handshake.is_done() {
                    let key = hex::encode(handshake.peer().ok_or("No key")?);
                    Stage::Nameless(handshake.finish()?, key)
                } else {
                    self.send(id, handshake.write()?)?;
                    Stage::New(handshake)
                }
            }
            Stage::Unproven(mut sealed) => match serde_json::from_slice(&sealed.open(message)?)? {
                FromPhone::Hello => Stage::Live(sealed),
                _ => return Err("Unexpected message".into()),
            },
            Stage::Nameless(mut sealed, noise) => {
                let FromPhone::Pair { name, relay_key } = serde_json::from_slice(&sealed.open(message)?)? else { return Err("Unexpected message".into()) };
                keys::key(&relay_key)?;
                let number = format!("{:04}", u32::from_be_bytes(keys::random()?) % 10_000);
                let device = Device { name: clean_name(&name), noise, relay: relay_key, added: 0, may_type: false, push: None };
                {
                    let mut pairing = lock(&self.host.pairing);
                    let pairing = pairing.as_mut().filter(|pairing| pairing.asking.is_none() && Some(pairing.turn) == peer.turn).ok_or("Nobody is being added")?;
                    pairing.asking = Some(Asking { name: device.name.clone(), number: number.clone() });
                    (pairing.failures, pairing.answer) = (0, None);
                }
                self.say(id, &mut sealed, FromMac::Check { number })?;
                self.host.wake.notify_one();
                Stage::Asking(sealed, device)
            }
            Stage::Asking(..) => return Err("Unexpected message".into()),
            Stage::Live(mut sealed) => {
                peer.heard = Instant::now();
                let message = sealed.open(message)?;
                if let Some((n, data)) = read_picture_part(&message) {
                    if !self.host.may_type(peer.relay.as_ref()) {
                        // Answered when the input itself arrives
                        return Ok(Peer { stage: Stage::Live(sealed), ..peer });
                    }
                    if peer.picture.0 != n {
                        peer.picture = (n, Vec::new());
                    }
                    if peer.picture.1.len() + data.len() > MAX_PICTURE {
                        return Err("The picture is too large".into());
                    }
                    peer.picture.1.extend(data);
                    return Ok(Peer { stage: Stage::Live(sealed), ..peer });
                }
                if let Some((n, data)) = read_text_part(&message) {
                    // Without the permission it is answered when the `File` itself arrives
                    if self.host.may_type(peer.relay.as_ref()) {
                        if peer.text.0 != n {
                            peer.text = (n, Vec::new());
                        }
                        if peer.text.1.len() + data.len() > MAX_SAVED {
                            return Err("The text is too large".into());
                        }
                        peer.text.1.extend(data);
                    }
                    return Ok(Peer { stage: Stage::Live(sealed), ..peer });
                }
                match serde_json::from_slice(&message)? {
                    FromPhone::Watch { id: terminal } => {
                        peer.fit = None;
                        peer.watch = self.host.terminals.watch(terminal);
                        if peer.watch.is_none() {
                            self.say(id, &mut sealed, FromMac::Gone { id: terminal })?;
                        }
                    }
                    FromPhone::Unwatch => (peer.watch, peer.fit) = (None, None),
                    FromPhone::Fit { id: terminal, cols, rows } => {
                        // It changes what the user of the Mac sees, so looking is not enough
                        if self.host.may_type(peer.relay.as_ref()) && peer.watch.as_ref().is_some_and(|watch| watch.id == terminal) {
                            let size = (cols.clamp(20, 300), rows.clamp(10, 200));
                            peer.fit = Some(Fit::new(&self.host.fits, &self.host.editor, terminal, size));
                        }
                    }
                    FromPhone::Unfit => peer.fit = None,
                    FromPhone::Scroll { id: terminal, notches } => {
                        // The program gets it as input. Not while text is being typed, which it could disturb
                        if self.host.may_type(peer.relay.as_ref())
                            && peer.watch.as_ref().is_some_and(|watch| watch.id == terminal)
                            && let Ok(_typing) = self.host.typing.try_lock()
                            && let Some(wheel) = self.host.terminals.wheel(terminal, notches)
                        {
                            // A program that does not read does not scroll either
                            let _ = self.host.editor.write(terminal, &wheel);
                        }
                    }
                    FromPhone::Notify { token } => self.host.set_push(peer.relay.as_ref(), token, &mut peer.tokens)?,
                    FromPhone::Type { run, sender, n, id: terminal, until, input } => {
                        let (of, picture) = std::mem::take(&mut peer.picture);
                        let picture = if of == n { picture } else { Vec::new() };
                        let request = Request { run, sender, n, terminal, until, input, picture };
                        self.start_typing(peer.relay.as_ref(), peer.watch.as_ref(), peer.sent, request)?;
                        peer.typing = Some(n);
                    }
                    FromPhone::File { n, root, ask } => {
                        let (of, text) = std::mem::take(&mut peer.text);
                        let text = if of == n { text } else { Vec::new() };
                        peer.file = Some(self.start_file(peer.relay.as_ref(), n, root, ask, text)?);
                    }
                    FromPhone::Restart { run } => {
                        // It ends what runs in the terminals, so looking is not enough
                        let may = self.host.may_type(peer.relay.as_ref()) && run == self.host.run;
                        let begun = may && self.host.editor.restart();
                        self.say(id, &mut sealed, FromMac::Restarting { begun })?;
                    }
                    FromPhone::Make { run, kind, text } => {
                        let fits = !text.trim().is_empty() && text.len() <= MAX_WISH && !text.contains('\0');
                        let begun = fits && self.host.may_type(peer.relay.as_ref()) && run == self.host.run && self.host.editor.make(kind, &text);
                        self.say(id, &mut sealed, FromMac::Making { begun })?;
                    }
                    FromPhone::Ping { at, received, filed } => {
                        if received > peer.sent || filed > peer.filed {
                            return Err("Received more than was sent".into());
                        }
                        (peer.received, peer.filed_received) = (received, filed);
                        self.say(id, &mut sealed, FromMac::Pong { at, now: now() })?;
                    }
                    FromPhone::Hello | FromPhone::Pair { .. } => return Err("Unexpected message".into()),
                }
                Stage::Live(sealed)
            }
        };
        Ok(peer)
    }

    /// Whether this phone may type, also when asked later.
    fn may(&self, relay: String) -> impl Fn() -> bool + Send + 'static {
        let (safe, on) = (self.host.safe.clone(), self.host.on.clone());
        move || on.load(Ordering::SeqCst) && lock(&safe).devices.iter().any(|device| device.relay == relay && device.may_type)
    }

    /// Not here, because it waits for the disk.
    fn start_file(&self, relay: Option<&String>, n: u64, root: Option<String>, ask: Ask, text: Vec<u8>) -> Result<FileAnswer, Error> {
        let may = self.may(relay.ok_or("Not added")?.clone());
        let ready = Arc::new(Mutex::new(None));
        let answer = FileAnswer { n, ready: ready.clone(), body: Vec::new(), at: 0 };
        let Ok(permit) = self.host.files.clone().try_acquire_owned() else {
            *lock(&ready) = Some(pack_answer(&Answer::Failed { why: Why::Busy }, &[]));
            return Ok(answer);
        };
        let editor = self.host.editor.clone();
        // The numbers of an editor that was started again mean other terminals
        let place = match &ask {
            Ask::Note { run, id } if *run == self.host.run => self.host.terminals.list().into_iter().find(|terminal| terminal.id == *id).and_then(|terminal| terminal.place),
            _ => None,
        };
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let is_save = matches!(ask, Ask::Save { .. });
            // The other one is with the phone, until it asks for something else or leaves
            let go_on = || if is_save { may() } else { Arc::strong_count(&ready) > 1 };
            let (answer, content) = match ask {
                // Whoever may not type into a terminal cannot change files there either
                Ask::Save { .. } if !go_on() => (Answer::Failed { why: Why::Refused }, Vec::new()),
                Ask::Save { size, .. } if size != text.len() => (Answer::Failed { why: Why::Failed }, Vec::new()),
                Ask::Note { .. } => place.map_or((Answer::Failed { why: Why::Missing }, Vec::new()), |place| editor.note(&place)),
                _ => editor.file(root.as_deref(), &ask, &text, &go_on),
            };
            *lock(&ready) = Some(pack_answer(&answer, &content));
        });
        Ok(answer)
    }

    /// Begins with the input, unless it was already begun over an earlier connection.
    fn start_typing(&self, relay: Option<&String>, watch: Option<&Watch>, sent: u64, request: Request) -> Result<(), Error> {
        let relay = relay.ok_or("Not added")?.clone();
        let Request { run, sender, n, terminal, until, mut input, picture } = request;
        let until = SystemTime::UNIX_EPOCH + Duration::from_millis(until);
        let mut typed = lock(&self.host.typed);
        if let Some(last) = typed.get(&relay).filter(|last| last.sender == sender) {
            if n == last.n {
                return Ok(());
            }
            // The phone waits for the answer to one before it sends the next
            if n < last.n || last.outcome.is_none() {
                return Err("Unexpected input".into());
            }
        }
        let may = self.may(relay.clone());
        let watch = watch.filter(|watch| watch.id == terminal);
        // What the phone has seen is still all there is. Checked again before it is written
        let seen = *input.seen_mut();
        let answers = watch.filter(|_| seen == Some(sent)).and_then(Watch::current);
        let refusal = match watch {
            _ if !may() => Some(Outcome::Refused),
            // The numbers of an editor that was started again mean other terminals
            _ if run != self.host.run => Some(Outcome::Closed),
            None => Some(Outcome::Changed),
            // The phone has given up on it, and its user may not expect it any more
            _ if SystemTime::now() > until => Some(Outcome::Late),
            _ => None,
        };
        typed.insert(relay.clone(), Typed { sender: sender.clone(), n, outcome: refusal });
        if refusal.is_some() {
            return Ok(());
        }
        let (editor, terminals) = (self.host.editor.clone(), self.host.terminals.clone());
        let (typing, results) = (self.host.typing.clone(), self.host.typed.clone());
        // Not here, because it waits for the program in the terminal
        tokio::task::spawn_blocking(move || {
            let outcome = {
                let _typing = lock(&typing);
                editor.typed(terminal);
                let typist = Typist { terminals: &terminals, write: &|id, bytes| editor.write(id, bytes), may: &may, answers };
                match input {
                    Input::Picture { size, .. } if size != picture.len() => Outcome::Unsuitable,
                    Input::Picture { .. } => editor.keep_picture(&picture).map_or(Outcome::Unsuitable, |path| typist.place(terminal, &path, until)),
                    _ => typist.perform(terminal, &input, until),
                }
            };
            if let Some(typed) = lock(&results).get_mut(&relay).filter(|typed| typed.sender == sender && typed.n == n) {
                typed.outcome = Some(outcome);
            }
        });
        Ok(())
    }

    fn say(&self, id: u32, sealed: &mut Sealed, message: FromMac) -> Result<(), Error> {
        self.send(id, sealed.seal(&MacMessage::Control(message).encode()?)?)
    }

    fn send_list(&mut self, id: u32) -> Result<(), Error> {
        let mut terminals = self.host.terminals.list();
        // The list is sent again whenever it changes, so not by the second
        for terminal in &mut terminals {
            terminal.updated = self.host.editor.updated(terminal.id) / 60_000 * 60_000;
            terminal.note = terminal.place.as_ref().is_some_and(|place| self.host.editor.has_note(place));
        }
        let Some(mut peer) = self.peers.remove(&id) else { return Ok(()) };
        let may_type = self.host.may_type(peer.relay.as_ref());
        let list = Some((terminals, may_type, self.host.editor.shown(), self.host.editor.restarts()));
        if let Stage::Live(sealed) = &mut peer.stage
            && peer.list != list
        {
            let (terminals, _, shown, restarts) = list.clone().unwrap_or_default();
            self.say(id, sealed, FromMac::List { run: self.host.run.clone(), terminals, may_type, scrolls: true, erases: true, pictures: true, files: true, shown, restarts: restarts.is_some(), newer: restarts == Some(true), makes: true })?;
            peer.list = list;
        }
        self.peers.insert(id, peer);
        Ok(())
    }

    fn tick(&mut self) -> Result<(), Error> {
        if lock(&self.host.pairing).as_ref().is_some_and(|pairing| pairing.until < Instant::now()) {
            self.host.cancel_pairing();
        }
        let alerts = self.host.terminals.tick(Instant::now(), |id| self.host.editor.foreground(id), |id| self.host.editor.asked(id));
        self.notify(&alerts)?;
        for id in self.peers.keys().copied().collect::<Vec<_>>() {
            let peer = &self.peers[&id];
            match peer.stage {
                Stage::Live(_) if peer.heard.elapsed() > GONE => self.drop_peer(id)?,
                Stage::Live(_) => {
                    if peer.fit.is_some() && peer.heard.elapsed() > AWAY && let Some(peer) = self.peers.get_mut(&id) {
                        peer.fit = None;
                    }
                    self.send_list(id)?;
                }
                Stage::Asking(..) => {}
                _ if peer.since.elapsed() > HANDSHAKE => self.drop_peer(id)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Tells the phones that do not show the app. Several at once would only say the same.
    fn notify(&self, alerts: &[Alert]) -> Result<(), Error> {
        let Some(alert) = [Alert::Waiting, Alert::Stopped, Alert::Done].into_iter().find(|alert| alerts.contains(alert)) else { return Ok(()) };
        let present = |relay: &String| self.peers.values().any(|peer| peer.relay.as_ref() == Some(relay) && peer.heard.elapsed() < PRESENT);
        let devices = lock(&self.host.safe).devices.clone();
        for device in devices.into_iter().filter(|device| !present(&device.relay)) {
            if let Some(token) = device.push {
                self.tell_relay(&ToRelay::Push { token, alert })?;
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        for id in self.peers.keys().copied().collect::<Vec<_>>() {
            // Leaves space for the answers to the phones
            if self.out.capacity() < QUEUE / 2 {
                break;
            }
            let Some(mut peer) = self.peers.remove(&id) else { continue };
            self.answer_typing(id, &mut peer)?;
            self.flush_peer(id, &mut peer)?;
            self.flush_file(id, &mut peer)?;
            self.peers.insert(id, peer);
        }
        Ok(())
    }

    fn answer_typing(&self, id: u32, peer: &mut Peer) -> Result<(), Error> {
        let (Stage::Live(sealed), Some(n), Some(relay)) = (&mut peer.stage, peer.typing, &peer.relay) else { return Ok(()) };
        let outcome = lock(&self.host.typed).get(relay).filter(|typed| typed.n == n).and_then(|typed| typed.outcome);
        if let Some(outcome) = outcome {
            peer.typing = None;
            self.say(id, sealed, FromMac::Typed { n, outcome })?;
        }
        Ok(())
    }

    fn flush_peer(&self, id: u32, peer: &mut Peer) -> Result<(), Error> {
        let (Stage::Live(sealed), Some(watch)) = (&mut peer.stage, &peer.watch) else { return Ok(()) };
        if peer.sent - peer.received > WINDOW {
            return Ok(());
        }
        let terminal = watch.id;
        match watch.next() {
            Next::Nothing => {}
            Next::Closed => {
                (peer.watch, peer.fit) = (None, None);
                self.say(id, sealed, FromMac::Gone { id: terminal })?;
            }
            Next::Screen { cols, rows, data } => {
                peer.sent += data.len() as u64;
                let mut chunks = data.chunks(CHUNK).peekable();
                while let Some(data) = chunks.next() {
                    let last = chunks.peek().is_none();
                    self.send(id, sealed.seal(&MacMessage::Screen { id: terminal, last, cols, rows, data }.encode()?)?)?;
                }
            }
            Next::Output(data) => {
                peer.sent += data.len() as u64;
                for data in data.chunks(CHUNK) {
                    self.send(id, sealed.seal(&MacMessage::Output { id: terminal, data }.encode()?)?)?;
                }
            }
        }
        Ok(())
    }

    fn flush_file(&self, id: u32, peer: &mut Peer) -> Result<(), Error> {
        let (Stage::Live(sealed), Some(file)) = (&mut peer.stage, &mut peer.file) else { return Ok(()) };
        if file.body.is_empty() {
            let Some(body) = lock(&file.ready).take() else { return Ok(()) };
            file.body = body;
        }
        while peer.filed - peer.filed_received <= FILE_WINDOW && self.out.capacity() >= QUEUE / 2 {
            let rest = &file.body[file.at..];
            let data = &rest[..rest.len().min(FILE_CHUNK)];
            let last = data.len() == rest.len();
            self.send(id, sealed.seal(&MacMessage::File { n: file.n, last, data }.encode()?)?)?;
            file.at += data.len();
            peer.filed += data.len() as u64;
            if last {
                peer.file = None;
                break;
            }
        }
        Ok(())
    }

    /// Something was changed on the Mac.
    fn update(&mut self) -> Result<(), Error> {
        self.settle_pairing()?;
        let devices = lock(&self.host.safe).devices.clone();
        let turn = lock(&self.host.pairing).as_ref().map(|pairing| pairing.turn);
        for id in self.peers.keys().copied().collect::<Vec<_>>() {
            let peer = &self.peers[&id];
            let stays = match &peer.relay {
                Some(key) => devices.iter().any(|device| device.relay == *key),
                None => turn.is_some() && peer.turn == turn,
            };
            if !stays {
                self.drop_peer(id)?;
            } else if peer.fit.is_some() && !self.host.may_type(peer.relay.as_ref()) && let Some(peer) = self.peers.get_mut(&id) {
                peer.fit = None;
            }
        }
        let ticket = lock(&self.host.pairing).as_ref().map(|pairing| pairing.secret.ticket());
        let allowed = (devices.into_iter().map(|device| device.relay).collect::<Vec<_>>(), ticket);
        if self.allowed.as_ref() != Some(&allowed) {
            self.tell_relay(&ToRelay::Allow { phones: allowed.0.clone(), ticket: allowed.1.clone() })?;
            self.allowed = Some(allowed);
        }
        self.host.editor.changed();
        Ok(())
    }

    fn settle_pairing(&mut self) -> Result<(), Error> {
        let Some(allow) = lock(&self.host.pairing).as_mut().and_then(|pairing| pairing.answer.take()) else { return Ok(()) };
        let asking = self.peers.iter().find(|(_, peer)| matches!(peer.stage, Stage::Asking(..))).map(|(id, _)| *id);
        let Some(id) = asking else { return Ok(()) };
        // The code has done its work either way
        *lock(&self.host.pairing) = None;
        let Some(Peer { stage: Stage::Asking(mut sealed, mut device), .. }) = self.peers.remove(&id) else { return Ok(()) };
        if allow {
            device.added = now();
            let _saving = lock(&self.host.saving);
            let mut safe = lock(&self.host.safe);
            let mut changed = safe.clone();
            changed.devices.retain(|other| other.noise != device.noise && other.relay != device.relay);
            if changed.devices.len() < MAX_DEVICES {
                let key = device.noise.clone();
                changed.devices.push(device);
                // It may have been removed before. Without the second part it would be gone after the next start
                if self.host.editor.save(&changed).and_then(|()| self.host.editor.readmit(&key)).is_ok() {
                    lock(&self.host.unsaved).retain(|other| other.noise != key);
                    *safe = changed;
                    drop(safe);
                    self.say(id, &mut sealed, FromMac::Paired { mac: self.host.name.clone() })?;
                    // The phone leaves by itself and comes back as a known one
                    return Ok(());
                }
            }
        }
        self.tell_relay(&ToRelay::Drop { id })
    }
}

#[cfg(test)]
mod tests {
    use super::clean_name;

    #[test]
    fn names_cannot_pretend_to_be_something_else() {
        assert_eq!(clean_name("Taka’s iPhone (SE)"), "Taka’s iPhone (SE)");
        assert_eq!(clean_name("a\n\u{202e}b<c>"), "abc");
        assert_eq!(clean_name("\n"), "iPhone");
        assert_eq!(clean_name(&"x".repeat(100)).len(), 40);
    }
}
