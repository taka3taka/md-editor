use std::time::{Duration, SystemTime};

use super::{Input, Key, Outcome};
use crate::Error;
use crate::tap::{Look, Terminals};

/// Bytes of text at once.
pub const MAX_TEXT: usize = 8 * 1024;
/// The same for programs without a paste mode. macOS keeps no more than about
/// this of a line, and Ctrl+C would have to wait behind the rest.
const MAX_LINE: usize = 1000;
/// How long a program may take to show the text.
const SHOWN: Duration = Duration::from_secs(2);
/// The same for a picture, which it reads first.
const PICTURE_SHOWN: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_millis(40);
/// Between the text and Enter, so that a program does not take them for one paste.
const SETTLE: Duration = Duration::from_millis(120);
/// Characters of the end of the text that are looked for on the screen.
const MARK: usize = 10;
/// Text up to this many characters can be the answer to a question, or part of one.
const SHORT: usize = 4;
/// Text from this many characters on may be shown as a paste only.
const LONG: usize = 200;
/// All of it has to be done this long after it was accepted, also when the Mac slept.
const WHOLE: Duration = Duration::from_secs(6);

impl Key {
    fn bytes(self, application_cursor: bool) -> Option<Vec<u8>> {
        let arrow = |c: u8| vec![0x1b, if application_cursor { b'O' } else { b'[' }, c];
        Some(match self {
            Self::Enter => b"\r".to_vec(),
            Self::Escape => b"\x1b".to_vec(),
            Self::Tab => b"\t".to_vec(),
            Self::BackTab => b"\x1b[Z".to_vec(),
            Self::Backspace => b"\x7f".to_vec(),
            Self::Up => arrow(b'A'),
            Self::Down => arrow(b'B'),
            Self::Right => arrow(b'C'),
            Self::Left => arrow(b'D'),
            Self::Interrupt => b"\x03".to_vec(),
            Self::Digit(digit @ 0..=9) => vec![b'0' + digit],
            Self::Digit(_) => return None,
            Self::Yes => b"y".to_vec(),
            Self::No => b"n".to_vec(),
        })
    }
}

/// Without anything that a program could take for a key.
fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', " ");
    text.chars().filter(|c| *c == '\n' || !c.is_control()).collect::<String>().trim_end().to_string()
}

fn squeeze(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !('\u{2500}'..='\u{257f}').contains(c)).collect()
}

/// How often the text ends a line of the screen, or is shown as a paste.
/// In an `editor` a short text has to follow a prompt, unlike in the choices of a question.
fn times_shown(screen: &str, text: &str, editor: bool) -> usize {
    let short = editor && text.chars().count() <= SHORT;
    let may_be_paste = text.contains('\n') || text.chars().count() >= LONG;
    let text = squeeze(text);
    let skip = text.chars().count().saturating_sub(MARK);
    let mark: String = text.chars().skip(skip).collect();
    // Long text goes on in the next line, so all lines are kept together
    let mut so_far = String::new();
    let mut times = 0;
    for line in screen.lines().map(squeeze).filter(|line| !line.is_empty()) {
        so_far += &line;
        let paste = || line.strip_prefix(['❯', '›', '>']).map(str::to_lowercase).is_some_and(|line| line.starts_with("[pastedtext") || line.starts_with("[pastedcontent"));
        let shown = if short { line.strip_suffix(&mark).is_some_and(is_prompt) } else { so_far.ends_with(&mark) };
        times += usize::from(shown || (may_be_paste && paste()));
    }
    times
}

/// Ends like a prompt, and is not the start of a choice, such as `❯ 3.`
fn is_prompt(before: &str) -> bool {
    let choice = before.trim_start_matches(['❯', '›', '>', '*']);
    let is_choice = choice.strip_suffix(['.', ')', ':']).is_some_and(|name| (1..=2).contains(&name.chars().count()) && name.chars().all(|c| c.is_ascii_alphanumeric()));
    before.ends_with(['❯', '›', '>', '$', '%', '#', '✗', '➜', '»', 'λ', ':', ')', ']']) && !is_choice
}

pub struct Typist<'a> {
    pub terminals: &'a Terminals,
    pub write: &'a dyn Fn(u32, &[u8]) -> Result<(), Error>,
    /// Asked before everything that is written.
    pub may: &'a dyn Fn() -> bool,
    /// The version of the screen that the phone answers to, when it was the latest.
    pub answers: Option<u64>,
}

impl Typist<'_> {
    fn look(&self, id: u32) -> Result<Look, Outcome> {
        self.terminals.look(id).ok_or(Outcome::Closed)
    }

    fn answer(&self, id: u32, version: u64) -> Result<(), Outcome> {
        if self.terminals.answer(id, version) { Ok(()) } else { Err(Outcome::Answered) }
    }

    fn write(&self, id: u32, bytes: &[u8], until: SystemTime) -> Result<(), Outcome> {
        if !(self.may)() {
            return Err(Outcome::Refused);
        }
        if SystemTime::now() > until {
            return Err(Outcome::Late);
        }
        (self.write)(id, bytes).map_err(|_| Outcome::Stuck)
    }

    /// Takes a moment, because it waits for the program.
    pub fn perform(&self, id: u32, input: &Input, until: SystemTime) -> Outcome {
        self.try_perform(id, input, until).err().unwrap_or(Outcome::Done)
    }

    /// Puts the file of a picture into the input field, as if it was dropped there. No Enter.
    pub fn place(&self, id: u32, path: &str, until: SystemTime) -> Outcome {
        self.try_place(id, path, until).err().unwrap_or(Outcome::Done)
    }

    fn try_place(&self, id: u32, path: &str, until: SystemTime) -> Result<(), Outcome> {
        let before = self.look(id)?;
        // Each character could be a key for a program without a paste mode
        if !before.bracketed_paste || path.chars().any(char::is_control) {
            return Err(Outcome::Unsuitable);
        }
        // An agent shows `[Image #1]`, a shell the path
        let times = |look: &Look| squeeze(&look.text).matches("[Image#").count() + times_shown(&look.text, path, true);
        self.write(id, format!("\x1b[200~{path}\x1b[201~").as_bytes(), until)?;
        let shown_until = SystemTime::now() + PICTURE_SHOWN;
        while times(&self.look(id)?) <= times(&before) {
            if SystemTime::now() > shown_until {
                return Err(Outcome::NotShown);
            }
            std::thread::sleep(LOOK);
        }
        Ok(())
    }

    fn try_perform(&self, id: u32, input: &Input, until: SystemTime) -> Result<(), Outcome> {
        if SystemTime::now() > until {
            return Err(Outcome::Late);
        }
        let before = self.look(id)?;
        let is_current = self.answers == Some(before.version);
        let text = match input {
            Input::Key { key, .. } => {
                let bytes = key.bytes(before.application_cursor).ok_or(Outcome::Unsuitable)?;
                if key.confirms() {
                    if !is_current {
                        return Err(Outcome::Changed);
                    }
                    self.answer(id, before.version)?;
                }
                return self.write(id, &bytes, until);
            }
            Input::Text { text, .. } => clean(text),
            // Has to be kept in a file first, see `place`
            Input::Picture { .. } => return Err(Outcome::Unsuitable),
        };
        if text.trim().is_empty() || text.len() > if before.bracketed_paste { MAX_TEXT } else { MAX_LINE } || (text.contains('\n') && !before.bracketed_paste) {
            return Err(Outcome::Unsuitable);
        }
        // Could be the answer to a question, even before Enter
        let is_answer = !before.bracketed_paste || text.trim().chars().count() <= SHORT || text.trim().chars().all(|c| c.is_ascii_digit());
        if is_answer {
            if !is_current {
                return Err(Outcome::Changed);
            }
            self.answer(id, before.version)?;
        }
        let paste = if before.bracketed_paste { format!("\x1b[200~{text}\x1b[201~") } else { text.clone() };
        let editor = before.bracketed_paste;
        let times = times_shown(&before.text, &text, editor);
        let until = until.min(SystemTime::now() + WHOLE);
        self.write(id, paste.as_bytes(), until)?;
        // A question may have come up in the meantime, which Enter would agree to
        let shown_until = SystemTime::now() + SHOWN;
        // In another size the program may draw older text again, which would look like this one
        let is_shown = || {
            let now = self.look(id)?;
            if now.size != before.size { Err(Outcome::NotShown) } else { Ok(times_shown(&now.text, &text, editor) > times) }
        };
        while !is_shown()? {
            if SystemTime::now() > shown_until {
                return Err(Outcome::NotShown);
            }
            std::thread::sleep(LOOK);
        }
        std::thread::sleep(SETTLE);
        if !is_shown()? {
            return Err(Outcome::NotShown);
        }
        // Enter answers what is shown now
        self.answer(id, self.look(id)?.version)?;
        self.write(id, b"\r", until).map_err(|outcome| if outcome == Outcome::Late { Outcome::NotShown } else { outcome })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tap::Label;
    use std::sync::Mutex;

    /// Types into a program that shows `echo` of what it gets.
    fn typed(start: &str, input: Input, echo: impl Fn(&str) -> String, may: impl Fn(usize) -> bool) -> (Outcome, Vec<String>) {
        let terminals = Terminals::default();
        terminals.open(1, 30, 8, Label::default());
        terminals.output(1, start.as_bytes());
        let written = Mutex::new(Vec::new());
        let write = |id, bytes: &[u8]| {
            let text = String::from_utf8(bytes.to_vec()).unwrap();
            terminals.output(id, echo(&text).as_bytes());
            written.lock().unwrap().push(text);
            Ok(())
        };
        let outcome = Typist { terminals: &terminals, write: &write, may: &|| may(written.lock().unwrap().len()), answers: terminals.look(1).map(|look| look.version) }.perform(1, &input, SystemTime::now() + WHOLE);
        (outcome, written.into_inner().unwrap())
    }

    fn text(text: &str) -> Input {
        Input::Text { text: text.into(), seen: None }
    }

    fn plain(text: &str) -> String {
        text.replace("\x1b[200~", "").replace("\x1b[201~", "").replace('\n', "\r\n")
    }

    #[test]
    fn presses_enter_only_after_the_text_is_shown() {
        assert_eq!(typed("> ", text("はい"), plain, |_| true), (Outcome::Done, vec!["はい".into(), "\r".into()]));
        // The same words are already there
        assert_eq!(typed("はい\r\n> ", text("はい"), |_| String::new(), |_| true), (Outcome::NotShown, vec!["はい".into()]));
        assert_eq!(typed("1. Yes", text("続けて"), |_| "\r\nworking 1".into(), |_| true).0, Outcome::NotShown);
    }

    #[test]
    fn does_not_take_a_question_for_the_text() {
        let question = |_: &str| "\r\n❯ 1. Yes\r\n  2. Always\r\n  3. No\r\n  No\r\nrun [Pasted text #1]\r\n".to_string();
        for answer in ["No", "Yes", "1", "続けて", &"長".repeat(LONG), "a\nb"] {
            assert_eq!(typed("\x1b[?2004h❯ ", text(answer), question, |_| true).0, Outcome::NotShown, "{answer}");
        }
        for prompt in ["➜  work git:(main) ", "(gdb) ", "user@mac work % ", "host:~ user$ "] {
            assert_eq!(typed(&format!("\x1b[?2004h{prompt}"), text("ls"), plain, |_| true).0, Outcome::Done, "{prompt}");
        }
        assert_eq!(typed("\x1b[?2004h❯ ", text("y"), |_| "\r\nnpm run deploy".into(), |_| true).0, Outcome::NotShown);
        for answer in ["No", "1", "はい"] {
            assert_eq!(typed("\x1b[?2004h❯ ", text(answer), plain, |_| true).0, Outcome::Done, "{answer}");
        }
    }

    #[test]
    fn answers_only_what_was_on_the_screen() {
        let terminals = Terminals::default();
        terminals.open(1, 30, 8, Label::default());
        let perform = |input: Input, answers, late: bool| {
            let until = if late { SystemTime::UNIX_EPOCH } else { SystemTime::now() + WHOLE };
            Typist { terminals: &terminals, write: &|_, _| Ok(()), may: &|| true, answers }.perform(1, &input, until)
        };
        let version = terminals.look(1).map(|look| look.version);
        assert_eq!(perform(Input::Key { key: Key::Yes, seen: None }, version, false), Outcome::Done);
        assert_eq!(perform(Input::Key { key: Key::Yes, seen: None }, version, true), Outcome::Late);
        // A second one could only be meant for a question that is not there yet
        assert_eq!(perform(Input::Key { key: Key::Yes, seen: None }, version, false), Outcome::Answered);
        assert_eq!(perform(text("y"), version, false), Outcome::Answered);
        terminals.output(1, b"another question [y/N] ");
        assert_eq!(perform(Input::Key { key: Key::Yes, seen: None }, version, false), Outcome::Changed);
        // Without a paste mode any text is an answer, and otherwise short text and numbers
        assert_eq!(perform(text("yes please"), version, false), Outcome::Changed);
        terminals.output(1, b"\x1b[?2004h");
        assert_eq!(perform(text("12345678"), version, false), Outcome::Changed);
        assert_eq!(perform(text("y"), None, false), Outcome::Changed);
        assert_eq!(perform(text("yes please"), None, false), Outcome::NotShown);
    }

    #[test]
    fn finds_long_text_and_pastes() {
        let long = "とても長い文章を一度に送ると、次の行に続いて表示されます。それでも見つかります";
        assert_eq!(typed("\x1b[?2004h> ", text(long), plain, |_| true).0, Outcome::Done);
        assert_eq!(typed("\x1b[?2004h> ", text("a\nb"), |_| "[Pasted text #1 +1 lines]".into(), |_| true), (Outcome::Done, vec!["\x1b[200~a\nb\x1b[201~".into(), "\r".into()]));
    }

    #[test]
    fn text_cannot_contain_keys() {
        assert_eq!(typed("\x1b[?2004h> ", text("a\x1b[201~\x03b\tc\u{9b}d\r\n"), plain, |_| true).1, ["\x1b[200~a[201~b cd\x1b[201~", "\r"]);
        assert_eq!(typed("> ", text("a\nb"), plain, |_| true), (Outcome::Unsuitable, vec![]));
        assert_eq!(typed("> ", text(" \x1b\n"), plain, |_| true), (Outcome::Unsuitable, vec![]));
        assert_eq!(typed("> ", text(&"x".repeat(MAX_LINE + 1)), plain, |_| true), (Outcome::Unsuitable, vec![]));
        assert_eq!(typed("\x1b[?2004h> ", text(&"x".repeat(MAX_TEXT + 1)), plain, |_| true), (Outcome::Unsuitable, vec![]));
    }

    #[test]
    fn does_not_press_enter_after_a_change_of_the_size() {
        let terminals = Terminals::default();
        terminals.open(1, 30, 8, Label::default());
        terminals.output(1, b"\x1b[?2004h> ");
        let written = Mutex::new(0);
        let write = |id, _: &[u8]| {
            *written.lock().unwrap() += 1;
            terminals.resize(id, 80, 8);
            terminals.output(id, "続けてください".as_bytes());
            Ok(())
        };
        let outcome = Typist { terminals: &terminals, write: &write, may: &|| true, answers: None }.perform(1, &text("続けてください"), SystemTime::now() + WHOLE);
        assert_eq!((outcome, *written.lock().unwrap()), (Outcome::NotShown, 1));
        // Nor is a question answered twice
        let version = terminals.look(1).unwrap().version;
        assert!(terminals.answer(1, version));
        terminals.resize(1, 40, 8);
        assert!(!terminals.answer(1, terminals.look(1).unwrap().version));
    }

    #[test]
    fn stops_when_it_is_not_allowed_any_more() {
        assert_eq!(typed("> ", text("ab"), plain, |_| false), (Outcome::Refused, vec![]));
        assert_eq!(typed("> ", text("ab"), plain, |written| written == 0), (Outcome::Refused, vec!["ab".into()]));
    }

    #[test]
    fn writes_keys() {
        let key = |key| Input::Key { key, seen: None };
        assert_eq!(typed("", key(Key::Up), plain, |_| true).1, ["\x1b[A"]);
        assert_eq!(typed("\x1b[?1h", key(Key::Up), plain, |_| true).1, ["\x1bOA"]);
        assert_eq!(typed("", key(Key::Digit(2)), plain, |_| true).1, ["2"]);
        assert_eq!(typed("", key(Key::Digit(20)), plain, |_| true), (Outcome::Unsuitable, vec![]));
    }
}
