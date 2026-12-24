//! Distant Horizons against the modpack's Fabric server (see `fabric.rs`): the client plays the mod's client on
//! `distant_horizons:msg`. Milestone 1 of `docs/DH-SERVER-PLAN.md`: the session config, level keys, close reasons.
//! Milestones 2 and 3, in `LODS_GROUP`: the LODs both servers build from the chunks a player loads, as they answer
//! requests for them.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::packets::play::serverbound;
use calcite_mod_distant_horizons::dto;
use calcite_mod_distant_horizons::pos;
use calcite_mod_distant_horizons::protocol::{CHANNEL, Decoded, GeneratorPlan, Message, Payload, SessionConfig};
use calcite_protocol::{write_utf, write_varint};

use super::party::{Party, compare_parties};
use super::players::OPERATOR;

pub const GROUP: &str = "distant-horizons";
const CONFIG: &str = "config/DistantHorizons.toml";
/// A fixed server id and generation centre, no update check, and no distant generation, which Calcite leaves out.
pub const FILES: &[(&str, &str)] = &[(
    CONFIG,
    "[server]\nserverId = 12345\n\n[common.worldGenerator]\ngeneratorPlan = \"DISABLED\"\ngenerationCenterChunkX = 80\ngenerationCenterChunkZ = -40\n\n[client.advanced.autoUpdater]\nenableAutoUpdater = false\n",
)];

const LISTENER: &str = "Listener";

pub const LODS_GROUP: &str = "distant-horizons-lods";
/// No real-time updates, whose count rides on the save cache's clock, and no bandwidth limit, so each section goes in
/// one split.
pub const LODS_FILES: &[(&str, &str)] = &[(
    CONFIG,
    "[server]\nserverId = 12345\nenableRealTimeUpdates = false\nplayerBandwidthLimit = 0\n\n[common.worldGenerator]\ngeneratorPlan = \"DISABLED\"\n\n[client.advanced.autoUpdater]\nenableAutoUpdater = false\n",
)];
pub const UPDATES_GROUP: &str = "distant-horizons-updates";
/// Real-time updates on, as by default; no bandwidth limit.
pub const UPDATES_FILES: &[(&str, &str)] = &[(
    CONFIG,
    "[server]\nserverId = 12345\nplayerBandwidthLimit = 0\n\n[common.worldGenerator]\ngeneratorPlan = \"DISABLED\"\n\n[client.advanced.autoUpdater]\nenableAutoUpdater = false\n",
)];
pub const SAVED_GROUP: &str = "distant-horizons-saved";
/// The chunk generator on, run in `PRE_EXISTING_ONLY` mode: LODs of chunks on disk, nothing generated.
pub const SAVED_FILES: &[(&str, &str)] = &[(
    CONFIG,
    "[server]\nserverId = 12345\nenableRealTimeUpdates = false\nplayerBandwidthLimit = 0\n\n[common.worldGenerator]\ngeneratorPlan = \"CHUNKS_ONLY\"\nchunkGeneratorMode = \"PRE_EXISTING_ONLY\"\n\n[client.advanced.autoUpdater]\nenableAutoUpdater = false\n",
)];

pub const COMMANDS_GROUP: &str = "distant-horizons-commands";

/// Long enough for a saved chunk's LOD to pass the debounce and the save cache and reach the players.
const UPDATING: Duration = Duration::from_secs(6);

/// Long enough for both servers to build the LODs of the chunks around spawn and carry them up to the root.
const BUILDING: Duration = Duration::from_secs(15);

/// The config a client sends, every value away from the server's.
const CLIENT: SessionConfig = SessionConfig {
    generator_plan: GeneratorPlan::SurfaceOnly,
    max_generation_request_distance: 1000,
    generation_center_chunk_x: 3,
    generation_center_chunk_z: 4,
    generation_max_chunk_radius: 5,
    generation_request_rate_limit: 5,
    real_time_updates: true,
    real_time_update_distance: 100,
    synchronize_on_load: false,
    max_sync_on_load_distance: 300,
    sync_on_load_rate_limit: 10,
    player_bandwidth_limit: 0,
};

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), GROUP, handshake)
}

/// A serverbound custom payload on the mod's channel.
fn payload(data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, serverbound::CUSTOM_PAYLOAD);
    write_utf(&mut packet, CHANNEL, 32767).expect("short channel");
    packet.extend_from_slice(data);
    packet
}

fn message(message: &Message) -> Vec<u8> {
    payload(&message.encode())
}

/// A buffer id by the order it first came in, as the two servers' counters need not agree.
fn buffer_alias(aliases: &mut Vec<u128>, id: i32) -> usize {
    let id = u128::from(id as u32);
    match aliases.iter().position(|&known| known == id) {
        Some(at) => at,
        None => {
            aliases.push(id);
            aliases.len() - 1
        }
    }
}

/// The mod's messages, read, with the server's clock masked and each section decoded.
fn view(aliases: &mut Vec<u128>, channel: &str, data: &[u8]) -> Option<String> {
    if channel != CHANNEL {
        return None;
    }
    Some(match Message::decode(data) {
        Decoded::Message(Message::LevelInit { dimension, server_key, level_key, .. }) => format!("dh level_init {dimension} server key {server_key:?} level key {level_key}"),
        Decoded::Message(Message::FullDataSplit { buffer_id, bytes, first }) => {
            format!("dh split buffer {} first {first} {}", buffer_alias(aliases, buffer_id), dto::describe(&bytes))
        }
        Decoded::Message(Message::FullDataSourceResponse { request, payload: Some(Payload { buffer_id, beacon_beams }) }) => {
            format!("dh response {request} buffer {} beams {beacon_beams:?}", buffer_alias(aliases, buffer_id))
        }
        Decoded::Message(Message::FullDataPartialUpdate { level, payload: Payload { buffer_id, beacon_beams } }) => {
            format!("dh partial update {level} buffer {} beams {beacon_beams:?}", buffer_alias(aliases, buffer_id))
        }
        Decoded::Message(message) => format!("dh {message:?}"),
        other => format!("dh {other:?}"),
    })
}

fn join(party: &mut Party, name: &'static str) {
    party.join(name);
    party.session(name).transcript.payload_view = Some(view);
}

fn request_level(dimension: &str) -> Vec<u8> {
    message(&Message::RequestLevelInit { dimension: dimension.to_owned() })
}

fn handshake(party: &mut Party) {
    join(party, OPERATOR);
    join(party, LISTENER);
    party.step(OPERATOR, "sends its config", &[message(&Message::SessionConfig(CLIENT))]);
    party.step(OPERATOR, "asks for the overworld's key", &[request_level("minecraft:overworld")]);
    party.step(OPERATOR, "asks for the nether's key", &[request_level("minecraft:the_nether")]);
    party.step(OPERATOR, "asks for a level that does not exist", &[request_level("minecraft:nowhere")]);
    party.step(LISTENER, "asks for a key before its config", &[request_level("minecraft:the_end")]);
    party.step(OPERATOR, "sends its config again", &[message(&Message::SessionConfig(CLIENT))]);
    party.step(LISTENER, "speaks another protocol version", &[payload(&[0, 16, 0, 3, 0, 0])]);
    party.step(LISTENER, "asks for a key after its session closed", &[request_level("minecraft:overworld")]);
    party.step(OPERATOR, "sends a message that does not exist", &[payload(&[0, 17, 0, 99])]);
    party.step(OPERATOR, "asks for a key after its session closed", &[request_level("minecraft:overworld")]);
    // One at a time: two disconnects together log from two Netty threads in either order.
    party.leave(LISTENER);
}

pub fn compare_lods(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), LODS_GROUP, lods)
}

/// The level key the player was given last for the overworld.
fn overworld_key(party: &mut Party, name: &str) -> String {
    party
        .session(name)
        .transcript
        .captured_payloads
        .iter()
        .rev()
        .find_map(|(channel, data)| match (channel == CHANNEL).then(|| Message::decode(data)) {
            Some(Decoded::Message(Message::LevelInit { level_key, .. })) => Some(level_key),
            _ => None,
        })
        .expect("the player got the overworld's key")
}

fn request(id: i32, level: &str, section: i64, client_timestamp: Option<i64>) -> Vec<u8> {
    message(&Message::FullDataSourceRequest { request: id, level: level.to_owned(), section, client_timestamp })
}

/// The client asks for the sections around spawn once both servers have built them: each detail 6 section of the
/// loaded chunks, their parents up the tree, then the refusals and empty answers.
fn lods(party: &mut Party) {
    join(party, OPERATOR);
    party.step(OPERATOR, "sends its config", &[message(&Message::SessionConfig(SessionConfig { synchronize_on_load: true, ..CLIENT }))]);
    party.step(OPERATOR, "asks for the overworld's key", &[request_level("minecraft:overworld")]);
    let level = overworld_key(party, OPERATOR);
    party.step_for(OPERATOR, "waits while the LODs build", &[], BUILDING);
    let mut id = 1;
    let mut ask = |party: &mut Party, label: String, section: i64, client_timestamp: Option<i64>| {
        party.step(OPERATOR, &label, &[request(id, &level, section, client_timestamp)]);
        id += 1;
    };
    for x in -2..=1 {
        for z in -2..=1 {
            let section = pos::encode(6, x, z);
            ask(party, format!("asks for {}", pos::describe(section)), section, Some(0));
        }
    }
    for detail in 7..=8 {
        for x in -1..=0 {
            for z in -1..=0 {
                let section = pos::encode(detail, x, z);
                ask(party, format!("asks for {}", pos::describe(section)), section, Some(0));
            }
        }
    }
    for detail in 9..=12 {
        for (x, z) in [(0, 0), (-1, -1)] {
            let section = pos::encode(detail, x, z);
            ask(party, format!("asks for {}", pos::describe(section)), section, Some(0));
        }
    }
    let home = pos::encode(6, 0, 0);
    ask(party, "asks for a section it has a newer copy of".to_owned(), home, Some(i64::MAX));
    ask(party, "asks for a section nobody loaded".to_owned(), pos::encode(6, 40, 40), Some(0));
    ask(party, "asks for a section too far away".to_owned(), pos::encode(6, 3000, 0), Some(0));
    ask(party, "asks for a section to be generated".to_owned(), home, None);
    party.step(OPERATOR, "cancels a request that is done", &[message(&Message::Cancel { request: 1 })]);
}

pub fn compare_updates(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), UPDATES_GROUP, updates)
}

fn command(party: &mut Party, actor: &str, command: &str) {
    party.step(actor, &format!("/{command}"), &[calcite_protocol::play::chat_command(command)]);
}

/// Real-time updates: off while the LODs build and while a glowstone (for DH's block light) and a beacon under red
/// glass go in, as how many updates those send rides on DH's save caches' clocks; then on for one player, who sees
/// the one chunk that changes after, with the beam the database holds by then.
fn updates(party: &mut Party) {
    join(party, OPERATOR);
    join(party, LISTENER);
    let quiet = SessionConfig { real_time_updates: false, synchronize_on_load: true, ..CLIENT };
    party.step(OPERATOR, "sends its config without real-time updates", &[message(&Message::SessionConfig(quiet))]);
    party.step(LISTENER, "sends its config without real-time updates", &[message(&Message::SessionConfig(quiet))]);
    party.step(OPERATOR, "asks for the overworld's key", &[request_level("minecraft:overworld")]);
    let level = overworld_key(party, OPERATOR);
    party.step_for(OPERATOR, "waits while the LODs build", &[], BUILDING);
    // No random ticks, so the grass under the glowstone keeps; the beacon beyond hearing, as it chimes every 80 ticks.
    command(party, OPERATOR, "gamerule random_tick_speed 0");
    for line in ["setblock 3 -60 3 minecraft:glowstone", "fill 40 -61 40 42 -61 42 minecraft:iron_block", "setblock 41 -60 41 minecraft:beacon", "setblock 41 -59 41 minecraft:red_stained_glass"] {
        command(party, OPERATOR, line);
    }
    party.step_for(OPERATOR, "waits for the chunks to save and settle", &[], BUILDING);
    party.step(OPERATOR, "turns real-time updates on", &[message(&Message::SessionConfig(SessionConfig { real_time_updates: true, ..quiet }))]);
    command(party, OPERATOR, "setblock 44 -60 44 minecraft:stone");
    party.step_for(OPERATOR, "waits for the update", &[], UPDATING);
    let home = pos::encode(6, 0, 0);
    party.step(OPERATOR, "asks for the changed section", &[request(1, &level, home, Some(0))]);
    party.step_for(OPERATOR, "waits for the parents", &[], UPDATING);
    party.step(OPERATOR, "asks for its parent", &[request(2, &level, pos::parent(home), Some(0))]);
    party.leave(LISTENER);
}

pub fn compare_saved(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), SAVED_GROUP, saved)
}

/// LODs from chunks on disk: the player leaves spawn, so the chunks generated around it short of full, which no load
/// ever gave DH, are saved; generation requests then read them back, as DH's generator does in `PRE_EXISTING_ONLY`.
fn saved(party: &mut Party) {
    join(party, OPERATOR);
    party.session(OPERATOR).transcript.confirm_teleports = true;
    party.step(OPERATOR, "sends its config", &[message(&Message::SessionConfig(SessionConfig { real_time_updates: false, synchronize_on_load: true, ..CLIENT }))]);
    party.step(OPERATOR, "asks for the overworld's key", &[request_level("minecraft:overworld")]);
    let level = overworld_key(party, OPERATOR);
    party.step_for(OPERATOR, "waits while the LODs build", &[], BUILDING);
    command(party, OPERATOR, "tp @s 2000 -60 2000");
    party.step_for(OPERATOR, "waits for spawn to unload and save", &[], BUILDING);
    let mut id = 1;
    for (x, z) in [(2, 0), (-3, 0), (0, 2), (0, -3), (2, 2), (-3, -3), (2, -3), (-3, 2), (3, 3)] {
        let section = pos::encode(6, x, z);
        party.step(OPERATOR, &format!("asks for {} to be generated", pos::describe(section)), &[request(id, &level, section, None)]);
        id += 1;
    }
    let parent = pos::encode(7, 1, 0);
    party.step(OPERATOR, "asks for a detail 7 section to be generated", &[request(id, &level, parent, None)]);
    party.step(OPERATOR, "asks for a read section again, to sync", &[request(id + 1, &level, pos::encode(6, 2, 0), Some(0))]);
}

/// The config file DH rewrote at startup, compared line by line.
pub fn compare_config(fabric: &std::path::Path, ours: &std::path::Path) -> Vec<String> {
    let read = |dir: &std::path::Path| std::fs::read_to_string(dir.join(CONFIG)).unwrap_or_default();
    let (theirs, mine) = (read(fabric), read(ours));
    match theirs.lines().zip(mine.lines()).enumerate().find(|(_, (left, right))| left != right) {
        Some((line, (left, right))) => vec![format!("{CONFIG} differs at line {}:\n  fabric: {left}\n  ours:   {right}", line + 1)],
        None if theirs.lines().count() != mine.lines().count() => vec![format!("{CONFIG} has {} lines on Fabric and {} here", theirs.lines().count(), mine.lines().count())],
        None => Vec::new(),
    }
}

pub fn compare_commands(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), COMMANDS_GROUP, dh_commands)
}

/// `/dh` for a level-4 operator: the tree in the commands packet, help, an entry's description, values set (the
/// session config sent again, the world generation queue started, the thread preset), and pregen without one running.
fn dh_commands(party: &mut Party) {
    join(party, OPERATOR);
    join(party, LISTENER);
    party.step(LISTENER, "sends its config", &[message(&Message::SessionConfig(CLIENT))]);
    command(party, OPERATOR, "op Listener");
    for line in [
        "dh help",
        "dh config generation.plan",
        "dh config syncOnLoad.rateLimit",
        "dh config syncOnLoad.rateLimit 30",
        "dh config generation.bounds.centerChunk.x 5",
        "dh config levelKeys.prefix \"my prefix\"",
        "dh config realTimeUpdates.enable false",
        "dh config threading.threadRunTimeRatio 0.5",
        "dh config common.threadPreset AGGRESSIVE",
    ] {
        command(party, LISTENER, line);
    }
    // DH applies a preset three seconds after it is set.
    party.step_for(LISTENER, "waits for the preset to apply", &[], Duration::from_secs(4));
    for line in [
        "dh config threading.numberOfThreads",
        "dh config generation.plan CHUNKS_ONLY",
        "dh config syncOnLoad.rateLimit 500",
        "dh pregen status",
        "dh pregen stop",
    ] {
        command(party, LISTENER, line);
    }
    party.step(LISTENER, "asks for the overworld's key", &[request_level("minecraft:overworld")]);
    party.leave(LISTENER);
}
