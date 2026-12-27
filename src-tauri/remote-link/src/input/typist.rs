use std::time::{Duration, Instant};

use super::{Input, Key, Outcome};
use crate::Error;
use crate::tap::Terminals;

/// Bytes of text at once.
pub const MAX_TEXT: usize = 8 * 1024;
/// How long a program may take to show the text.
const SHOWN: Duration = Duration::from_secs(2);
const LOOK: Duration = Duration::from_millis(40);
/// Between the text and Enter, so that a program does not take them for one paste.
const SETTLE: Duration = Duration::from_millis(120);
/// Characters of the end of the text that are looked for on the screen.
const MARK: usize = 10;

impl Key {
    fn bytes(self, application_cursor: bool) -> Option<Vec<u8>> {
        let arrow = |c: u8| vec![0x1b, if application_cursor { b'O' } else { b'[' }, c];
        Some(match self {
            Self::Enter => b"\r".to_vec(),
            Self::Escape => b"\x1b".to_vec(),
            Self::Tab => b"\t".to_vec(),
            Self::BackTab => b"\x1b[Z".to_vec(),
            Self::Up => arrow(b'A'),
            Self::Down => arrow(b'B'),
            Self::Right => arrow(b'C'),
            Self::Left => arrow(b'D'),
            Self::Interrupt => b"\x03".to_vec(),
            Self::Digit(digit @ 0..=9) => vec![b'0' + digit],
            Self::Digit(_) => return None,
        })
    }
}

/// Without anything that a program could take for a key.
fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', " ");
    text.chars().filter(|c| *c == '\n' || !c.is_control()).collect::<String>().trim_end().to_string()
}

/// How often the text ends a line of the screen, or is shown as a paste.
fn times_shown(screen: &str, text: &str) -> usize {
    let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace() && !('\u{2500}'..='\u{257f}').contains(c)).collect::<String>();
    let text = squeeze(text);
    let skip = text.chars().count().saturating_sub(MARK);
    let mark: String = text.chars().skip(skip).collect();
    // Long text goes on in the next line, so all lines are kept together
    let mut so_far = String::new();
    let mut times = screen.matches("[Pasted").count();
    for line in screen.lines().map(squeeze).filter(|line| !line.is_empty()) {
        so_far += &line;
        times += usize::from(so_far.ends_with(&mark));
    }
    times
}

pub struct Typist<'a> {
    pub terminals: &'a Terminals,
    pub write: &'a dyn Fn(u32, &[u8]) -> Result<(), Error>,
    /// Asked before everything that is written.
    pub may: &'a dyn Fn() -> bool,
}

impl Typist<'_> {
    fn write(&self, id: u32, bytes: &[u8]) -> Result<(), Outcome> {
        if !(self.may)() {
            return Err(Outcome::Refused);
        }
        (self.write)(id, bytes).map_err(|_| Outcome::Closed)
    }

    /// Takes a moment, because it waits for the program.
    pub fn perform(&self, id: u32, input: &Input) -> Outcome {
        self.try_perform(id, input).err().unwrap_or(Outcome::Done)
    }

    fn try_perform(&self, id: u32, input: &Input) -> Result<(), Outcome> {
        let before = self.terminals.look(id).ok_or(Outcome::Closed)?;
        let text = match input {
            Input::Key { key, .. } => return self.write(id, &key.bytes(before.application_cursor).ok_or(Outcome::Unsuitable)?),
            Input::Text { text } => clean(text),
        };
        if text.trim().is_empty() || text.len() > MAX_TEXT || (text.contains('\n') && !before.bracketed_paste) {
            return Err(Outcome::Unsuitable);
        }
        let paste = if before.bracketed_paste { format!("\x1b[200~{text}\x1b[201~") } else { text.clone() };
        let times = times_shown(&before.text, &text);
        self.write(id, paste.as_bytes())?;
        // A question may have come up in the meantime, which Enter would agree to
        let until = Instant::now() + SHOWN;
        while times_shown(&self.terminals.look(id).ok_or(Outcome::Closed)?.text, &text) <= times {
            if Instant::now() > until {
                return Err(Outcome::NotShown);
            }
            std::thread::sleep(LOOK);
        }
        std::thread::sleep(SETTLE);
        if times_shown(&self.terminals.look(id).ok_or(Outcome::Closed)?.text, &text) <= times {
            return Err(Outcome::NotShown);
        }
        self.write(id, b"\r")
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
        let outcome = Typist { terminals: &terminals, write: &write, may: &|| may(written.lock().unwrap().len()) }.perform(1, &input);
        (outcome, written.into_inner().unwrap())
    }

    fn text(text: &str) -> Input {
        Input::Text { text: text.into() }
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
    fn finds_long_text_and_pastes() {
        let long = "とても長い文章を一度に送ると、次の行に続いて表示されます。それでも見つかります";
        assert_eq!(typed("\x1b[?2004h> ", text(long), plain, |_| true).0, Outcome::Done);
        assert_eq!(typed("\x1b[?2004h> ", text("a\nb"), |_| "[Pasted text #1 +1 lines]".into(), |_| true).1[0], "\x1b[200~a\nb\x1b[201~");
    }

    #[test]
    fn text_cannot_contain_keys() {
        assert_eq!(typed("\x1b[?2004h> ", text("a\x1b[201~\x03b\tc\u{9b}d\r\n"), plain, |_| true).1, ["\x1b[200~a[201~b cd\x1b[201~", "\r"]);
        assert_eq!(typed("> ", text("a\nb"), plain, |_| true), (Outcome::Unsuitable, vec![]));
        assert_eq!(typed("> ", text(" \x1b\n"), plain, |_| true), (Outcome::Unsuitable, vec![]));
        assert_eq!(typed("> ", text(&"x".repeat(MAX_TEXT + 1)), plain, |_| true), (Outcome::Unsuitable, vec![]));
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
