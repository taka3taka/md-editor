//! Follows the terminals of the editor, so that a phone can look at one at any
//! time. Nothing here waits for a phone: the terminals must not be held up.

use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use vt100::{MouseProtocolEncoding, MouseProtocolMode};

use crate::activity::{Meter, busy_from_title, name_from_title};
use crate::boundary::Boundary;
use crate::proto::{Place, Terminal};
use crate::relay::Alert;

/// What a phone has not been sent yet. More than this is given up for a new picture of the screen.
const MAX_PENDING: usize = 1_000_000;
/// For how long the same screen is not answered again. A slow program would
/// take the second answer for the question it asks next.
const ANSWERED: Duration = Duration::from_secs(3);

/// A phone cannot ask for more at once.
const MAX_NOTCHES: u8 = 60;

/// Work shorter than this is not worth a notification.
const LONG_WORK: Duration = Duration::from_secs(60);
/// Somebody who is there has answered by then.
const PATIENCE: Duration = Duration::from_secs(4);
/// A question stands still. While something is still drawn it is waited a little longer.
const STILL: Duration = Duration::from_millis(1500);
const GIVE_UP: Duration = Duration::from_secs(15);

/// What the editor knows about a terminal.
#[derive(Clone, Default, PartialEq)]
pub struct Label {
    /// `claude`, `codex`, `gemini` or `shell`.
    pub kind: String,
    pub name: String,
    pub project: String,
    pub folder: String,
    pub place: Place,
}

#[derive(Default)]
struct Title(String);

impl vt100::Callbacks for Title {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.0 = String::from_utf8_lossy(title).chars().filter(|c| !c.is_control()).take(200).collect();
    }
}

struct Tap {
    /// Gone after it failed, which must not take the terminal with it.
    parser: Option<vt100::Parser<Title>>,
    boundary: Boundary,
    label: Label,
    meter: Meter,
    busy: bool,
    /// Counts what could have changed the screen.
    version: u64,
    /// The version a phone answered to last, and when.
    answered: Option<(u64, Instant)>,
    busy_since: Option<Instant>,
    last_output: Option<Instant>,
    /// Something to tell, unless somebody types in the meantime.
    alert: Option<(Alert, Instant)>,
    viewers: Vec<Weak<Mutex<Pending>>>,
}

#[derive(Default)]
struct Pending {
    output: Vec<u8>,
    /// Starts over with a picture of the screen.
    fresh: bool,
    closed: bool,
}

/// What a phone has to be told next.
#[derive(Debug, PartialEq)]
pub enum Next {
    Nothing,
    Screen { cols: u16, rows: u16, data: Vec<u8> },
    Output(Vec<u8>),
    Closed,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn at_least_one(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap_or(NonZeroU16::MIN)
}

impl Tap {
    fn with_parser<T>(&mut self, f: impl FnOnce(&mut vt100::Parser<Title>) -> T) -> Option<T> {
        let parser = self.parser.as_mut()?;
        let result = catch_unwind(AssertUnwindSafe(|| f(parser))).ok();
        if result.is_none() {
            self.parser = None;
        }
        result
    }

    fn alert(&mut self, now: Instant, asked: bool) -> Option<Alert> {
        match (self.busy, self.busy_since) {
            (true, None) => self.busy_since = Some(now),
            (false, Some(since)) => {
                self.busy_since = None;
                if now.duration_since(since) >= LONG_WORK && self.alert.is_none() {
                    let tells = matches!(self.label.kind.as_str(), "claude" | "shell");
                    self.alert = Some((if tells { Alert::Done } else { Alert::Stopped }, now));
                }
            }
            _ => {}
        }
        if asked {
            self.alert = Some((Alert::Waiting, now));
        }
        let (alert, since) = self.alert?;
        let age = now.duration_since(since);
        let went_on = alert != Alert::Waiting && self.busy;
        if went_on || age > GIVE_UP || self.meter.last_input().is_some_and(|at| at > since) {
            self.alert = None;
            return None;
        }
        let is_still = self.last_output.is_none_or(|at| now.saturating_duration_since(at) >= STILL);
        if age < PATIENCE || (alert == Alert::Waiting && !is_still) {
            return None;
        }
        self.alert = None;
        Some(alert)
    }

    fn each_viewer(&mut self, f: impl Fn(&mut Pending)) {
        self.viewers.retain(|viewer| viewer.upgrade().map(|pending| f(&mut lock(&pending))).is_some());
    }
}

/// The open terminals, by the number the editor gave them.
#[derive(Default)]
pub struct Terminals(Mutex<BTreeMap<u32, Arc<Mutex<Tap>>>>);

impl Terminals {
    fn get(&self, id: u32) -> Option<Arc<Mutex<Tap>>> {
        lock(&self.0).get(&id).cloned()
    }

    pub fn open(&self, id: u32, cols: u16, rows: u16, label: Label) {
        let parser = vt100::Parser::new_with_callbacks(at_least_one(rows), at_least_one(cols), 0, Title::default());
        let tap = Tap { parser: Some(parser), boundary: Boundary::default(), label, meter: Meter::default(), busy: false, version: 0, answered: None, busy_since: None, last_output: None, alert: None, viewers: Vec::new() };
        lock(&self.0).insert(id, Arc::new(Mutex::new(tap)));
    }

    pub fn close(&self, id: u32) {
        let Some(tap) = lock(&self.0).remove(&id) else { return };
        lock(&tap).each_viewer(|pending| pending.closed = true);
    }

    pub fn output(&self, id: u32, data: &[u8]) {
        let Some(tap) = self.get(id) else { return };
        let mut tap = lock(&tap);
        tap.with_parser(|parser| parser.process(data));
        tap.version += 1;
        tap.boundary.feed(data);
        tap.meter.on_output();
        tap.last_output = Some(Instant::now());
        tap.each_viewer(|pending| {
            if pending.fresh {
                return;
            }
            if pending.output.len() + data.len() > MAX_PENDING {
                pending.output = Vec::new();
                pending.fresh = true;
            } else {
                pending.output.extend(data);
            }
        });
    }

    pub fn input(&self, id: u32) {
        if let Some(tap) = self.get(id) {
            lock(&tap).meter.on_input(Instant::now());
        }
    }

    pub fn resize(&self, id: u32, cols: u16, rows: u16) {
        let Some(tap) = self.get(id) else { return };
        let mut tap = lock(&tap);
        // Still the same question
        let version = tap.version;
        if let Some((answered, _)) = &mut tap.answered && *answered == version {
            *answered += 1;
        }
        tap.version += 1;
        tap.meter.on_input(Instant::now());
        tap.with_parser(|parser| parser.set_size(at_least_one(rows), at_least_one(cols)));
        tap.each_viewer(|pending| {
            pending.output.clear();
            pending.fresh = true;
        });
    }

    /// The name and project can be changed while the terminal is open.
    pub fn rename(&self, id: u32, name: String, project: String, place: Place) {
        if let Some(tap) = self.get(id) {
            let label = &mut lock(&tap).label;
            (label.name, label.project, label.place) = (name, project, place.shortened());
        }
    }

    /// To be called once per `activity::TICK`. `foreground` tells what has the keyboard of a shell,
    /// `asked` whether an agent has asked something since the last time. Returns what to notify of.
    pub fn tick(&self, now: Instant, foreground: impl Fn(u32) -> &'static str, asked: impl Fn(u32) -> bool) -> Vec<Alert> {
        let taps: Vec<_> = lock(&self.0).iter().map(|(id, tap)| (*id, tap.clone())).collect();
        let mut alerts = Vec::new();
        for (id, tap) in taps {
            let is_shell = lock(&tap).label.kind == "shell";
            // Asked without the lock, because the editor holds its own while it calls us
            let foreground = if is_shell { foreground(id) } else { "interactive" };
            let asked = asked(id);
            let mut tap = lock(&tap);
            let working = tap.meter.tick(now);
            let title = tap.parser.as_ref().and_then(|parser| busy_from_title(&parser.callbacks().0));
            tap.busy = foreground == "command" || (foreground == "interactive" && title.unwrap_or(working));
            alerts.extend(tap.alert(now, asked));
        }
        alerts
    }

    pub fn list(&self) -> Vec<Terminal> {
        let taps: Vec<_> = lock(&self.0).iter().map(|(id, tap)| (*id, tap.clone())).collect();
        taps.into_iter()
            .map(|(id, tap)| {
                let tap = lock(&tap);
                let Label { kind, name, project, folder, place } = tap.label.clone();
                let title = tap.parser.as_ref().map_or("", |parser| name_from_title(&parser.callbacks().0));
                let title = if !name.is_empty() || kind == "shell" { name } else { title.to_string() };
                Terminal { id, kind, title, folder, project, busy: tap.busy, updated: 0, place: Some(place), note: false }
            })
            .collect()
    }

    /// What is on the screen now, for typing.
    pub fn look(&self, id: u32) -> Option<Look> {
        let tap = self.get(id)?;
        let mut tap = lock(&tap);
        let version = tap.version;
        tap.with_parser(|parser| {
            let screen = parser.screen();
            let size = screen.size();
            Look { version, size: (size.1.get(), size.0.get()), text: screen.contents(), bracketed_paste: screen.bracketed_paste(), application_cursor: screen.application_cursor() }
        })
    }

    /// What a terminal writes when the wheel is turned over the middle of it. Nothing
    /// for a program that does not follow the mouse.
    pub fn wheel(&self, id: u32, notches: i8) -> Option<Vec<u8>> {
        let tap = self.get(id)?;
        let mut tap = lock(&tap);
        tap.with_parser(|parser| {
            let screen = parser.screen();
            // `Press` is the oldest one, which does not know the wheel
            if matches!(screen.mouse_protocol_mode(), MouseProtocolMode::None | MouseProtocolMode::Press) || screen.mouse_protocol_encoding() != MouseProtocolEncoding::Sgr {
                return None;
            }
            let (rows, cols) = screen.size();
            let button = if notches > 0 { 64 } else { 65 };
            let notch = format!("\x1b[<{button};{};{}M", cols.get().div_ceil(2), rows.get().div_ceil(2));
            Some(notch.repeat(notches.unsigned_abs().min(MAX_NOTCHES).into()).into_bytes())
        })?
    }

    /// Notes that this version of the screen gets an answer. False when it had one just before.
    pub fn answer(&self, id: u32, version: u64) -> bool {
        let Some(tap) = self.get(id) else { return false };
        let mut tap = lock(&tap);
        if tap.answered.is_some_and(|(answered, at)| answered == version && at.elapsed() < ANSWERED) {
            return false;
        }
        tap.answered = Some((version, Instant::now()));
        true
    }

    /// Look at a terminal until the result is dropped.
    pub fn watch(&self, id: u32) -> Option<Watch> {
        let tap = self.get(id)?;
        let pending = Arc::new(Mutex::new(Pending { fresh: true, ..Default::default() }));
        lock(&tap).viewers.push(Arc::downgrade(&pending));
        Some(Watch { id, tap, pending })
    }
}

pub struct Look {
    pub version: u64,
    pub size: (u16, u16),
    pub text: String,
    pub bracketed_paste: bool,
    pub application_cursor: bool,
}

pub struct Watch {
    pub id: u32,
    tap: Arc<Mutex<Tap>>,
    pending: Arc<Mutex<Pending>>,
}

impl Watch {
    /// The version of the screen, when everything was taken for the phone.
    pub fn current(&self) -> Option<u64> {
        let tap = lock(&self.tap);
        let pending = lock(&self.pending);
        (!pending.fresh && !pending.closed && pending.output.is_empty()).then_some(tap.version)
    }

    /// Takes what there is to be sent.
    pub fn next(&self) -> Next {
        // Always the terminal before the viewer, as in `output`
        let mut tap = lock(&self.tap);
        let mut pending = lock(&self.pending);
        if pending.closed {
            return Next::Closed;
        }
        if !pending.fresh {
            return match std::mem::take(&mut pending.output) {
                output if output.is_empty() => Next::Nothing,
                output => Next::Output(output),
            };
        }
        if !tap.boundary.is_clear() {
            return Next::Nothing;
        }
        let picture = tap.with_parser(|parser| {
            let screen = parser.screen();
            let (rows, cols) = screen.size();
            let other = if screen.alternate_screen() { "\x1b[?1049h" } else { "" };
            Next::Screen { cols: cols.get(), rows: rows.get(), data: [other, &screen.state_formatted()].concat().into_bytes() }
        });
        // Without a picture there is nothing the output could be added to
        let Some(picture) = picture else { return Next::Closed };
        pending.fresh = false;
        picture
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_the_wheel_only_for_programs_that_follow_the_mouse() {
        let terminals = Terminals::default();
        terminals.open(1, 41, 10, Label::default());
        assert_eq!(terminals.wheel(1, 1), None);
        terminals.output(1, b"\x1b[?1000h");
        assert_eq!(terminals.wheel(1, 1), None);
        terminals.output(1, b"\x1b[?1006h");
        assert_eq!(terminals.wheel(1, 2).unwrap(), b"\x1b[<64;21;5M\x1b[<64;21;5M");
        assert_eq!(terminals.wheel(1, -1).unwrap(), b"\x1b[<65;21;5M");
        assert_eq!(terminals.wheel(1, i8::MIN).unwrap().len(), 60 * 11);
        assert_eq!(terminals.wheel(2, 1), None);
    }

    fn terminals() -> Terminals {
        let terminals = Terminals::default();
        terminals.open(1, 20, 5, Label { kind: "claude".into(), folder: "work".into(), ..Default::default() });
        terminals
    }

    fn text(data: &[u8], cols: u16, rows: u16) -> String {
        let mut parser = vt100::Parser::new(at_least_one(rows), at_least_one(cols), 0);
        parser.process(data);
        parser.screen().contents()
    }

    #[test]
    fn starts_with_the_screen_and_goes_on_with_the_output() {
        let terminals = terminals();
        terminals.output(1, "こんにちは\r\n".as_bytes());
        let watch = terminals.watch(1).unwrap();
        let Next::Screen { cols: 20, rows: 5, data } = watch.next() else { panic!() };
        assert_eq!(text(&data, 20, 5), "こんにちは");
        assert_eq!(watch.next(), Next::Nothing);
        terminals.output(1, b"abc");
        terminals.output(1, b"def");
        assert_eq!(watch.next(), Next::Output(b"abcdef".to_vec()));
        terminals.close(1);
        assert_eq!(watch.next(), Next::Closed);
        assert!(terminals.watch(1).is_none());
    }

    #[test]
    fn waits_for_the_end_of_a_sequence() {
        let terminals = terminals();
        terminals.output(1, b"a\x1b[3");
        let watch = terminals.watch(1).unwrap();
        assert_eq!(watch.next(), Next::Nothing);
        terminals.output(1, b"1mb");
        let Next::Screen { data, .. } = watch.next() else { panic!() };
        assert_eq!(text(&data, 20, 5), "ab");
        assert_eq!(watch.next(), Next::Nothing);
    }

    #[test]
    fn starts_over_after_a_resize_and_when_too_much_is_waiting() {
        let terminals = terminals();
        let watch = terminals.watch(1).unwrap();
        watch.next();
        terminals.output(1, b"abc");
        terminals.resize(1, 30, 6);
        assert!(matches!(watch.next(), Next::Screen { cols: 30, rows: 6, .. }));
        for _ in 0..200 {
            terminals.output(1, &[b'x'; 8192]);
        }
        assert!(lock(&watch.pending).output.len() <= MAX_PENDING);
        assert!(matches!(watch.next(), Next::Screen { .. }));
    }

    #[test]
    fn forgets_phones_that_left() {
        let terminals = terminals();
        drop(terminals.watch(1));
        terminals.output(1, b"a");
        assert!(lock(&terminals.get(1).unwrap()).viewers.is_empty());
    }

    #[test]
    fn notifies_of_questions_and_of_the_end_of_long_work() {
        let terminals = terminals();
        let start = Instant::now();
        // The clock of the outputs is the real one, so all of this lies after them
        let tick = |seconds: f32, asked: bool| terminals.tick(start + Duration::from_secs_f32(seconds), |_| "shell", |_| asked);
        let title = |busy: bool| terminals.output(1, if busy { "\x1b]0;◐ a\x07" } else { "\x1b]0;✳ a\x07" }.as_bytes());
        title(true);
        assert!(tick(2.0, false).is_empty());
        title(false);
        assert!(tick(30.0, false).is_empty() && tick(40.0, false).is_empty(), "short work");
        title(true);
        tick(50.0, false);
        title(false);
        assert!(tick(111.0, false).is_empty());
        assert_eq!(tick(115.5, false), [Alert::Done]);
        assert!(tick(120.0, false).is_empty(), "only once");
        assert!(tick(200.0, true).is_empty());
        assert_eq!(tick(204.5, false), [Alert::Waiting]);
        // Went on by itself
        title(true);
        tick(300.0, false);
        title(false);
        tick(400.0, false);
        title(true);
        assert!(tick(402.0, false).is_empty() && tick(405.0, false).is_empty());
    }

    #[test]
    fn does_not_notify_of_what_was_answered() {
        let terminals = terminals();
        let now = Instant::now();
        terminals.tick(now, |_| "shell", |_| true);
        terminals.input(1);
        assert!(terminals.tick(now + Duration::from_secs(5), |_| "shell", |_| false).is_empty());
    }

    #[test]
    fn lists_the_name_or_else_the_title() {
        let terminals = terminals();
        terminals.open(2, 20, 5, Label { kind: "shell".into(), ..Default::default() });
        terminals.output(1, "\x1b]0;◐ 題名\x07".as_bytes());
        terminals.output(2, b"\x1b]0;user@mac\x07");
        terminals.tick(Instant::now(), |_| "command", |_| false);
        let titles = |list: Vec<Terminal>| list.into_iter().map(|t| (t.title, t.busy)).collect::<Vec<_>>();
        assert_eq!(titles(terminals.list()), [("題名".into(), true), (String::new(), true)]);
        terminals.rename(1, "名前".into(), "案件".into(), Place { cwd: "/a/work".into(), ..Default::default() });
        terminals.output(1, "\x1b]2;✳ 題名\x07".as_bytes());
        terminals.tick(Instant::now(), |_| "shell", |_| false);
        assert_eq!(titles(terminals.list()), [("名前".into(), false), (String::new(), false)]);
    }
}
