//! The reference mods on a real server: two scripted players join a flat world and use them, and their data survives a
//! restart. Built with a modpack (`CALCITE_MODPACK`), the players are Fabric clients.
//!
//! Run with `cargo test --release -p calcite-server --features mods --test mods`.

#![cfg(feature = "mods")]

#[path = "mods/climb.rs"]
mod climb;
#[path = "mods/seats.rs"]
mod seats;
#[path = "mods/time_limit.rs"]
mod time_limit;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use calcite_bot::{Client, Event};
use calcite_data::PROTOCOL_VERSION;
use calcite_data::packets::configuration::clientbound as configuration_out;
use calcite_data::packets::configuration::serverbound as configuration_in;
use calcite_data::packets::login::clientbound as login_out;
use calcite_data::packets::play::clientbound as play_out;
use calcite_nbt::{Accounter, Tag, read_any_prefix};
use calcite_protocol::configuration::{self, ClientInformation};
use calcite_protocol::handshake::{Intent, Intention};
use calcite_protocol::play::{self, ActionRequest, ChatMessage, ItemAction, LastSeenUpdate, Position, pack_position};
use calcite_protocol::status;
use calcite_protocol::{Reader, login, write_utf, write_varint};

const STARTUP: Duration = Duration::from_secs(120);
const ANSWER: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_millis(50);

struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    address: SocketAddr,
}

impl Server {
    fn start(dir: &Path, port: u16) -> Server {
        calcite_parity::provide_game_jar(env!("CARGO_MANIFEST_DIR"), dir);
        let mut child = Command::new(env!("CARGO_BIN_EXE_calcite-server"))
            .arg("nogui")
            .current_dir(dir)
            .env_remove("DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the server starts");
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                println!("server: {line}");
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Server { child, stdin, lines, address: SocketAddr::from(([127, 0, 0, 1], port)) };
        server.wait_for_line("Done (", STARTUP);
        server
    }

    fn wait_for_line(&mut self, part: &str, within: Duration) -> String {
        let deadline = Instant::now() + within;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) if line.contains(part) => return line,
                Ok(_) => {}
                Err(_) => panic!("the server printed no line with {part:?}"),
            }
        }
    }

    fn console(&mut self, command: &str) {
        writeln!(self.stdin, "{command}").expect("the console takes input");
        self.stdin.flush().expect("the console takes input");
    }

    fn stop(mut self) {
        self.console("stop");
        let deadline = Instant::now() + STARTUP;
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(QUIET);
        }
        let _ = self.child.kill();
        panic!("the server did not stop");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Login,
    Configuration,
    Play,
}

/// A scripted player. It keeps every play packet it got, answers keep-alives and accepts teleports.
struct Player {
    name: &'static str,
    client: Client,
    state: State,
    packets: Vec<Vec<u8>>,
    seen: usize,
    position: Option<Position>,
    /// Whether the server may disconnect them, which fails the test otherwise.
    may_be_kicked: bool,
    /// The reason they were disconnected with.
    kicked: Option<String>,
}

fn information() -> ClientInformation {
    ClientInformation {
        language: "en_us".to_owned(),
        view_distance: 2,
        chat_visibility: 0,
        chat_colors: true,
        model_customisation: 0x7f,
        main_hand: 1,
        text_filtering: false,
        allows_listing: true,
        particle_status: 0,
    }
}

impl Player {
    fn join(address: SocketAddr, name: &'static str) -> Player {
        let mut player = Player::connect(address, name);
        let deadline = Instant::now() + STARTUP;
        while player.position.is_none() {
            assert!(Instant::now() < deadline, "{name} never got into the world");
            player.receive_one();
        }
        player.client.send(&play::player_loaded()).expect("loaded goes out");
        player
    }

    /// Says hello to the server, which goes on as packets are received.
    fn connect(address: SocketAddr, name: &'static str) -> Player {
        let mut client = Client::connect(address).expect("the server accepts connections");
        let intention = Intention { protocol_version: PROTOCOL_VERSION, host: "localhost".to_owned(), port: address.port(), intent: Intent::Login };
        client.send(&intention.encode().expect("the handshake encodes")).expect("the handshake goes out");
        client.send(&login::hello(name, 0).expect("hello encodes")).expect("hello goes out");
        Player { name, client, state: State::Login, packets: Vec::new(), seen: 0, position: None, may_be_kicked: false, kicked: None }
    }

    /// Reads until the server disconnects the player, and gives the reason.
    fn until_kicked(&mut self, within: Duration) -> String {
        self.may_be_kicked = true;
        let deadline = Instant::now() + within;
        loop {
            if let Some(reason) = self.kicked.take() {
                return reason;
            }
            assert!(Instant::now() < deadline, "{} was never disconnected", self.name);
            self.receive_one();
        }
    }

    fn send(&mut self, packet: &[u8]) {
        self.client.send(packet).unwrap_or_else(|error| panic!("{} lost the connection: {error}", self.name));
    }

    fn receive_one(&mut self) -> Option<Vec<u8>> {
        let packet = match self.client.next(QUIET).unwrap_or_else(|error| panic!("{} lost the connection: {error}", self.name)) {
            Event::Packet(packet) => packet,
            Event::Quiet => return None,
            other => panic!("{} got {other:?}", self.name),
        };
        let mut reader = Reader::new(&packet);
        let id = reader.varint().expect("packets start with their id");
        match (self.state, id) {
            (State::Configuration, configuration_out::DISCONNECT) | (State::Play, play_out::DISCONNECT) if self.may_be_kicked => {
                let (tag, _) = read_any_prefix(reader.rest(), &mut Accounter::unlimited()).expect("the reason is NBT");
                let mut text = String::new();
                literal_text(&tag.expect("a reason"), &mut text);
                self.kicked = Some(text);
            }
            (State::Login, login_out::SETUP_COMPRESSION) => {
                let threshold = reader.varint().expect("a threshold");
                self.client.setup_compression(usize::try_from(threshold).unwrap_or(0));
            }
            (State::Login, login_out::LOGIN_FINISHED) => {
                self.client.finish_login(&packet).expect("login finishes");
                self.send(&configuration::client_information(&information()).expect("information encodes"));
                self.state = State::Configuration;
            }
            (State::Login, login_out::LOGIN_DISCONNECT) | (State::Configuration, configuration_out::DISCONNECT) | (State::Play, play_out::DISCONNECT) => {
                panic!("{} was kicked: {}", self.name, String::from_utf8_lossy(&packet[1..]));
            }
            (State::Configuration, configuration_out::KEEP_ALIVE) => {
                let challenge = reader.i64().expect("a challenge");
                self.send(&configuration::keep_alive_reply(challenge));
            }
            (State::Configuration, configuration_out::PING) => {
                let mut reply = vec![configuration_in::PONG as u8];
                reply.extend_from_slice(&reader.i32().expect("a ping id").to_be_bytes());
                self.send(&reply);
            }
            // Fabric's registry sync and WunderLib's join check, which only a modpack build starts: answer as a client
            // with the same mods does.
            (State::Configuration, configuration_out::CUSTOM_PAYLOAD) => match reader.utf(32767).expect("a channel").as_str() {
                REGISTER => {
                    let channels = if calcite_data::wunder_definitions().is_some() { format!("{SYNC}\0{JOIN_CHECK}") } else { SYNC.to_owned() };
                    self.send(&configuration_payload(REGISTER, channels.as_bytes()));
                }
                SYNC => self.send(&configuration_payload(SYNC_COMPLETE, &[])),
                // The server's own hash and count of the definitions, and no list of this client's.
                JOIN_CHECK => {
                    let reply = [reader.rest(), &[0]].concat();
                    self.send(&configuration_payload(JOIN_CHECK_REPLY, &reply));
                }
                _ => {}
            },
            (State::Configuration, configuration_out::SELECT_KNOWN_PACKS) => {
                let mut reply = packet.clone();
                reply[0] = configuration_in::SELECT_KNOWN_PACKS as u8;
                self.send(&reply);
            }
            (State::Configuration, configuration_out::FINISH_CONFIGURATION) => {
                self.send(&configuration::finish_configuration_reply());
                self.state = State::Play;
            }
            (State::Play, play_out::KEEP_ALIVE) => {
                let challenge = reader.i64().expect("a challenge");
                self.send(&play::keep_alive_reply(challenge));
            }
            (State::Play, play_out::CHUNK_BATCH_FINISHED) => self.send(&play::chunk_batch_received(25.0)),
            (State::Play, play_out::PLAYER_POSITION) => {
                let teleport = reader.varint().expect("a teleport id");
                let mut values = [0.0; 6];
                for value in &mut values {
                    *value = reader.f64().expect("a coordinate");
                }
                let (yaw, pitch, relatives) = (reader.f32().expect("a yaw"), reader.f32().expect("a pitch"), reader.i32().expect("flags"));
                assert_eq!(relatives & 7, 0, "teleports in this test are absolute");
                let position = Position { x: values[0], y: values[1], z: values[2], yaw, pitch, relatives: 0 };
                self.send(&play::accept_teleportation(teleport, &position));
                self.position = Some(position);
            }
            _ => {}
        }
        if self.state == State::Play {
            self.packets.push(packet.clone());
        }
        Some(packet)
    }

    /// Goes through the packets after the last match, reading more as they come, until one matches or the time runs out.
    fn until(&mut self, what: &str, mut matches: impl FnMut(&[u8]) -> bool) -> Vec<u8> {
        let deadline = Instant::now() + ANSWER;
        loop {
            while self.seen < self.packets.len() {
                self.seen += 1;
                if matches(&self.packets[self.seen - 1]) {
                    return self.packets[self.seen - 1].clone();
                }
            }
            assert!(Instant::now() < deadline, "{} never got {what}", self.name);
            self.receive_one();
        }
    }

    fn until_chat(&mut self, text: &str) {
        self.until(&format!("the chat line {text:?}"), |packet| system_chat(packet).is_some_and(|(line, _)| line.contains(text)));
    }

    fn command(&mut self, command: &str) {
        self.send(&play::chat_command(command));
    }

    fn settle(&mut self, time: Duration) {
        let deadline = Instant::now() + time;
        while Instant::now() < deadline {
            self.receive_one();
        }
        self.seen = self.packets.len();
    }
}

const REGISTER: &str = "minecraft:register";
const SYNC: &str = "fabric:registry/sync";
const SYNC_COMPLETE: &str = "fabric:registry/sync/complete";
const JOIN_CHECK: &str = "wunder:join_check";
const JOIN_CHECK_REPLY: &str = "wunder:join_check_reply";

fn configuration_payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, configuration_in::CUSTOM_PAYLOAD);
    write_utf(&mut packet, channel, 32767).expect("the channel encodes");
    packet.extend_from_slice(data);
    packet
}

/// The position in a console line such as `Minecart has the following entity data: [12.5d, -60.0d, 2.5d]`.
fn entity_position(line: &str) -> [f64; 3] {
    let list = line.split_once(": [").and_then(|(_, rest)| rest.split_once(']')).map(|(list, _)| list).unwrap_or_else(|| panic!("no position in {line}"));
    let numbers: Vec<f64> = list.split(", ").map(|number| number.trim_end_matches('d').parse().unwrap_or_else(|_| panic!("{number} in {line}"))).collect();
    [numbers[0], numbers[1], numbers[2]]
}

/// The text of a system chat packet and whether it shows above the hotbar.
fn system_chat(packet: &[u8]) -> Option<(String, bool)> {
    let mut reader = Reader::new(packet);
    if reader.varint().ok()? != play_out::SYSTEM_CHAT {
        return None;
    }
    let body = reader.rest();
    let (tag, used) = read_any_prefix(body, &mut Accounter::unlimited()).ok()?;
    let overlay = body.get(used).is_some_and(|byte| *byte != 0);
    let mut text = String::new();
    literal_text(&tag?, &mut text);
    Some((text, overlay))
}

/// The literal strings in a component, in order, with translated parts reduced to their arguments: the test process has
/// no language files to translate with.
fn literal_text(tag: &Tag, out: &mut String) {
    match tag {
        Tag::String(text) => out.push_str(text),
        Tag::List(items) => items.iter().for_each(|item| literal_text(item, out)),
        Tag::Compound(compound) => {
            if let Some(text) = compound.get("text") {
                literal_text(text, out);
            }
            for key in ["with", "extra"] {
                if let Some(Tag::List(items)) = compound.get(key) {
                    for item in items {
                        literal_text(item, out);
                        out.push(' ');
                    }
                }
            }
        }
        _ => {}
    }
}

/// The JSON the server answers a status ping with.
fn status_json(address: SocketAddr) -> String {
    let mut client = Client::connect(address).expect("the server accepts connections");
    let intention = Intention { protocol_version: PROTOCOL_VERSION, host: "localhost".to_owned(), port: address.port(), intent: Intent::Status };
    client.send(&intention.encode().expect("the handshake encodes")).expect("the handshake goes out");
    client.send(&status::Serverbound::StatusRequest.encode()).expect("the request goes out");
    let deadline = Instant::now() + ANSWER;
    while Instant::now() < deadline {
        if let Event::Packet(packet) = client.next(QUIET).expect("the status connection stays open") {
            let mut reader = Reader::new(&packet);
            reader.varint().expect("an id");
            return reader.utf(32767).expect("the status is a string");
        }
    }
    panic!("the server did not answer the status ping");
}

fn now_millis() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

fn packet_id(packet: &[u8]) -> Option<i32> {
    Reader::new(packet).varint().ok()
}

fn free_port() -> u16 {
    free_port_in(25700..26700)
}

/// A free port in `range`: each test takes its own range, as they run at once.
fn free_port_in(mut range: std::ops::Range<u16>) -> u16 {
    range.find(|port| TcpListener::bind(("127.0.0.1", *port)).is_ok()).expect("a free port")
}

fn scratch() -> PathBuf {
    scratch_named("")
}

/// A fresh directory for one test: each test takes its own, as they run at once.
fn scratch_named(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("calcite-mods-e2e-{}{test}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the scratch dir is writable");
    dir
}

#[test]
fn reference_mods_work_on_a_real_server() {
    let dir = scratch();
    let port = free_port();
    fs::write(dir.join("eula.txt"), "eula=true\n").unwrap();
    fs::write(
        dir.join("server.properties"),
        format!(
            "server-ip=127.0.0.1\nserver-port={port}\nonline-mode=false\nwhite-list=false\nlevel-type=minecraft:flat\ngenerate-structures=false\nspawn-protection=0\nview-distance=3\nsimulation-distance=3\npause-when-empty-seconds=0\nsync-chunk-writes=false\n"
        ),
    )
    .unwrap();
    // The examples load only when asked for; homes loads anyway, and each /home costs its default 5 levels.
    fs::create_dir_all(dir.join("config")).unwrap();
    fs::write(dir.join("config/calcite-mods.toml"), "enabled = [\"welcome\", \"claims\"]\n").unwrap();
    let mut server = Server::start(&dir, port);

    // JOIN comes early in the join, as Fabric's does, so the welcome arrives before the rest of it, which settles.
    let mut alex = Player::join(server.address, "Alex");
    alex.until_chat("Welcome, Alex!");
    alex.settle(Duration::from_millis(300));
    let mut steve = Player::join(server.address, "Steve");
    steve.until_chat("Welcome, Steve!");
    steve.settle(Duration::from_millis(300));
    let tree = steve.packets.iter().rev().find(|packet| packet_id(packet) == Some(play_out::COMMANDS)).expect("Steve got the command tree").clone();
    for name in ["sethome", "home", "delhome", "claim", "trust"] {
        let mut literal = vec![u8::try_from(name.len()).unwrap()];
        literal.extend_from_slice(name.as_bytes());
        assert!(tree.windows(literal.len()).any(|window| window == literal), "the command tree has /{name}");
    }

    // Homes: set one, get moved away by the console, come back.
    server.console("tp Steve 9 -60 9");
    steve.until("the console teleport", |packet| packet_id(packet) == Some(play_out::PLAYER_POSITION));
    steve.command("sethome base");
    steve.until_chat("Home base set");
    server.console("tp Steve 40 -60 40");
    steve.until("the second console teleport", |packet| packet_id(packet) == Some(play_out::PLAYER_POSITION));
    steve.settle(Duration::from_millis(300));
    steve.command("home base");
    steve.until_chat("Teleporting home costs 5 levels; you have 0");
    server.console("xp add Steve 7 levels");
    steve.settle(Duration::from_millis(300));
    steve.command("home base");
    steve.until("the teleport home", |packet| packet_id(packet) == Some(play_out::PLAYER_POSITION));
    let home = steve.position.as_ref().map(|home| (home.x, home.z));
    assert_eq!(home, Some((9.5, 9.5)), "Steve is back at his home");
    steve.until_chat("Teleported to base for 5 levels");
    steve.command("home attic");
    steve.until_chat("You have no home called attic");

    // Claims: Alex claims chunk 0 0, and Steve cannot break the grass in it.
    server.console("tp Alex 8 -60 8");
    alex.until("Alex's teleport", |packet| packet_id(packet) == Some(play_out::PLAYER_POSITION));
    alex.command("claim");
    alex.until_chat("Claimed chunk 0 0");
    steve.settle(Duration::from_millis(300));
    let grass = [9, -61, 9];
    let sequence = 7;
    steve.send(&play::player_action(&ActionRequest { action: ItemAction::StartDestroyBlock, position: pack_position(grass), direction: 1, sequence }));
    steve.until("the refusal above the hotbar", |packet| system_chat(packet).is_some_and(|(line, overlay)| overlay && line == "This chunk belongs to Alex"));
    let update = steve.until("the grass sent back", |packet| {
        let mut reader = Reader::new(packet);
        reader.varint().ok() == Some(play_out::BLOCK_UPDATE) && reader.i64().ok() == Some(pack_position(grass))
    });
    assert!(update.len() > 1);
    steve.until("the acknowledged dig", |packet| {
        let mut reader = Reader::new(packet);
        reader.varint().ok() == Some(play_out::BLOCK_CHANGED_ACK) && reader.varint().ok() == Some(sequence)
    });

    alex.command("trust Steve");
    alex.until_chat("Steve can now build in your claims");

    // No Chat Reports: the ping says so, its settings file exists, and chat arrives as system messages, never signed.
    assert!(status_json(server.address).contains("\"preventsChatReports\":true"), "the status ping advertises No Chat Reports");
    assert!(dir.join("config/NoChatReports/NCR-Common.json").is_file(), "the settings file was written");
    let unsigned = LastSeenUpdate { offset: 0, acknowledged: 0, checksum: 0 };
    steve.send(&play::chat(&ChatMessage { message: "hello there".to_owned(), timestamp: now_millis(), salt: 0, signature: None, last_seen: unsigned }));
    alex.until("Steve's chat as a system message", |packet| system_chat(packet).is_some_and(|(line, overlay)| !overlay && line.contains("hello there")));
    steve.until("his own chat as a system message", |packet| system_chat(packet).is_some_and(|(line, _)| line.contains("hello there")));
    assert!(!alex.packets.iter().chain(&steve.packets).any(|packet| packet_id(packet) == Some(play_out::PLAYER_CHAT)), "no signed chat went out");

    drop(alex);
    drop(steve);
    thread::sleep(Duration::from_millis(500));
    server.stop();

    let saved = dir.join("world/data/calcite_mods");
    let homes = fs::read_to_string(saved.join("homes.json")).expect("the homes were saved");
    assert!(homes.contains("\"base\""), "{homes}");
    let claims = fs::read_to_string(saved.join("claims.json")).expect("the claims were saved");
    assert!(claims.contains("minecraft:overworld 0 0"), "{claims}");
    let welcome = fs::read_to_string(saved.join("welcome.json")).expect("the visits were saved");
    assert!(welcome.contains(": 1"), "{welcome}");

    // After a restart, the saved data is back.
    let server = Server::start(&dir, port);
    let mut steve = Player::join(server.address, "Steve");
    steve.until_chat("Welcome back, Steve! Visit number 2.");
    steve.command("homes");
    steve.until_chat("Homes (1): base");
    drop(steve);
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}
