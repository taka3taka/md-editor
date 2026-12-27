//! The encryption between the Mac and the phone.

use snow::{Builder, HandshakeState, TransportState};

use crate::Error;

/// Two devices that know each other's key.
const KNOWN: &str = "Noise_KK_25519_ChaChaPoly_SHA256";
/// A new phone, which proves that it has seen the QR code.
const NEW: &str = "Noise_XXpsk3_25519_ChaChaPoly_SHA256";
const PROLOGUE: &[u8] = b"md-editor-remote/1";
/// Noise allows 65,535 bytes with its tag; the relay needs some for itself.
pub const MAX_PLAIN: usize = 60_000;
const TAG: usize = 16;

pub fn keypair() -> Result<(Vec<u8>, Vec<u8>), Error> {
    let pair = Builder::new(KNOWN.parse()?).generate_keypair()?;
    Ok((pair.private, pair.public))
}

pub enum Role {
    Phone,
    Mac,
}

pub struct Handshake(HandshakeState);

impl Handshake {
    pub fn known(role: Role, private: &[u8], peer: &[u8]) -> Result<Self, Error> {
        let builder = Builder::new(KNOWN.parse()?).local_private_key(private)?.remote_public_key(peer)?;
        Self::start(role, builder)
    }

    pub fn new_phone(role: Role, private: &[u8], psk: &[u8; 32]) -> Result<Self, Error> {
        Self::start(role, Builder::new(NEW.parse()?).local_private_key(private)?.psk(3, psk)?)
    }

    fn start(role: Role, builder: Builder) -> Result<Self, Error> {
        let builder = builder.prologue(PROLOGUE)?;
        Ok(Self(match role {
            Role::Phone => builder.build_initiator()?,
            Role::Mac => builder.build_responder()?,
        }))
    }

    /// The messages of the handshake never carry anything: the first ones can be replayed.
    pub fn write(&mut self) -> Result<Vec<u8>, Error> {
        let mut buffer = [0; 256];
        let n = self.0.write_message(&[], &mut buffer)?;
        Ok(buffer[..n].to_vec())
    }

    pub fn read(&mut self, message: &[u8]) -> Result<(), Error> {
        match self.0.read_message(message, &mut [0; 256])? {
            0 => Ok(()),
            _ => Err("Unexpected content".into()),
        }
    }

    pub fn is_done(&self) -> bool {
        self.0.is_handshake_finished()
    }

    pub fn peer(&self) -> Option<&[u8]> {
        self.0.get_remote_static()
    }

    pub fn finish(self) -> Result<Sealed, Error> {
        Ok(Sealed(self.0.into_transport_mode()?))
    }
}

/// An established connection. Anything altered, repeated or left out makes
/// `open` fail, after which the connection must be given up.
pub struct Sealed(TransportState);

impl Sealed {
    pub fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>, Error> {
        let mut buffer = vec![0; plain.len() + TAG];
        let n = self.0.write_message(plain, &mut buffer)?;
        buffer.truncate(n);
        Ok(buffer)
    }

    pub fn open(&mut self, sealed: &[u8]) -> Result<Vec<u8>, Error> {
        let mut buffer = vec![0; sealed.len()];
        let n = self.0.read_message(sealed, &mut buffer)?;
        buffer.truncate(n);
        Ok(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(mut phone: Handshake, mut mac: Handshake) -> Result<(Sealed, Sealed, Vec<u8>), Error> {
        let mut phones_turn = true;
        while !(phone.is_done() && mac.is_done()) {
            let (from, to) = if phones_turn { (&mut phone, &mut mac) } else { (&mut mac, &mut phone) };
            to.read(&from.write()?)?;
            phones_turn = !phones_turn;
        }
        let seen = mac.peer().unwrap().to_vec();
        Ok((phone.finish()?, mac.finish()?, seen))
    }

    #[test]
    fn a_new_phone_needs_the_secret_of_the_qr_code() {
        let ((phone, phone_public), (mac, _)) = (keypair().unwrap(), keypair().unwrap());
        let start = |secret| run(Handshake::new_phone(Role::Phone, &phone, &secret).unwrap(), Handshake::new_phone(Role::Mac, &mac, &[1; 32]).unwrap());
        assert_eq!(start([1; 32]).unwrap().2, phone_public);
        assert!(start([2; 32]).is_err());
    }

    #[test]
    fn only_the_known_phone_gets_through() {
        let ((phone, phone_public), (mac, mac_public), (other, _)) = (keypair().unwrap(), keypair().unwrap(), keypair().unwrap());
        let start = |private: &[u8]| run(Handshake::known(Role::Phone, private, &mac_public).unwrap(), Handshake::known(Role::Mac, &mac, &phone_public).unwrap());
        assert!(start(&phone).is_ok());
        assert!(start(&other).is_err());
    }

    #[test]
    fn altered_and_repeated_messages_are_refused() {
        let ((phone, phone_public), (mac, mac_public)) = (keypair().unwrap(), keypair().unwrap());
        let (mut from, mut to, _) = run(Handshake::known(Role::Phone, &phone, &mac_public).unwrap(), Handshake::known(Role::Mac, &mac, &phone_public).unwrap()).unwrap();
        let sealed = from.seal(b"abc").unwrap();
        let mut altered = sealed.clone();
        altered[0] ^= 1;
        assert!(to.open(&altered).is_err());
        assert_eq!(to.open(&sealed).unwrap(), b"abc");
        assert!(to.open(&sealed).is_err());
        from.seal(b"left out").unwrap();
        assert!(to.open(&from.seal(b"next").unwrap()).is_err());
    }
}
