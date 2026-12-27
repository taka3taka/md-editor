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
    /// Ctrl+C
    Interrupt,
    Digit(u8),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Input {
    /// Followed by Enter.
    Text { text: String },
    /// `seen` counts the bytes of content that the phone had on its screen.
    Key { key: Key, seen: Option<u64> },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Done,
    /// This phone may only look.
    Refused,
    /// The screen is not the one the phone answered to.
    Changed,
    /// The text did not show up, so Enter was not pressed.
    NotShown,
    /// Empty, too long, or several lines for a program that would run each of them.
    Unsuitable,
    Closed,
    /// It never left the phone.
    NotSent,
    /// It may have arrived or not.
    Unknown,
}

impl Key {
    /// These can agree to something, so they must be meant for what is on the screen.
    pub fn confirms(self) -> bool {
        matches!(self, Self::Enter | Self::BackTab | Self::Digit(_))
    }
}

#[cfg(feature = "host")]
mod typist;
