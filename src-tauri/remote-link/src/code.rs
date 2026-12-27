//! The content of the QR code with which a phone is added.

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use crate::{Error, keys};

const PREFIX: &str = "mdremote:1:";

pub struct Code {
    /// Where the relay is, such as `relay.example.com`.
    pub relay: String,
    /// What the relay recognizes the Mac by.
    pub host: [u8; 32],
    /// The key of the Mac.
    pub mac: [u8; 32],
    pub secret: Secret,
}

/// Known only to the Mac and to whoever has seen the QR code. What is used of
/// it differs by purpose, so the relay cannot take part in the encryption.
#[derive(Clone)]
pub struct Secret([u8; 32]);

impl Secret {
    pub fn generate() -> Result<Self, Error> {
        Ok(Self(keys::random()?))
    }

    fn derive(&self, purpose: &str) -> [u8; 32] {
        Sha256::new().chain_update(format!("md-editor-remote/1 {purpose}\0")).chain_update(self.0).finalize().into()
    }

    pub fn psk(&self) -> [u8; 32] {
        self.derive("psk")
    }

    /// Lets the phone past the relay while it is being added.
    pub fn ticket(&self) -> String {
        hex::encode(self.derive("ticket"))
    }
}

impl Code {
    pub fn to_text(&self) -> String {
        let bytes = [self.host, self.mac, self.secret.0].concat();
        format!("{PREFIX}{}:{}", self.relay, BASE64_URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let (relay, data) = text.trim().strip_prefix(PREFIX).and_then(|rest| rest.rsplit_once(':')).ok_or("Not a code of MD Editor")?;
        let bytes = BASE64_URL_SAFE_NO_PAD.decode(data)?;
        let (parts, []) = bytes.as_chunks::<32>() else { return Err("Not a code of MD Editor".into()) };
        let &[host, mac, secret] = parts else { return Err("Not a code of MD Editor".into()) };
        crate::relay::url(relay)?;
        Ok(Self { relay: relay.into(), host, mac, secret: Secret(secret) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_wrote_and_nothing_else() {
        let code = Code { relay: "relay.example.com".into(), host: [1; 32], mac: [2; 32], secret: Secret([3; 32]) };
        let text = code.to_text();
        let read = Code::parse(&text).unwrap();
        assert_eq!((read.relay.as_str(), read.host, read.mac, read.secret.0), ("relay.example.com", [1; 32], [2; 32], [3; 32]));
        for wrong in ["", "https://example.com", &text[..text.len() - 4], &text.replace("relay.example.com", "a/b"), &text.replace(":1:", ":2:")] {
            assert!(Code::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_relay_learns_nothing_about_the_encryption() {
        let secret = Secret([3; 32]);
        assert_ne!(hex::encode(secret.psk()), secret.ticket());
    }
}
