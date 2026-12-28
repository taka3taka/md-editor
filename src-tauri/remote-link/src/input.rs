//! Typing for a phone. Whoever can type into a terminal can run any command, so
//! only what is known is written, and nothing is confirmed blindly.

use serde::{Deserialize, Serialize};

#[cfg(feature = "host")]
pub use typist::{MAX_TEXT, Typist};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Key {
    Enter,
    Escape,
    Tab,
    BackTab,
    Up,
    Down,
    Right,
    Left,
    /// Erases one character. Only for a Mac that `erases`: one of before ends the connection.
    Backspace,
    /// Ctrl+C
    Interrupt,
    Digit(u8),
    /// The letters `y` and `n`.
    Yes,
    No,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Input {
    /// Followed by Enter. `seen` counts the bytes of content that the phone had on its screen.
    Text {
        text: String,
        #[serde(default)]
        seen: Option<u64>,
    },
    Key { key: Key, seen: Option<u64> },
    /// The picture of `size` bytes that was sent before this, put into the input field
    /// without Enter. Only for a Mac that takes `pictures`.
    Picture { size: usize, seen: Option<u64> },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Done,
    /// This phone may only look.
    Refused,
    /// The screen is not the one the phone answered to.
    Changed,
    /// This screen was answered already, and has not changed since.
    Answered,
    /// The text did not show up, so Enter was not pressed.
    NotShown,
    /// Empty, too long, or several lines for a program that would run each of them.
    Unsuitable,
    Closed,
    /// The program does not read what was typed before.
    Stuck,
    /// It arrived too late.
    Late,
    /// The editor on the Mac is too old for it. Told by the phone itself.
    TooOld,
    /// It never left the phone.
    NotSent,
    /// It may have arrived or not.
    Unknown,
}

impl Key {
    /// These can agree to something, so they must be meant for what is on the screen.
    pub fn confirms(self) -> bool {
        matches!(self, Self::Enter | Self::BackTab | Self::Digit(_) | Self::Yes | Self::No)
    }
}

impl Input {
    pub fn seen_mut(&mut self) -> &mut Option<u64> {
        match self {
            Self::Text { seen, .. } | Self::Key { seen, .. } | Self::Picture { seen, .. } => seen,
        }
    }
}

#[cfg(feature = "host")]
mod typist;
