use std::mem;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use getrandom::SysRng;
use rsa::PrivateKey;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use calcite_java::uuid::name_uuid_from_bytes;
use calcite_protocol::play::{
    self, ChatMessage, ChatSession, LastSeenUpdate, MessageLink, SignedCommand, key_payload,
    last_seen_checksum, message_payload,
};

use super::join::Session;
use super::login::Target;
use super::normalize::MessageSignature;
use super::party::{Party, compare_parties};
use super::scenario::{Script, compare_scenarios};
use super::waits::{KICK as KICK_WAIT, STEP};
use super::services::{MOJANG_KEY, profile_id};

pub const SIGNER: &str = "Signer";
pub const ANONYMOUS: &str = "Anonymous";
pub const FORGER: &str = "Forger";
pub const ROLLBACK: &str = "Rollback";
pub const TAMPERER: &str = "Tamperer";
pub const BACKDATER: &str = "Backdater";
pub const STALE: &str = "Stale";
pub const LAPSED: &str = "Lapsed";
pub const SPEAKER: &str = "Speaker";
pub const OPENER: &str = "Opener";
pub const LATECOMER: &str = "Latecomer";
const PLAYER_KEY_BITS: usize = 2048;
const WINDOW: usize = 20;
const EXPIRES_AT: i64 = 4_102_444_800_000;
const DAY_MILLIS: i64 = 86_400_000;
const LAPSED_EXPIRY: i64 = 1_000_000_000_000;
const STALE_MILLIS: i64 = 10 * 60 * 1000;
const BACKDATE_MILLIS: i64 = 60 * 1000;

static PLAYER_KEY: LazyLock<PrivateKey> = LazyLock::new(|| {
    PrivateKey::new(&mut SysRng, PLAYER_KEY_BITS).expect("key generation works")
});

pub fn compare(vanilla: Target, ours: Target) -> Vec<String> {
    let scenarios: [(&str, Script); 9] = [
        (SIGNER, sign),
        (ANONYMOUS, anonymous),
        (FORGER, forge),
        (ROLLBACK, roll_back),
        (TAMPERER, tamper),
        (BACKDATER, backdate),
        (STALE, stale),
        (LAPSED, lapsed),
        (SPEAKER, speak),
    ];
    compare_scenarios(vanilla, ours, "signed chat", &scenarios)
}

#[derive(Clone, Copy)]
enum Signer {
    Mojang,
    Player,
}

#[derive(Clone, Copy)]
enum Seal {
    Valid,
    Tampered,
}

struct Tracker {
    entries: [Option<MessageSignature>; WINDOW],
    tail: usize,
    offset: i32,
    last: Option<MessageSignature>,
}

impl Default for Tracker {
    fn default() -> Tracker {
        Tracker {
            entries: [None; WINDOW],
            tail: 0,
            offset: 0,
            last: None,
        }
    }
}

impl Tracker {
    fn add(&mut self, signature: MessageSignature) {
        if self.last == Some(signature) {
            return;
        }
        self.last = Some(signature);
        self.entries[self.tail] = Some(signature);
        self.tail = (self.tail + 1) % WINDOW;
        self.offset += 1;
    }

    fn update(&mut self) -> (LastSeenUpdate, Vec<MessageSignature>) {
        let offset = mem::take(&mut self.offset);
        let mut acknowledged = 0;
        let mut seen = Vec::new();
        for index in 0..WINDOW {
            if let Some(signature) = self.entries[(self.tail + index) % WINDOW] {
                acknowledged |= 1 << index;
                seen.push(signature);
            }
        }
        let checksum = last_seen_checksum(seen.iter());
        let update = LastSeenUpdate {
            offset,
            acknowledged,
            checksum,
        };
        (update, seen)
    }
}

struct Chatter {
    name: &'static str,
    sender: u128,
    session: u128,
    index: i32,
    tracker: Tracker,
}

impl Chatter {
    fn new(name: &'static str) -> Chatter {
        Chatter {
            name,
            sender: profile_id(name),
            session: 0,
            index: 0,
            tracker: Tracker::default(),
        }
    }

    fn start(&mut self, generation: u8, expires_at: i64, signer: Signer) -> Vec<u8> {
        let mut session = ChatSession {
            session_id: name_uuid_from_bytes(format!("{}:{generation}", self.name).as_bytes()),
            expires_at,
            public_key: PLAYER_KEY.to_public_key(),
            key_signature: Vec::new(),
        };
        let payload = key_payload(self.sender, &session);
        session.key_signature = match signer {
            Signer::Mojang => MOJANG_KEY.sign(&payload),
            Signer::Player => PLAYER_KEY
                .pkcs1v15_sign_prehash::<Sha1>(&Sha1::digest(&payload))
                .expect("payloads are hashed first"),
        };
        self.session = session.session_id;
        self.index = 0;
        play::chat_session_update(&session)
    }

    fn absorb(&mut self, session: &mut Session) {
        for signature in session.transcript.signatures.drain(..) {
            self.tracker.add(signature);
        }
    }

    fn sign(&mut self, text: &str, timestamp: i64, salt: i64, seen: &[MessageSignature], seal: Seal) -> MessageSignature {
        let link = MessageLink {
            index: self.index,
            sender: self.sender,
            session: self.session,
        };
        let payload = message_payload(&link, text, timestamp, salt, seen.iter());
        let mut signature: MessageSignature = PLAYER_KEY
            .pkcs1v15_sign_prehash::<Sha256>(&Sha256::digest(&payload))
            .expect("payloads are hashed first")
            .try_into()
            .expect("2048-bit keys make 256-byte signatures");
        if let Seal::Tampered = seal {
            signature[0] ^= 1;
        }
        self.index += 1;
        signature
    }

    fn signed(&mut self, session: &mut Session, text: &str, salt: i64, age: i64, seal: Seal) -> Vec<u8> {
        self.absorb(session);
        let (last_seen, seen) = self.tracker.update();
        let timestamp = now_millis() - age;
        let signature = self.sign(text, timestamp, salt, &seen, seal);
        play::chat(&ChatMessage {
            message: text.to_owned(),
            timestamp,
            salt,
            signature: Some(Box::new(signature)),
            last_seen,
        })
    }

    fn command(&mut self, session: &mut Session, command: &str, arguments: &[(&str, &str)], seal: Seal) -> Vec<u8> {
        self.absorb(session);
        let (last_seen, seen) = self.tracker.update();
        let timestamp = now_millis();
        let salt = 5;
        let arguments = arguments
            .iter()
            .map(|(name, value)| {
                let signature = self.sign(value, timestamp, salt, &seen, seal);
                ((*name).to_owned(), Box::new(signature))
            })
            .collect();
        play::chat_command_signed(&SignedCommand {
            command: command.to_owned(),
            timestamp,
            salt,
            arguments,
            last_seen,
        })
    }

    fn unsigned(&mut self, session: &mut Session, text: &str) -> Vec<u8> {
        self.absorb(session);
        let (last_seen, _) = self.tracker.update();
        play::chat(&ChatMessage {
            message: text.to_owned(),
            timestamp: now_millis(),
            salt: 0,
            signature: None,
            last_seen,
        })
    }

    fn acknowledge(&mut self, session: &mut Session) -> Vec<u8> {
        self.absorb(session);
        play::chat_ack(mem::take(&mut self.tracker.offset))
    }
}

/// No Chat Reports' `demandOnClient`: a player whose client starts a chat session is disconnected, one who chats
/// without a session stays.
pub fn compare_demanded(vanilla: Target, ours: Target) -> Vec<String> {
    let scenarios: [(&str, Script); 2] = [(SIGNER, start_and_go), (ANONYMOUS, anonymous)];
    compare_scenarios(vanilla, ours, "demanded chat", &scenarios)
}

fn start_and_go(session: &mut Session) {
    let mut chatter = Chatter::new(SIGNER);
    session.step("start session", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], KICK_WAIT);
}

pub fn compare_pair(vanilla: Target, ours: Target) -> Vec<String> {
    compare_parties(vanilla, ours, "signed chat pair", chat_pair)
}

fn chat_pair(party: &mut Party) {
    party.join(OPENER);
    let mut opener = Chatter::new(OPENER);
    party.step(OPENER, "starts a session", &[opener.start(0, EXPIRES_AT, Signer::Mojang)]);
    party.join(LATECOMER);
    let mut latecomer = Chatter::new(LATECOMER);
    party.step(LATECOMER, "starts a session", &[latecomer.start(0, EXPIRES_AT, Signer::Mojang)]);
    let hello = opener.signed(party.session(OPENER), "Hello, latecomer", 1, 0, Seal::Valid);
    party.step(OPENER, "signs a message both see", &[hello]);
    let reply = latecomer.signed(party.session(LATECOMER), "Hello, opener", 2, 0, Seal::Valid);
    party.step(LATECOMER, "replies after seeing it", &[reply]);
    let again = opener.signed(party.session(OPENER), "Seen your reply", 3, 0, Seal::Valid);
    party.step(OPENER, "answers, acknowledging the reply", &[again]);
    party.leave(LATECOMER);
    party.leave(OPENER);
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn sign(session: &mut Session) {
    let mut chatter = Chatter::new(SIGNER);
    session.step("start session", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], STEP);
    session.step("same session again", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], STEP);
    let hello = chatter.signed(session, "Hello, signed world!", 1, 0, Seal::Valid);
    session.step("signed hello", &[hello], STEP);
    let reply = chatter.signed(session, "Seen it", 2, 0, Seal::Valid);
    session.step("acknowledge and reply", &[reply], STEP);
    let acknowledgement = chatter.acknowledge(session);
    session.step("acknowledge only", &[acknowledgement], STEP);
    let unsigned = chatter.unsigned(session, "No signature");
    session.step("unsigned with a session", &[unsigned], STEP);
    let chained = chatter.signed(session, "Still chained", 3, 0, Seal::Valid);
    session.step("signed after unsigned", &[chained], STEP);
    let renewal = chatter.start(1, EXPIRES_AT + DAY_MILLIS, Signer::Mojang);
    session.step("renew session", &[renewal], STEP);
    let renewed = chatter.signed(session, "On a new session", 4, 0, Seal::Valid);
    session.step("signed on the new session", &[renewed], STEP);
}

fn anonymous(session: &mut Session) {
    let mut chatter = Chatter::new(ANONYMOUS);
    let unsigned = chatter.unsigned(session, "Who am I?");
    session.step("unsigned on a secure server", &[unsigned], STEP);
}

fn forge(session: &mut Session) {
    let mut chatter = Chatter::new(FORGER);
    let forged = chatter.start(0, EXPIRES_AT, Signer::Player);
    session.step("self-signed session", &[forged], KICK_WAIT);
}

fn roll_back(session: &mut Session) {
    let mut chatter = Chatter::new(ROLLBACK);
    session.step("start session", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], STEP);
    let older = chatter.start(1, EXPIRES_AT - DAY_MILLIS, Signer::Mojang);
    session.step("older session", &[older], KICK_WAIT);
}

fn tamper(session: &mut Session) {
    let mut chatter = Chatter::new(TAMPERER);
    session.step("start session", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], STEP);
    let tampered = chatter.signed(session, "Trust me", 1, 0, Seal::Tampered);
    session.step("tampered message", &[tampered], STEP);
    let honest = chatter.signed(session, "Honest now", 2, 0, Seal::Valid);
    session.step("after a broken chain", &[honest], STEP);
}

fn backdate(session: &mut Session) {
    let mut chatter = Chatter::new(BACKDATER);
    session.step("start session", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], STEP);
    let first = chatter.signed(session, "Now", 1, 0, Seal::Valid);
    session.step("current message", &[first], STEP);
    let earlier = chatter.signed(session, "Before", 2, BACKDATE_MILLIS, Seal::Valid);
    session.step("earlier message", &[earlier], STEP);
}

fn stale(session: &mut Session) {
    let mut chatter = Chatter::new(STALE);
    session.step("start session", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], STEP);
    let old = chatter.signed(session, "From long ago", 1, STALE_MILLIS, Seal::Valid);
    session.step("expired message", &[old], STEP);
}

fn lapsed(session: &mut Session) {
    let mut chatter = Chatter::new(LAPSED);
    let expired = chatter.start(0, LAPSED_EXPIRY, Signer::Mojang);
    session.step("expired key", &[expired], STEP);
    let message = chatter.signed(session, "Too late", 1, 0, Seal::Valid);
    session.step("message with an expired key", &[message], STEP);
}

fn speak(session: &mut Session) {
    let mut chatter = Chatter::new(SPEAKER);
    session.step("unsigned emote on a secure server", &[play::chat_command("me waves")], STEP);
    session.step("start session", &[chatter.start(0, EXPIRES_AT, Signer::Mojang)], STEP);
    let emote = chatter.command(session, "me waves", &[("action", "waves")], Seal::Valid);
    session.step("signed emote", &[emote], STEP);
    let whisper = chatter.command(session, "msg Speaker psst", &[("message", "psst")], Seal::Valid);
    session.step("signed whisper to itself", &[whisper], STEP);
    let tell = chatter.command(session, "tell Speaker again", &[("message", "again")], Seal::Valid);
    session.step("signed whisper through an alias", &[tell], STEP);
    let unsigned = chatter.command(session, "me forgot to sign", &[], Seal::Valid);
    session.step("command without signatures", &[unsigned], STEP);
    let help = chatter.command(session, "help me", &[], Seal::Valid);
    session.step("command without signable arguments", &[help], STEP);
    let wrong = chatter.command(session, "me guesses", &[("message", "guesses")], Seal::Valid);
    session.step("signature for an argument that isn't there", &[wrong], STEP);
    let after = chatter.command(session, "me tries again", &[("action", "tries again")], Seal::Valid);
    session.step("signed command after a broken chain", &[after], STEP);
}
