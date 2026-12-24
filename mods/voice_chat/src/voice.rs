//! The voice packets on UDP (`NetworkMessage` and the `Packet` classes in `voice.common`): a client sends `0xFF`, its
//! UUID and the encrypted packet; the server answers `0xFF` and the encrypted packet. Packets are encrypted with
//! AES-GCM under the player's secret, a random 12-byte IV in front.

use ring::aead::{AES_128_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};

use crate::buf::{Malformed, Reader, Writer};

/// `NetworkMessage.MAGIC_BYTE`.
pub const MAGIC: u8 = 0xff;
/// The most bytes of encrypted packet a client may send.
pub const MAX_PAYLOAD: usize = 2048;
/// The most bytes of audio a sound packet holds.
pub const MAX_AUDIO: usize = 1275;
/// `PingHandler.PING_V1`: the "player" an external ping comes from.
pub const PING_V1: u128 = 0x58bc_9ae9_c7a8_45e4_a11c_efbb_6719_9425;
/// `PingHandler.PAYLOAD_SIZE`.
pub const PING_PAYLOAD: usize = 24;
/// `MicPacket.getTTL`; every other packet has [`TTL`].
pub const MIC_TTL: u64 = 500;
pub const TTL: u64 = 10_000;
const CATEGORY_LENGTH: usize = 16;
const WHISPER_MASK: u8 = 1;
const HAS_CATEGORY_MASK: u8 = 2;
const SECRET_BYTES: usize = 16;
const TAG_BYTES: usize = 16;

/// `Secret`: the 16-byte AES key a player gets on the game connection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Secret(pub [u8; SECRET_BYTES]);

impl Secret {
    /// `generateNewRandomSecret`.
    pub fn random() -> Secret {
        let mut bytes = [0; SECRET_BYTES];
        random_bytes(&mut bytes);
        Secret(bytes)
    }

    fn key(&self) -> LessSafeKey {
        LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &self.0).expect("a 16-byte AES key"))
    }

    /// `encrypt`: a random IV, then the ciphertext and its tag.
    pub fn encrypt(&self, plain: &[u8]) -> Vec<u8> {
        let mut iv = [0; NONCE_LEN];
        random_bytes(&mut iv);
        let mut sealed = plain.to_vec();
        self.key().seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut sealed).expect("AES-GCM seals any packet");
        let mut payload = iv.to_vec();
        payload.extend_from_slice(&sealed);
        payload
    }

    /// `decrypt`, or `None` where Java throws.
    pub fn decrypt(&self, payload: &[u8]) -> Option<Vec<u8>> {
        if payload.len() < NONCE_LEN + TAG_BYTES {
            return None;
        }
        let (iv, sealed) = payload.split_at(NONCE_LEN);
        let mut opened = sealed.to_vec();
        let nonce = Nonce::try_assume_unique_for_key(iv).ok()?;
        let plain = self.key().open_in_place(nonce, Aad::empty(), &mut opened).ok()?;
        Some(plain.to_vec())
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

fn random_bytes(bytes: &mut [u8]) {
    SystemRandom::new().fill(bytes).expect("the system has randomness");
}

/// A sound packet's channel, sender, audio and sequence number, which all three kinds carry.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub channel: u128,
    pub sender: u128,
    pub data: Vec<u8>,
    pub sequence: i64,
    pub category: Option<String>,
}

/// The packets, by their ids in `NetworkMessage.packetRegistry`.
#[derive(Debug, Clone, PartialEq)]
pub enum Packet {
    Mic { data: Vec<u8>, sequence: i64, whispering: bool },
    PlayerSound { sound: Sound, whispering: bool, distance: f32 },
    GroupSound { sound: Sound },
    LocationSound { sound: Sound, location: [f64; 3], distance: f32 },
    Authenticate { player: u128, secret: Secret },
    AuthenticateAck,
    Ping { id: u128, timestamp: i64 },
    KeepAlive,
    ConnectionCheck,
    ConnectionCheckAck,
}

impl Packet {
    fn id(&self) -> u8 {
        match self {
            Packet::Mic { .. } => 1,
            Packet::PlayerSound { .. } => 2,
            Packet::GroupSound { .. } => 3,
            Packet::LocationSound { .. } => 4,
            Packet::Authenticate { .. } => 5,
            Packet::AuthenticateAck => 6,
            Packet::Ping { .. } => 7,
            Packet::KeepAlive => 8,
            Packet::ConnectionCheck => 9,
            Packet::ConnectionCheckAck => 10,
        }
    }

    /// `getTTL`, in milliseconds.
    pub fn ttl(&self) -> u64 {
        if matches!(self, Packet::Mic { .. }) { MIC_TTL } else { TTL }
    }

    /// The packet's id, then its fields: what is encrypted.
    pub fn write(&self) -> Vec<u8> {
        let mut out = Writer::new();
        out.byte(self.id());
        match self {
            Packet::Mic { data, sequence, whispering } => {
                out.byte_array(data).long(*sequence).boolean(*whispering);
            }
            Packet::PlayerSound { sound, whispering, distance } => {
                out.uuid(sound.channel).uuid(sound.sender).byte_array(&sound.data).long(sound.sequence).float(*distance);
                write_flags(&mut out, *whispering, sound.category.as_deref());
            }
            Packet::GroupSound { sound } => {
                out.uuid(sound.channel).uuid(sound.sender).byte_array(&sound.data).long(sound.sequence);
                write_flags(&mut out, false, sound.category.as_deref());
            }
            Packet::LocationSound { sound, location, distance } => {
                out.uuid(sound.channel).uuid(sound.sender).double(location[0]).double(location[1]).double(location[2]).byte_array(&sound.data).long(sound.sequence).float(*distance);
                write_flags(&mut out, false, sound.category.as_deref());
            }
            Packet::Authenticate { player, secret } => {
                out.uuid(*player).raw(&secret.0);
            }
            Packet::Ping { id, timestamp } => {
                out.uuid(*id).long(*timestamp);
            }
            Packet::AuthenticateAck | Packet::KeepAlive | Packet::ConnectionCheck | Packet::ConnectionCheckAck => {}
        }
        out.finish()
    }

    /// The packet in decrypted bytes, as `NetworkMessage.readFromBytes` reads it: `None` for an unknown id, an error
    /// for fields that do not read. Bytes after the fields are ignored.
    pub fn read(plain: &[u8]) -> Result<Option<Packet>, Malformed> {
        let mut reader = Reader::new(plain);
        let id = reader.byte()?;
        Ok(Some(match id {
            1 => {
                let data = reader.byte_array(MAX_AUDIO)?;
                let sequence = reader.long()?;
                Packet::Mic { data, sequence, whispering: reader.boolean()? }
            }
            2 => {
                let (channel, sender, data, sequence) = (reader.uuid()?, reader.uuid()?, reader.byte_array(MAX_AUDIO)?, reader.long()?);
                let distance = reader.float()?;
                let flags = reader.byte()?;
                let category = read_category(&mut reader, flags)?;
                Packet::PlayerSound { sound: Sound { channel, sender, data, sequence, category }, whispering: flags & WHISPER_MASK != 0, distance }
            }
            3 => {
                let (channel, sender, data, sequence) = (reader.uuid()?, reader.uuid()?, reader.byte_array(MAX_AUDIO)?, reader.long()?);
                let flags = reader.byte()?;
                let category = read_category(&mut reader, flags)?;
                Packet::GroupSound { sound: Sound { channel, sender, data, sequence, category } }
            }
            4 => {
                let (channel, sender) = (reader.uuid()?, reader.uuid()?);
                let location = [reader.double()?, reader.double()?, reader.double()?];
                let (data, sequence, distance) = (reader.byte_array(MAX_AUDIO)?, reader.long()?, reader.float()?);
                let flags = reader.byte()?;
                let category = read_category(&mut reader, flags)?;
                Packet::LocationSound { sound: Sound { channel, sender, data, sequence, category }, location, distance }
            }
            5 => Packet::Authenticate { player: reader.uuid()?, secret: Secret(reader.bytes()?) },
            6 => Packet::AuthenticateAck,
            7 => Packet::Ping { id: reader.uuid()?, timestamp: reader.long()? },
            8 => Packet::KeepAlive,
            9 => Packet::ConnectionCheck,
            10 => Packet::ConnectionCheckAck,
            _ => return Ok(None),
        }))
    }
}

fn write_flags(out: &mut Writer, whispering: bool, category: Option<&str>) {
    let mut flags = 0;
    if whispering {
        flags |= WHISPER_MASK;
    }
    if category.is_some() {
        flags |= HAS_CATEGORY_MASK;
    }
    out.byte(flags);
    if let Some(category) = category {
        out.utf(category);
    }
}

fn read_category(reader: &mut Reader, flags: u8) -> Result<Option<String>, Malformed> {
    if flags & HAS_CATEGORY_MASK == 0 {
        return Ok(None);
    }
    reader.utf(CATEGORY_LENGTH).map(Some)
}

/// `writeServer`: what the server sends a client, the packet encrypted under the client's secret.
pub fn frame(packet: &Packet, secret: &Secret) -> Vec<u8> {
    let mut out = Writer::new();
    out.byte(MAGIC).byte_array(&secret.encrypt(&packet.write()));
    out.finish()
}

/// What a client sent, before decryption: who it claims to be and the rest of the datagram.
pub struct Datagram<'a> {
    pub player: u128,
    pub rest: Reader<'a>,
}

/// The magic byte and the UUID of a client's datagram, or `None` for anything else.
pub fn unframe(bytes: &[u8]) -> Option<Datagram<'_>> {
    let mut reader = Reader::new(bytes);
    if reader.byte().ok()? != MAGIC {
        return None;
    }
    let player = reader.uuid().ok()?;
    Some(Datagram { player, rest: reader })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_survive_encryption() {
        let secret = Secret::random();
        let packet = Packet::PlayerSound {
            sound: Sound { channel: 1, sender: 2, data: vec![9; 40], sequence: 7, category: Some("music".to_owned()) },
            whispering: true,
            distance: 24.0,
        };
        let framed = frame(&packet, &secret);
        assert_eq!(framed[0], MAGIC);
        let mut reader = Reader::new(&framed[1..]);
        let payload = reader.byte_array(MAX_PAYLOAD).unwrap();
        let plain = secret.decrypt(&payload).unwrap();
        assert_eq!(Packet::read(&plain), Ok(Some(packet)));
        assert_eq!(Secret::random().decrypt(&payload), None);
    }

    #[test]
    fn unknown_ids_read_as_nothing() {
        assert_eq!(Packet::read(&[42]), Ok(None));
        assert_eq!(Packet::read(&[5, 1]), Err(Malformed));
    }
}
