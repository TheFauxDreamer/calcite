//! Simple Voice Chat against the modpack's Fabric server (see `fabric.rs`). The client plays the mod's client: it asks
//! for a secret on the game connection, then speaks the voice protocol over UDP to the voice server, whose answers each
//! player's transcript records as `udp` lines. A player without the mod plays a vanilla client.
//!
//! What both servers pick at random is masked: the secret, the voice server's port (each server's config asks for a
//! free one), group ids, ping ids, and how long a ping took. Every other UUID is shown by the order it first appears in.

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use calcite_data::packets::play::serverbound;
use calcite_mod_voice_chat::voice::{self, Packet, Secret, Sound};
use calcite_nbt::{Accounter, Tag, read_any, write_any};
use calcite_protocol::{Reader, play, write_utf, write_varint};

use super::normalize::hex;
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::waits::STEP;

pub const GROUP: &str = "voicechat";
pub const CONFIG_GROUP: &str = "voicechat-config";
/// The console records of the mod's own threads.
pub const THREAD_PREFIX: &str = "[VoiceChat";
const SERVER_CONFIG: &str = "config/voicechat/voicechat-server.properties";
const TRANSLATIONS: &str = "config/voicechat/translations.properties";
/// Every group's servers ask for a free voice port, so that both servers, and groups side by side, can run.
pub const FILES: &[(&str, &str)] = &[(SERVER_CONFIG, "port=0\n")];
/// Every setting away from its default, some written loosely, an unknown key, and a translation of the server's own.
pub const CONFIG_FILES: &[(&str, &str)] = &[
    (
        SERVER_CONFIG,
        "# kept? no, the header is the mod's\n\nport = 0\nmax_voice_distance=20\nwhisper_distance:10.0\nbroadcast_range=30.0\ncodec=AUDIO\nmtu_size=100000\nkeep_alive=2000\nenable_groups=false\nvoice_host=example.com\\:1234\nallow_recording=no\nspectator_interaction=TRUE\nspectator_player_possession=true\nforce_voice_chat=true\nlogin_timeout=3000\ntcp_rate_limit=1\nallow_pings=false\nunknown_key=1\n",
    ),
    (TRANSLATIONS, "force_voicechat_kick_message=Get %s %s first \\u00e9\n"),
];
/// The files the mod rewrites at startup.
pub const CONFIGS: &[&str] = &[SERVER_CONFIG, TRANSLATIONS];

const LISTENER: &str = "Listener";
const PLAIN: &str = "Plain";
const SECRET: &str = "voicechat:secret";
const REQUEST_SECRET: &str = "voicechat:request_secret";
const UPDATE_STATE: &str = "voicechat:update_state";
const SET_GROUP: &str = "voicechat:set_group";
const CREATE_GROUP: &str = "voicechat:create_group";
const LEAVE_GROUP: &str = "voicechat:leave_group";
const ADD_GROUP: &str = "voicechat:add_group";
const COMPATIBLE: i32 = 20;
/// Time for one ping to go unanswered ten times, half a second each.
const PING_RETRIES: Duration = Duration::from_millis(1200);
/// Long enough for a connection to time out: ten keep-alive periods of a second.
const TIME_OUT: Duration = Duration::from_secs(14);
/// Past `login_timeout` in the configured group.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(6);
const READ_TIMEOUT: Duration = Duration::from_millis(50);

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), GROUP, talk)
}

pub fn compare_configured(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), CONFIG_GROUP, configured)
}

// The voice client.

/// What a client's socket got.
enum Heard {
    Packet(Packet),
    /// A datagram that is no voice packet, as the answer to an outside ping.
    Raw(Vec<u8>),
}

/// The mod's client on UDP: it answers keep-alives and pings, as the mod's does, while told to.
struct VoiceClient {
    socket: Arc<UdpSocket>,
    server: SocketAddr,
    player: u128,
    secret: Secret,
    heard: Arc<Mutex<Vec<Heard>>>,
    keep_alives: Arc<AtomicBool>,
    pings: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl VoiceClient {
    /// A client for the secret the player got last.
    fn for_secret(party: &mut Party, name: &str) -> VoiceClient {
        let data = party
            .session(name)
            .transcript
            .captured_payloads
            .iter()
            .rev()
            .find(|(channel, _)| channel == SECRET)
            .map(|(_, data)| data.clone())
            .expect("the player got a secret");
        let mut reader = Reader::new(&data);
        let secret = Secret(reader.bytes(16).expect("secret").try_into().expect("16 bytes"));
        let port = u16::try_from(reader.i32().expect("port")).expect("a bound port");
        let player = reader.uuid().expect("player");
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").expect("a free UDP port"));
        socket.set_read_timeout(Some(READ_TIMEOUT)).expect("a read timeout");
        let client = VoiceClient {
            socket,
            server: SocketAddr::from(([127, 0, 0, 1], port)),
            player,
            secret,
            heard: Arc::new(Mutex::new(Vec::new())),
            keep_alives: Arc::new(AtomicBool::new(true)),
            pings: Arc::new(AtomicBool::new(true)),
            stop: Arc::new(AtomicBool::new(false)),
        };
        client.listen();
        client
    }

    fn listen(&self) {
        let (socket, server, player, secret) = (self.socket.clone(), self.server, self.player, self.secret);
        let (heard, keep_alives, pings, stop) = (self.heard.clone(), self.keep_alives.clone(), self.pings.clone(), self.stop.clone());
        std::thread::spawn(move || {
            let mut buffer = vec![0; 4096];
            while !stop.load(Ordering::SeqCst) {
                let Ok((length, _)) = socket.recv_from(&mut buffer) else {
                    continue;
                };
                let datagram = &buffer[..length];
                let Some(packet) = open(datagram, &secret) else {
                    heard.lock().expect("no client panicked").push(Heard::Raw(datagram.to_vec()));
                    continue;
                };
                match packet {
                    Packet::KeepAlive => {
                        if keep_alives.load(Ordering::SeqCst) {
                            let _ = socket.send_to(&seal(player, &secret, &Packet::KeepAlive), server);
                        }
                    }
                    Packet::Ping { .. } => {
                        if pings.load(Ordering::SeqCst) {
                            let _ = socket.send_to(&seal(player, &secret, &packet), server);
                            heard.lock().expect("no client panicked").push(Heard::Packet(packet));
                        }
                    }
                    packet => heard.lock().expect("no client panicked").push(Heard::Packet(packet)),
                }
            }
        });
    }

    fn send(&self, packet: &Packet) {
        self.socket.send_to(&seal(self.player, &self.secret, packet), self.server).expect("the voice server takes datagrams");
    }

    fn send_raw(&self, datagram: &[u8]) {
        self.socket.send_to(datagram, self.server).expect("the voice server takes datagrams");
    }

    fn take(&self) -> Vec<Heard> {
        std::mem::take(&mut *self.heard.lock().expect("no client panicked"))
    }
}

impl Drop for VoiceClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// What the client sends: `0xFF`, its UUID, then the encrypted packet.
fn seal(player: u128, secret: &Secret, packet: &Packet) -> Vec<u8> {
    let encrypted = secret.encrypt(&packet.write());
    let mut datagram = vec![voice::MAGIC];
    datagram.extend_from_slice(&player.to_be_bytes());
    write_varint(&mut datagram, encrypted.len() as i32);
    datagram.extend_from_slice(&encrypted);
    datagram
}

/// What the server sends: `0xFF`, then the encrypted packet.
fn open(datagram: &[u8], secret: &Secret) -> Option<Packet> {
    let mut reader = Reader::new(datagram);
    if reader.u8().ok()? != voice::MAGIC {
        return None;
    }
    let encrypted = reader.byte_array(voice::MAX_PAYLOAD).ok()?;
    Packet::read(&secret.decrypt(encrypted)?).ok()?
}

fn alias(aliases: &mut Vec<u128>, uuid: u128) -> String {
    let index = match aliases.iter().position(|known| *known == uuid) {
        Some(index) => index,
        None => {
            aliases.push(uuid);
            aliases.len() - 1
        }
    };
    format!("#{index}")
}

fn sound(aliases: &mut Vec<u128>, sound: &Sound) -> String {
    format!(
        "channel={} sender={} data={} sequence={} category={:?}",
        alias(aliases, sound.channel),
        alias(aliases, sound.sender),
        hex(&sound.data),
        sound.sequence,
        sound.category
    )
}

fn describe(aliases: &mut Vec<u128>, heard: &Heard) -> String {
    match heard {
        Heard::Raw(bytes) => format!("raw {}", hex(bytes)),
        Heard::Packet(Packet::PlayerSound { sound: played, whispering, distance }) => format!("player_sound {} whispering={whispering} distance={distance}", sound(aliases, played)),
        Heard::Packet(Packet::GroupSound { sound: played }) => format!("group_sound {}", sound(aliases, played)),
        Heard::Packet(Packet::LocationSound { sound: played, location, distance }) => format!("location_sound {} at {location:?} distance={distance}", sound(aliases, played)),
        Heard::Packet(Packet::Ping { .. }) => "ping".to_owned(),
        Heard::Packet(packet) => format!("{packet:?}"),
    }
}

/// The voice clients of the players in the party.
#[derive(Default)]
struct Voices(Vec<(&'static str, VoiceClient)>);

impl Voices {
    fn client(&self, name: &str) -> &VoiceClient {
        self.0.iter().find(|(known, _)| *known == name).map(|(_, client)| client).expect("the player has a voice client")
    }

    /// The datagrams each client got, at the end of its player's transcript.
    fn record(&self, party: &mut Party) {
        for (name, client) in &self.0 {
            let heard = client.take();
            let transcript = &mut party.session(name).transcript;
            for heard in heard {
                let line = describe(&mut transcript.aliases, &heard);
                transcript.packets.push(format!("udp {line}"));
            }
        }
    }

    fn forget(&mut self, name: &str) {
        self.0.retain(|(known, _)| *known != name);
    }
}

// The game connection.

/// A serverbound custom payload, as the mod's client sends it.
fn payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, serverbound::CUSTOM_PAYLOAD);
    write_utf(&mut packet, channel, 32767).expect("short channel");
    packet.extend_from_slice(data);
    packet
}

fn utf(out: &mut Vec<u8>, text: &str) {
    write_utf(out, text, 32767).expect("short text");
}

fn create_group(name: &str, password: Option<&str>, kind: i16) -> Vec<u8> {
    let mut data = Vec::new();
    utf(&mut data, name);
    data.push(u8::from(password.is_some()));
    if let Some(password) = password {
        utf(&mut data, password);
    }
    data.extend_from_slice(&kind.to_be_bytes());
    payload(CREATE_GROUP, &data)
}

fn set_group(group: u128, password: Option<&str>) -> Vec<u8> {
    let mut data = group.to_be_bytes().to_vec();
    data.push(u8::from(password.is_some()));
    if let Some(password) = password {
        utf(&mut data, password);
    }
    payload(SET_GROUP, &data)
}

fn update_state(disabled: bool) -> Vec<u8> {
    payload(UPDATE_STATE, &[u8::from(disabled)])
}

/// The id of the group of this name that the player saw last.
fn group_id(party: &mut Party, name: &str, group: &str) -> u128 {
    party
        .session(name)
        .transcript
        .captured_payloads
        .iter()
        .rev()
        .filter(|(channel, _)| channel == ADD_GROUP)
        .find_map(|(_, data)| {
            let mut reader = Reader::new(data);
            let id = reader.uuid().ok()?;
            (reader.utf(512).ok()? == group).then_some(id)
        })
        .expect("the player saw the group")
}

/// The mod's packets, read: its UUIDs by alias, the secret and port masked.
fn view(aliases: &mut Vec<u128>, channel: &str, data: &[u8]) -> Option<String> {
    let name = channel.strip_prefix("voicechat:")?;
    let mut reader = Reader::new(data);
    let shown = match name {
        "secret" => {
            reader.bytes(16).ok()?;
            reader.i32().ok()?;
            let player = alias(aliases, reader.uuid().ok()?);
            format!(
                "masked secret and port, player {player} codec {} mtu {} distance {} keep_alive {} groups {} host {:?} recording {}",
                reader.u8().ok()?,
                reader.i32().ok()?,
                reader.f64().ok()?,
                reader.i32().ok()?,
                reader.bool().ok()?,
                reader.utf(32767).ok()?,
                reader.bool().ok()?
            )
        }
        "state" => state(aliases, &mut reader)?,
        "states" => {
            let count = reader.i32().ok()?;
            let states: Option<Vec<String>> = (0..count).map(|_| state(aliases, &mut reader)).collect();
            format!("[{}]", states?.join(", "))
        }
        "remove_state" | "remove_group" => alias(aliases, reader.uuid().ok()?),
        "add_group" => format!(
            "{} name {:?} password {} persistent {} hidden {} type {}",
            alias(aliases, reader.uuid().ok()?),
            reader.utf(512).ok()?,
            reader.bool().ok()?,
            reader.bool().ok()?,
            reader.bool().ok()?,
            reader.u16().ok()? as i16
        ),
        "joined_group" => {
            let group = if reader.bool().ok()? { alias(aliases, reader.uuid().ok()?) } else { "none".to_owned() };
            format!("{group} wrong password {}", reader.bool().ok()?)
        }
        _ => return None,
    };
    let extra = reader.remaining();
    Some(if extra == 0 { format!("{channel} {shown}") } else { format!("{channel} {shown} and {extra} bytes more") })
}

fn state(aliases: &mut Vec<u128>, reader: &mut Reader) -> Option<String> {
    let disabled = reader.bool().ok()?;
    let disconnected = reader.bool().ok()?;
    let player = alias(aliases, reader.uuid().ok()?);
    let name = reader.utf(32767).ok()?;
    let group = if reader.bool().ok()? { alias(aliases, reader.uuid().ok()?) } else { "none".to_owned() };
    Some(format!("{name} {player} disabled {disabled} disconnected {disconnected} group {group}"))
}

/// The mod's chat lines with what differs between servers masked: how long a ping took, and the group id in an
/// invitation's command.
pub fn masked_chat(chat: &[u8]) -> Option<String> {
    let mut tag = read_any(chat, &mut Accounter::unlimited()).ok()??;
    if !mask(&mut tag) {
        return None;
    }
    let mut encoded = Vec::new();
    write_any(Some(&tag), &mut encoded);
    Some(format!("system_chat voice chat masked {}", hex(&encoded)))
}

const TIMED: [&str; 2] = ["message.voicechat.ping_received", "message.voicechat.ping_received_attempt"];
const JOIN_COMMAND: &str = "/voicechat join ";
const UUID_LENGTH: usize = 36;

fn mask(tag: &mut Tag) -> bool {
    match tag {
        Tag::Compound(compound) => {
            let mut masked = false;
            let timed = matches!(compound.get("translate"), Some(Tag::String(key)) if TIMED.contains(&key.as_str()));
            if timed
                && let Some(Tag::List(arguments)) = compound.get_mut("with")
                && let Some(first) = arguments.first_mut()
                && matches!(first, Tag::Long(_))
            {
                *first = Tag::String("milliseconds as a long".to_owned());
                masked = true;
            }
            let keys: Vec<String> = compound.iter().map(|(key, _)| key.to_owned()).collect();
            for key in keys {
                if let Some(value) = compound.get_mut(&key) {
                    masked |= mask(value);
                }
            }
            masked
        }
        Tag::List(items) => items.iter_mut().fold(false, |masked, item| mask(item) | masked),
        Tag::String(text) if text.starts_with(JOIN_COMMAND) && text.len() >= JOIN_COMMAND.len() + UUID_LENGTH => {
            text.replace_range(JOIN_COMMAND.len()..JOIN_COMMAND.len() + UUID_LENGTH, "<group>");
            true
        }
        _ => false,
    }
}

/// The mod's console lines with the voice port and ping ids masked.
pub fn masked_console(record: &str) -> String {
    const PORT: &str = "Voice chat server started at port ";
    const PINGS: [&str; 2] = ["[voicechat] Sent ping ", "[voicechat] Received pong "];
    if let Some(start) = record.find(PORT) {
        return format!("{}{PORT}<port>", &record[..start]);
    }
    for marker in PINGS {
        if let Some(start) = record.find(marker) {
            let id = start + marker.len();
            if record.len() >= id + UUID_LENGTH {
                return format!("{}<ping>{}", &record[..id], &record[id + UUID_LENGTH..]);
            }
        }
    }
    record.to_owned()
}

// The scenes.

fn join(party: &mut Party, name: &'static str) {
    party.join(name);
    party.session(name).transcript.payload_view = Some(view);
}

fn ask_for_secret(party: &mut Party, name: &str, version: i32) {
    party.step(name, &format!("asks for a secret as version {version}"), &[payload(REQUEST_SECRET, &version.to_be_bytes())]);
}

/// Authenticates and checks the connection, as the mod's client does once it has a secret.
fn connect(party: &mut Party, voices: &mut Voices, name: &'static str) {
    voices.forget(name);
    voices.0.push((name, VoiceClient::for_secret(party, name)));
    udp(party, voices, &format!("{name} authenticates"), name, |client| client.send(&Packet::Authenticate { player: client.player, secret: client.secret }));
    udp(party, voices, &format!("{name} checks the connection"), name, |client| client.send(&Packet::ConnectionCheck));
}

/// A step that sends a datagram.
fn udp(party: &mut Party, voices: &Voices, label: &str, name: &str, send: impl FnOnce(&VoiceClient)) {
    let client = voices.client(name);
    party.step_doing(label, STEP, STEP, || send(client));
    voices.record(party);
}

fn speak(party: &mut Party, voices: &Voices, name: &str, sequence: i64, whispering: bool) {
    let label = format!("{name} {} ({sequence})", if whispering { "whispers" } else { "speaks" });
    udp(party, voices, &label, name, |client| client.send(&Packet::Mic { data: vec![0xf8, 0xff, 0xfe, sequence as u8], sequence, whispering }));
}

fn step(party: &mut Party, voices: &Voices, actor: &str, label: &str, packets: &[Vec<u8>]) {
    party.step(actor, label, packets);
    voices.record(party);
}

fn command(party: &mut Party, voices: &Voices, actor: &str, command: &str) {
    step(party, voices, actor, &format!("/{command}"), &[play::chat_command(command)]);
}

/// The default settings: the handshake, talking near by and in groups, the command, pings, a time-out.
fn talk(party: &mut Party) {
    let mut voices = Voices::default();
    join(party, OPERATOR);
    join(party, LISTENER);
    join(party, PLAIN);
    ask_for_secret(party, OPERATOR, COMPATIBLE);
    ask_for_secret(party, LISTENER, COMPATIBLE);
    ask_for_secret(party, PLAIN, 19);
    ask_for_secret(party, PLAIN, 5);
    connect(party, &mut voices, OPERATOR);
    connect(party, &mut voices, LISTENER);
    speak(party, &voices, OPERATOR, 1, false);
    speak(party, &voices, OPERATOR, 2, true);
    step(party, &voices, LISTENER, "turns voice chat off", &[update_state(true)]);
    speak(party, &voices, OPERATOR, 3, false);
    step(party, &voices, LISTENER, "turns voice chat on", &[update_state(false)]);
    // A normal group with a password: only its members hear each other.
    step(party, &voices, OPERATOR, "creates a group", &[create_group("Squad", Some("secret"), 0)]);
    speak(party, &voices, OPERATOR, 4, false);
    let squad = group_id(party, LISTENER, "Squad");
    step(party, &voices, LISTENER, "joins with a wrong password", &[set_group(squad, Some("guess"))]);
    step(party, &voices, LISTENER, "joins without a password", &[set_group(squad, None)]);
    step(party, &voices, LISTENER, "joins the group", &[set_group(squad, Some("secret"))]);
    speak(party, &voices, OPERATOR, 5, false);
    speak(party, &voices, LISTENER, 6, true);
    // The command.
    command(party, &voices, OPERATOR, "voicechat");
    command(party, &voices, LISTENER, "voicechat help");
    command(party, &voices, PLAIN, "voicechat");
    command(party, &voices, PLAIN, "voicechat leave");
    command(party, &voices, OPERATOR, "voicechat invite Plain");
    command(party, &voices, OPERATOR, "voicechat invite Listener");
    command(party, &voices, PLAIN, "voicechat invite Listener");
    command(party, &voices, LISTENER, "voicechat leave");
    command(party, &voices, LISTENER, "voicechat leave");
    command(party, &voices, LISTENER, "voicechat invite Operator");
    command(party, &voices, LISTENER, "voicechat join Squad secret");
    let by_id = format!("voicechat join {} guess", calcite_java::uuid::uuid_to_string(squad));
    step(party, &voices, LISTENER, "/voicechat join <the group's id> guess", &[play::chat_command(&by_id)]);
    command(party, &voices, LISTENER, "voicechat join Nowhere");
    command(party, &voices, LISTENER, "voicechat join \"Squad\" \"\"");
    // An open group: its members also hear those near by, and are heard.
    step(party, &voices, LISTENER, "leaves the group", &[payload(LEAVE_GROUP, &[])]);
    step(party, &voices, LISTENER, "creates an open group", &[create_group("Open Air", None, 1)]);
    speak(party, &voices, LISTENER, 7, false);
    speak(party, &voices, OPERATOR, 8, false);
    command(party, &voices, OPERATOR, "voicechat join \"Open Air\"");
    step(party, &voices, OPERATOR, "creates a group with a bad name", &[create_group(" Spaced", None, 0)]);
    step(party, &voices, OPERATOR, "creates a group with a bad password", &[create_group("Fine", Some("\u{7}"), 0)]);
    // An isolated group hears no one outside it.
    step(party, &voices, OPERATOR, "leaves the group", &[payload(LEAVE_GROUP, &[])]);
    step(party, &voices, OPERATOR, "creates an isolated group", &[create_group("Alone", None, 2)]);
    speak(party, &voices, LISTENER, 9, false);
    step(party, &voices, OPERATOR, "leaves the group", &[payload(LEAVE_GROUP, &[])]);
    step(party, &voices, LISTENER, "leaves the group", &[payload(LEAVE_GROUP, &[])]);
    // Spectators speak like anyone with the default settings; range is the broadcast range. The locator bar is off:
    // Calcite does not yet resend a waypoint after a long teleport as vanilla does, which is no part of the mod.
    command(party, &voices, OPERATOR, "gamerule locator_bar false");
    command(party, &voices, OPERATOR, "gamemode spectator");
    speak(party, &voices, OPERATOR, 10, false);
    command(party, &voices, OPERATOR, "gamemode creative");
    command(party, &voices, OPERATOR, "tp Listener ~48 ~ ~");
    speak(party, &voices, OPERATOR, 11, false);
    command(party, &voices, OPERATOR, "tp Listener ~49.5 ~ ~");
    speak(party, &voices, OPERATOR, 12, false);
    command(party, &voices, OPERATOR, "tp Listener Operator");
    // Pings: answered, then not.
    command(party, &voices, OPERATOR, "voicechat test Listener");
    command(party, &voices, OPERATOR, "voicechat test Plain");
    command(party, &voices, LISTENER, "voicechat test Operator");
    voices.client(LISTENER).pings.store(false, Ordering::SeqCst);
    party.step_for(OPERATOR, "/voicechat test Listener, unanswered", &[play::chat_command("voicechat test Listener")], PING_RETRIES);
    voices.record(party);
    voices.client(LISTENER).pings.store(true, Ordering::SeqCst);
    // An outside tool's ping comes back as it went.
    udp(party, &voices, "a tool pings the voice server", OPERATOR, |client| {
        let mut datagram = vec![voice::MAGIC];
        datagram.extend_from_slice(&voice::PING_V1.to_be_bytes());
        datagram.push(24);
        datagram.extend_from_slice(&0x0123_4567_89ab_cdef_0123_4567_89ab_cdef_u128.to_be_bytes());
        datagram.extend_from_slice(&42_i64.to_be_bytes());
        client.send_raw(&datagram);
    });
    udp(party, &voices, "a stranger sends garbage", OPERATOR, |client| client.send_raw(&[voice::MAGIC, 1, 2, 3]));
    // A client that stops answering keep-alives times out, and is sent a new secret.
    voices.client(LISTENER).keep_alives.store(false, Ordering::SeqCst);
    party.step_doing("Listener stops answering keep-alives", TIME_OUT, STEP, || {});
    voices.record(party);
    connect(party, &mut voices, LISTENER);
    speak(party, &voices, LISTENER, 13, false);
    step(party, &voices, LISTENER, "asks for a secret again", &[payload(REQUEST_SECRET, &COMPATIBLE.to_be_bytes())]);
    // Leaving.
    step(party, &voices, LISTENER, "creates a group", &[create_group("Left", None, 0)]);
    voices.forget(LISTENER);
    party.leave(LISTENER);
    party.leave(PLAIN);
    voices.record(party);
}

/// Every setting changed: spectators, ranges, no groups, no pings, voice chat forced, and the rate limit.
fn configured(party: &mut Party) {
    let mut voices = Voices::default();
    join(party, OPERATOR);
    ask_for_secret(party, OPERATOR, COMPATIBLE);
    join(party, LISTENER);
    ask_for_secret(party, LISTENER, COMPATIBLE);
    join(party, PLAIN);
    party.step_doing("Plain waits without voice chat", LOGIN_TIMEOUT, STEP, || {});
    party.leave(PLAIN);
    connect(party, &mut voices, OPERATOR);
    connect(party, &mut voices, LISTENER);
    speak(party, &voices, OPERATOR, 1, true);
    command(party, &voices, OPERATOR, "gamerule locator_bar false");
    command(party, &voices, OPERATOR, "tp Listener ~25 ~ ~");
    speak(party, &voices, OPERATOR, 2, false);
    command(party, &voices, OPERATOR, "tp Listener ~35 ~ ~");
    speak(party, &voices, OPERATOR, 3, false);
    command(party, &voices, OPERATOR, "tp Listener Operator");
    command(party, &voices, OPERATOR, "gamemode spectator");
    command(party, &voices, OPERATOR, "tp @s ~ ~5 ~");
    speak(party, &voices, OPERATOR, 4, false);
    command(party, &voices, OPERATOR, "spectate Listener");
    speak(party, &voices, OPERATOR, 5, false);
    command(party, &voices, OPERATOR, "spectate");
    command(party, &voices, OPERATOR, "gamemode creative");
    step(party, &voices, OPERATOR, "creates a group", &[create_group("Squad", None, 0)]);
    command(party, &voices, OPERATOR, "voicechat leave");
    command(party, &voices, OPERATOR, "voicechat join Squad");
    udp(party, &voices, "a tool pings the voice server", OPERATOR, |client| {
        let mut datagram = vec![voice::MAGIC];
        datagram.extend_from_slice(&voice::PING_V1.to_be_bytes());
        datagram.push(24);
        datagram.extend_from_slice(&[7; 24]);
        client.send_raw(&datagram);
    });
    // One packet a second, five at once: the sixth is one too many. All the same state: Java encodes a state packet
    // after it is queued, from the state object itself, so a burst of changes all show the last one.
    let burst: Vec<Vec<u8>> = (0..6).map(|_| update_state(true)).collect();
    step(party, &voices, LISTENER, "sends six states at once", &burst);
    voices.forget(LISTENER);
    party.leave(LISTENER);
    voices.record(party);
}
