//! The secrets of one device: one key for the encryption, and another one to
//! show the relay who is there.

use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};

use crate::{Error, noise};

/// Not `Debug`, so that it does not end up in a log.
#[derive(Clone, Serialize, Deserialize)]
pub struct Keys {
    noise_private: String,
    noise_public: String,
    relay_seed: String,
}

impl Keys {
    pub fn generate() -> Result<Self, Error> {
        let (private, public) = noise::keypair()?;
        Ok(Self {
            noise_private: hex::encode(private),
            noise_public: hex::encode(public),
            relay_seed: hex::encode(random::<32>()?),
        })
    }

    pub fn noise_private(&self) -> Result<Vec<u8>, Error> {
        Ok(hex::decode(&self.noise_private)?)
    }

    /// What the other device recognizes this one by.
    pub fn noise_public(&self) -> &str {
        &self.noise_public
    }

    fn signing(&self) -> Result<SigningKey, Error> {
        Ok(SigningKey::from_bytes(&key(&self.relay_seed)?))
    }

    /// What the relay recognizes this device by.
    pub fn relay_public(&self) -> Result<String, Error> {
        Ok(hex::encode(self.signing()?.verifying_key().to_bytes()))
    }

    pub fn sign(&self, message: &str) -> Result<String, Error> {
        Ok(hex::encode(self.signing()?.sign(message.as_bytes()).to_bytes()))
    }
}

pub fn key(text: &str) -> Result<[u8; 32], Error> {
    hex::decode(text)?.try_into().map_err(|_| "Not a key".into())
}

pub fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}
