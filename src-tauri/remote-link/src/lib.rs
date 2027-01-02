//! Shows the terminals of the editor on a phone.
//!
//! Both sides connect to a relay, which only passes on what it cannot read:
//! everything between the Mac and the phone is encrypted with Noise. A phone
//! can look, and type only after the user of the Mac has allowed it to.

pub mod accounts;
pub mod code;
pub mod input;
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
pub mod fetch;
#[cfg(feature = "host")]
pub mod host;
#[cfg(feature = "host")]
pub mod tap;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
