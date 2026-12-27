//! Shows the terminals of the editor on a phone.
//!
//! Both sides connect to a relay, which only passes on what it cannot read:
//! everything between the Mac and the phone is encrypted with Noise. The phone
//! can look; there is no message with which it could type.

pub mod code;
pub mod keys;
pub mod noise;
pub mod proto;
pub mod relay;
pub mod viewer;

#[cfg(feature = "host")]
pub mod activity;
#[cfg(feature = "host")]
mod boundary;
#[cfg(feature = "host")]
pub mod host;
#[cfg(feature = "host")]
pub mod tap;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
