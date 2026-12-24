//! Distant Horizons against the modpack's Fabric server (see `fabric.rs`): the client plays the mod's client on
//! `distant_horizons:msg`. Milestone 1 of `docs/DH-SERVER-PLAN.md`: the session config, level keys, close reasons.

use std::net::SocketAddr;

use calcite_data::packets::play::serverbound;
use calcite_mod_distant_horizons::protocol::{CHANNEL, Decoded, GeneratorPlan, Message, SessionConfig};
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

/// The mod's messages, read, with the server's clock masked.
fn view(_: &mut Vec<u128>, channel: &str, data: &[u8]) -> Option<String> {
    if channel != CHANNEL {
        return None;
    }
    Some(match Message::decode(data) {
        Decoded::Message(Message::LevelInit { dimension, server_key, level_key, .. }) => format!("dh level_init {dimension} server key {server_key:?} level key {level_key}"),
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
}
