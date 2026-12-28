//! What the two sides say to each other, inside the encryption.

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::input::{Input, Outcome};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Terminal {
    pub id: u32,
    /// `claude`, `codex`, `gemini` or `shell`.
    pub kind: String,
    /// The name given to it, or the title of the conversation.
    pub title: String,
    /// The last part of the folder it was started in.
    pub folder: String,
    pub project: String,
    pub busy: bool,
    /// What the list can be grouped by besides the project. Missing from an editor of before.
    #[serde(default)]
    pub place: Option<Place>,
}

/// Where a terminal works, with whole paths: folders of the same name are not the same.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Place {
    /// Empty when no folder was chosen.
    pub cwd: String,
    pub add_dirs: Vec<String>,
    pub model: String,
    /// It is the conversation of a bot.
    pub bot: bool,
}

/// A list too long for one message would end the connection.
const LONGEST_PLACE: usize = 1000;

impl Place {
    /// Without the folders that do not fit.
    pub fn shortened(mut self) -> Self {
        let mut left = LONGEST_PLACE;
        let mut fits = |text: &str| left.checked_sub(text.len()).inspect(|rest| left = *rest).is_some();
        if !fits(&self.cwd) { self.cwd.clear() }
        if !fits(&self.model) { self.model.clear() }
        self.add_dirs.retain(|dir| fits(dir));
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FromPhone {
    /// The first message of a new phone.
    Pair { name: String, relay_key: String },
    /// The first message of a known phone.
    Hello,
    Watch { id: u32 },
    Unwatch,
    /// Give the terminal that is being watched the size of the phone, until it leaves.
    Fit { id: u32, cols: u16, rows: u16 },
    Unfit,
    /// Turn the wheel over the terminal that is being watched, `notches` up or, below zero, down.
    /// Only for a Mac that `scrolls`: one of before ends the connection.
    Scroll { id: u32, notches: i8 },
    /// Type into the terminal that is being watched. `sender` and `n` tell whether
    /// it was already done, when it is sent again after the connection was lost.
    Type {
        run: String,
        sender: String,
        n: u64,
        id: u32,
        /// Not to be done later than this, by the clock of the Mac in `Pong`.
        until: u64,
        input: Input,
    },
    /// Where the notifications of this phone go, or that it wants none.
    Notify { token: Option<String> },
    /// Sent every second. `received` counts the bytes of `Screen` and `Output`
    /// so far; the Mac waits when too much of what it sent has not arrived.
    Ping { at: u64, received: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FromMac {
    /// Shown on both screens, so that the user can tell which phone is asking.
    Check { number: String },
    Paired { mac: String },
    /// `run` changes when the editor is started again and the ids mean other terminals.
    List {
        run: String,
        terminals: Vec<Terminal>,
        /// This phone may type.
        #[serde(default)]
        may_type: bool,
        /// It understands `Scroll`.
        #[serde(default)]
        scrolls: bool,
        /// It understands `Key::Backspace`.
        #[serde(default)]
        erases: bool,
    },
    /// What became of the input with this number.
    Typed { n: u64, outcome: Outcome },
    Gone { id: u32 },
    /// `now` is the clock of the Mac, in milliseconds since 1970.
    Pong {
        at: u64,
        #[serde(default)]
        now: u64,
    },
}

const JSON: u8 = 0;
const SCREEN: u8 = 1;
const OUTPUT: u8 = 2;

/// What the Mac sends, with the content of terminals as it is.
#[derive(Debug, PartialEq)]
pub enum MacMessage<'a> {
    Control(FromMac),
    /// Replaces what was shown. Long ones come in parts.
    Screen { id: u32, last: bool, cols: u16, rows: u16, data: &'a [u8] },
    Output { id: u32, data: &'a [u8] },
}

impl MacMessage<'_> {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        Ok(match self {
            Self::Control(message) => [&[JSON][..], &serde_json::to_vec(message)?].concat(),
            Self::Screen { id, last, cols, rows, data } => {
                [&[SCREEN][..], &id.to_be_bytes(), &[*last as u8], &cols.to_be_bytes(), &rows.to_be_bytes(), data].concat()
            }
            Self::Output { id, data } => [&[OUTPUT][..], &id.to_be_bytes(), data].concat(),
        })
    }

    pub fn decode(bytes: &[u8]) -> Result<MacMessage<'_>, Error> {
        Ok(match bytes {
            [JSON, json @ ..] => MacMessage::Control(serde_json::from_slice(json)?),
            [SCREEN, a, b, c, d, last, c1, c2, r1, r2, data @ ..] => MacMessage::Screen {
                id: u32::from_be_bytes([*a, *b, *c, *d]),
                last: *last != 0,
                cols: u16::from_be_bytes([*c1, *c2]),
                rows: u16::from_be_bytes([*r1, *r2]),
                data,
            },
            [OUTPUT, a, b, c, d, data @ ..] => MacMessage::Output { id: u32::from_be_bytes([*a, *b, *c, *d]), data },
            _ => return Err("Unknown message".into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_list_of_an_editor_of_before() {
        let old = br#"{"id":1,"kind":"shell","title":"","folder":"work","project":"","busy":false}"#;
        assert_eq!(serde_json::from_slice::<Terminal>(old).unwrap().place, None);
    }

    #[test]
    fn does_not_expect_an_editor_of_before_to_scroll_or_erase() {
        let old = br#"{"type":"list","run":"a","terminals":[],"may_type":true}"#;
        assert!(matches!(serde_json::from_slice(old).unwrap(), FromMac::List { scrolls: false, erases: false, may_type: true, .. }));
    }

    #[test]
    fn leaves_out_folders_that_do_not_fit() {
        let place = Place { cwd: "/a".into(), add_dirs: vec!["/b".into(), "/".repeat(LONGEST_PLACE), "/c".into()], ..Default::default() };
        assert_eq!(place.shortened().add_dirs, ["/b", "/c"]);
    }

    #[test]
    fn reads_what_it_wrote() {
        for message in [
            MacMessage::Control(FromMac::List { run: "a".into(), terminals: vec![Terminal { id: 3, title: "題名".into(), ..Default::default() }], may_type: true, scrolls: true, erases: true }),
            MacMessage::Screen { id: 70_000, last: true, cols: 300, rows: 40, data: b"\x1b[H" },
            MacMessage::Output { id: 1, data: b"" },
        ] {
            assert_eq!(MacMessage::decode(&message.encode().unwrap()).unwrap(), message);
        }
        assert!(MacMessage::decode(&[]).is_err());
        assert!(MacMessage::decode(&[1, 0, 0]).is_err());
        assert!(MacMessage::decode(&[9]).is_err());
    }
}
