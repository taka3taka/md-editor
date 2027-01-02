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
    /// When something last happened in it, in milliseconds since 1970 and whole minutes.
    /// 0 when that is not known. Missing from an editor of before.
    #[serde(default)]
    pub updated: u64,
    /// What the list can be grouped by besides the project. Missing from an editor of before.
    #[serde(default)]
    pub place: Option<Place>,
    /// Its project has a note, which `Ask::Note` brings.
    #[serde(default)]
    pub note: bool,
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

/// What is to be made.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// The agent chooses.
    Auto,
    Site,
    File,
}

/// In bytes. It is told to the agent as one argument.
pub const MAX_WISH: usize = 20_000;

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
    /// Something about the files of the folder that is open in the editor. Only for a Mac
    /// with `files`. Asked one at a time, and answered with `MacMessage::File`.
    File {
        n: u64,
        /// The folder an earlier answer was about. Nothing at first.
        root: Option<String>,
        ask: Ask,
    },
    /// Close the editor and open it again. `run` is the one of the list, so that an editor
    /// that was started again meanwhile stays. Only for a Mac that `restarts`.
    Restart { run: String },
    /// Have an agent make something, in a new terminal. Only for a Mac that `makes`.
    Make { run: String, kind: Kind, text: String },
    /// Sent every second. `received` counts the bytes of `Screen` and `Output`
    /// so far; the Mac waits when too much of what it sent has not arrived.
    /// `filed` is the same for `File`.
    Ping {
        at: u64,
        received: u64,
        #[serde(default)]
        filed: u64,
    },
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
        /// It takes `Input::Picture`.
        #[serde(default)]
        pictures: bool,
        /// It understands `File`.
        #[serde(default)]
        files: bool,
        /// Files that the editor was asked to show, the latest first.
        #[serde(default)]
        shown: Vec<Shown>,
        /// It understands `Restart`.
        #[serde(default)]
        restarts: bool,
        /// A newer editor is there, which takes its place then.
        #[serde(default)]
        newer: bool,
        /// It understands `Make`.
        #[serde(default)]
        makes: bool,
    },
    /// The answer to `Restart`. When it has begun, the connection ends soon.
    Restarting { begun: bool },
    /// The answer to `Make`. The terminal comes with a later list.
    Making { begun: bool },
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

/// Paths are inside the folder that is open in the editor, with `/` between the names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Ask {
    Folder { path: String },
    /// Files and folders with all of these words in their name.
    Find { words: String },
    Read { path: String },
    /// Replace the text of a file, if it is still the one with this `hash`. The new
    /// text, of `size` bytes, was sent before.
    Save { path: String, hash: String, size: usize },
    /// The note of the project this terminal works on, wherever that is: only the Mac knows.
    /// `run` is the one of the list. Only for a terminal with a `note`.
    Note { run: String, id: u32 },
}

/// A file in the folder that is open, which a script has put on the screen of the Mac.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shown {
    /// The folder, as in `Answer::Entries`.
    pub root: String,
    pub path: String,
    /// By the clock of the Mac, in milliseconds since 1970.
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// In what was found, the whole path.
    pub name: String,
    pub dir: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Answer {
    /// `name` is the one of the folder that is open. `more` were left out.
    Entries { root: String, name: String, entries: Vec<Entry>, more: bool },
    /// Followed by the text.
    Text { hash: String },
    /// Followed by the picture.
    Picture,
    /// Followed by the text. `name` is the one of its file.
    Note { name: String },
    Saved { hash: String },
    Failed { why: Why },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// None is open in the editor.
    NoFolder,
    /// Another one is open by now.
    OtherFolder,
    Missing,
    /// Not a kind of file that is shown, or not where a phone may look.
    Unsuitable,
    TooLarge,
    /// The file is not the one any more that the phone has seen.
    Changed,
    /// This phone may not type.
    Refused,
    Busy,
    Failed,
    /// Said by the phone itself: nothing was sent, or no answer came.
    NotSent,
    Unknown,
    TooOld,
}

/// No text that a phone saves is larger, in bytes.
pub const MAX_SAVED: usize = 1024 * 1024;
/// So much of it is sent at once. Less than of a picture, for a slow network.
pub const TEXT_PART: usize = 16 * 1024;
/// No answer about files is larger.
pub const MAX_ANSWER: usize = 11 * 1024 * 1024;

/// An answer, and the content of the file if there is one.
pub fn pack_answer(answer: &Answer, content: &[u8]) -> Vec<u8> {
    let head = serde_json::to_vec(answer).unwrap_or_default();
    [&(head.len() as u32).to_be_bytes()[..], &head, content].concat()
}

pub fn read_answer(bytes: &[u8]) -> Option<(Answer, &[u8])> {
    let (size, rest) = bytes.split_first_chunk()?;
    let (head, content) = rest.split_at_checked(u32::from_be_bytes(*size) as usize)?;
    Some((serde_json::from_slice(head).ok()?, content))
}

/// No picture is larger.
pub const MAX_PICTURE: usize = 4 * 1024 * 1024;
/// So much of a picture is sent at once.
pub const PICTURE_PART: usize = 32 * 1024;
/// Begins a part of a picture. Everything else a phone says is JSON, which cannot begin with it.
const PICTURE: u8 = 1;
/// The same for the text of a file.
const TEXT: u8 = 2;

/// A part of the picture for the input with the number `n`.
pub fn picture_part(n: u64, data: &[u8]) -> Vec<u8> {
    [&[PICTURE][..], &n.to_be_bytes(), data].concat()
}

pub fn read_picture_part(message: &[u8]) -> Option<(u64, &[u8])> {
    let (n, data) = message.strip_prefix(&[PICTURE])?.split_first_chunk()?;
    Some((u64::from_be_bytes(*n), data))
}

/// A part of the text for the `Ask::Save` with the number `n`.
pub fn text_part(n: u64, data: &[u8]) -> Vec<u8> {
    [&[TEXT][..], &n.to_be_bytes(), data].concat()
}

pub fn read_text_part(message: &[u8]) -> Option<(u64, &[u8])> {
    let (n, data) = message.strip_prefix(&[TEXT])?.split_first_chunk()?;
    Some((u64::from_be_bytes(*n), data))
}

const JSON: u8 = 0;
const SCREEN: u8 = 1;
const OUTPUT: u8 = 2;
const FILE: u8 = 3;

/// What the Mac sends, with the content of terminals as it is.
#[derive(Debug, PartialEq)]
pub enum MacMessage<'a> {
    Control(FromMac),
    /// Replaces what was shown. Long ones come in parts.
    Screen { id: u32, last: bool, cols: u16, rows: u16, data: &'a [u8] },
    Output { id: u32, data: &'a [u8] },
    /// A part of the answer to the `FromPhone::File` with this number, as of `pack_answer`.
    File { n: u64, last: bool, data: &'a [u8] },
}

impl MacMessage<'_> {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        Ok(match self {
            Self::Control(message) => [&[JSON][..], &serde_json::to_vec(message)?].concat(),
            Self::Screen { id, last, cols, rows, data } => {
                [&[SCREEN][..], &id.to_be_bytes(), &[*last as u8], &cols.to_be_bytes(), &rows.to_be_bytes(), data].concat()
            }
            Self::File { n, last, data } => [&[FILE][..], &n.to_be_bytes(), &[*last as u8], data].concat(),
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
            [FILE, rest @ ..] => match rest.split_first_chunk() {
                Some((n, [last, data @ ..])) => MacMessage::File { n: u64::from_be_bytes(*n), last: *last != 0, data },
                _ => return Err("Unknown message".into()),
            },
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
        assert!(matches!(serde_json::from_slice(old).unwrap(), FromMac::List { scrolls: false, erases: false, pictures: false, files: false, may_type: true, shown, .. } if shown.is_empty()));
    }

    #[test]
    fn tells_parts_of_a_picture_from_other_messages() {
        assert_eq!(read_picture_part(&picture_part(7, b"{}")), Some((7, &b"{}"[..])));
        assert_eq!(read_picture_part(&serde_json::to_vec(&FromPhone::Hello).unwrap()), None);
        assert_eq!(read_picture_part(&[1, 0]), None);
    }

    #[test]
    fn leaves_out_folders_that_do_not_fit() {
        let place = Place { cwd: "/a".into(), add_dirs: vec!["/b".into(), "/".repeat(LONGEST_PLACE), "/c".into()], ..Default::default() };
        assert_eq!(place.shortened().add_dirs, ["/b", "/c"]);
    }

    #[test]
    fn reads_what_it_wrote() {
        for message in [
            MacMessage::Control(FromMac::List { run: "a".into(), terminals: vec![Terminal { id: 3, title: "題名".into(), ..Default::default() }], may_type: true, scrolls: true, erases: true, pictures: true, files: true, shown: vec![Shown { root: "b".into(), path: "図.png".into(), at: 5 }], restarts: true, newer: false, makes: true }),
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
