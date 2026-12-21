//! ShulkerBoxTooltip's server side against the modpack's Fabric server (see `fabric.rs`): the handshake, ender chest
//! updates as they change, on request and debounced to one a second, refused protocol versions, and the settings that
//! turn parts of it off. The client plays the mod's client: it sends what the client mod sends.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::packets::play::serverbound;
use calcite_protocol::{write_utf, write_varint};

use super::boats::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "shulker-box-tooltip";
pub const PASSIVE_GROUP: &str = "shulker-box-tooltip-passive";
pub const NONE_GROUP: &str = "shulker-box-tooltip-none";
pub const OFF_GROUP: &str = "shulker-box-tooltip-off";
/// The settings file, which both servers rewrite at startup.
pub const CONFIG: &str = "config/shulkerboxtooltip.json5";
pub const PASSIVE_FILES: &[(&str, &str)] = &[(CONFIG, "{\"server\": {\"enderChestSyncType\": \"PASSIVE\"}}")];
pub const NONE_FILES: &[(&str, &str)] = &[(CONFIG, "{\"server\": {\"enderChestSyncType\": \"NONE\"}, preview: {theme: 'VANILLA', defaultMaxRowSize: 12,},}")];
pub const OFF_FILES: &[(&str, &str)] = &[(CONFIG, "{\"server\": {\"clientIntegration\": false}}")];

const HANDSHAKE: &str = "shulkerboxtooltip:c2s_handshake";
const REQUEST: &str = "shulkerboxtooltip:ec_update_req";
const CURRENT: [u8; 8] = [0, 0, 0, 2, 0, 0, 0, 0];
const NEWER: [u8; 8] = [0, 0, 0, 3, 0, 0, 0, 1];
/// Long enough for an update held back by the one-second debounce to arrive.
const DEBOUNCE_WAIT: Duration = Duration::from_millis(1600);
const QUIET: Duration = Duration::from_millis(500);

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), GROUP, &[(OPERATOR, previews), (OPERATOR, newer_client), (OPERATOR, short_handshake)])
}

/// The same session on a server with other settings: what the handshake and requests get there.
pub fn compare_settings(fabric: SocketAddr, ours: SocketAddr, group: &str) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), group, &[(OPERATOR, settings)])
}

/// A serverbound custom payload, as the client mod sends it.
fn payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, serverbound::CUSTOM_PAYLOAD);
    write_utf(&mut packet, channel, 32767).expect("short channel");
    packet.extend_from_slice(data);
    packet
}

fn previews(session: &mut Session) {
    session.step("shakes hands", &[payload(HANDSHAKE, &CURRENT)], QUIET);
    run(session, "item replace entity @s enderchest.0 with minecraft:diamond 5");
    session.step("waits out the second", &[], DEBOUNCE_WAIT);
    // Two changes within a second: the first goes out at once, the second after the second is up.
    run(session, "item replace entity @s enderchest.1 with minecraft:shulker_box[minecraft:custom_name='Box']");
    run(session, "item replace entity @s enderchest.26 with minecraft:stone 3");
    session.step("waits out the second", &[], DEBOUNCE_WAIT);
    session.step("asks for the ender chest", &[payload(REQUEST, &[])], QUIET);
    run(session, "item replace entity @s enderchest.0 with minecraft:air");
    session.step("waits out the second", &[], DEBOUNCE_WAIT);
    run(session, "clear @s");
}

/// A client with a newer major version is turned away: the channel is unregistered for it, so a later handshake goes
/// unanswered, while requests for the ender chest still are.
fn newer_client(session: &mut Session) {
    session.step("offers protocol 3.1", &[payload(HANDSHAKE, &NEWER)], QUIET);
    session.step("offers protocol 2.0 after", &[payload(HANDSHAKE, &CURRENT)], QUIET);
    session.step("asks for the ender chest", &[payload(REQUEST, &[])], QUIET);
    run(session, "item replace entity @s enderchest.3 with minecraft:apple");
    session.step("waits out the second", &[], DEBOUNCE_WAIT);
}

fn short_handshake(session: &mut Session) {
    session.step("sends half a version", &[payload(HANDSHAKE, &CURRENT[..4])], QUIET);
    session.step("offers protocol 2.0 after", &[payload(HANDSHAKE, &CURRENT)], QUIET);
}

fn settings(session: &mut Session) {
    session.step("shakes hands", &[payload(HANDSHAKE, &CURRENT)], QUIET);
    run(session, "item replace entity @s enderchest.0 with minecraft:diamond 5");
    session.step("waits out the second", &[], DEBOUNCE_WAIT);
    session.step("asks for the ender chest", &[payload(REQUEST, &[])], QUIET);
}
