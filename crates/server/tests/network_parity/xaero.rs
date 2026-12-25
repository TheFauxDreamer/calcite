//! Xaero's Minimap and World Map, with the XaeroLib both carry, against the modpack's Fabric server (see `fabric.rs`):
//! what a player gets on joining and entering a level, the handshakes, the server config profiles an operator edits
//! from the client, and players tracked on each other's maps. The client plays the mods' client: it sends what they
//! send.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::packets::play::serverbound;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::{play, write_utf, write_varint};

use super::boats::run;
use super::combat::command;
use super::join::Session;
use super::players::OPERATOR;
use super::party::{Party, compare_parties};
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "xaero";
pub const TRACKING_GROUP: &str = "xaero-tracking";
/// The world's map id, which the mods otherwise pick at random the first time a player joins.
pub const FILES: &[(&str, &str)] = &[("world/xaeromap.txt", "id:20261221")];
/// With everyone tracking everyone, which only `common.cfg` turns on.
pub const TRACKING_FILES: &[(&str, &str)] = &[("world/xaeromap.txt", "id:20261221"), ("config/xaero/lib/common.cfg", "everyone_tracks_everyone = true\n")];
/// The files the mods write at startup and as profiles change.
pub const CONFIGS: &[&str] = &[
    "config/xaero/minimap/server_profiles/entity_radar_categories/default.cfg.json",
    "config/xaero/minimap/server_profiles/info_display_config/default.cfg.txt",
    "config/xaero/minimap/server_profiles/strict.cfg",
    "config/xaero/lib/common.cfg",
    "config/xaero/lib/server_profiles/default.cfg",
    "config/xaero/minimap/common.cfg",
    "config/xaero/minimap/server_profiles/default.cfg",
    "config/xaero/world-map/common.cfg",
    "config/xaero/world-map/server_profiles/default.cfg",
];

/// A player who is not an operator.
const MAPPER: &str = "Mapper";
/// A player tracked on the others' maps, whose client has only the world map.
const TRACKED: &str = "Tracked";
const LIB: &str = "xaerolib:main";
const MINIMAP: &str = "xaerominimap:main";
const WORLD_MAP: &str = "xaeroworldmap:main";
const QUIET: Duration = Duration::from_millis(600);

/// XaeroLib's packet indices, in the order `PacketRegister` and `ConfigPacketRegister` give them.
const CONFIG_CHANNEL: u8 = 2;
const PROFILE_EDIT: u8 = 4;
const PROFILE_INFO: u8 = 5;
const PROFILE_REQUEST: u8 = 6;
const PROFILE_DELETE: u8 = 7;
const PROFILE_CREATE: u8 = 8;
const DEFAULT: &str = "default";
/// `ServerboundClientCommandPacket.Action.PERFORM_RESPAWN`.
const PERFORM_RESPAWN: i32 = 0;

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios(
        (fabric, None),
        (ours, None),
        GROUP,
        &[(OPERATOR, joins), (MAPPER, joins), (MAPPER, refused), (OPERATOR, edits), (OPERATOR, respawns), (OPERATOR, deops)],
    )
}

/// Players on each other's maps: the operator's client has both map mods, the other's only the world map, which then
/// tracks players for it. Positions are resent every quarter second of wall time, so repeats are folded and players
/// are moved by teleport, which gives every resend the same bytes on both servers.
pub fn compare_tracking(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), TRACKING_GROUP, tracking)
}

fn tracking(party: &mut Party) {
    party.join(OPERATOR);
    party.join(TRACKED);
    for name in [OPERATOR, TRACKED] {
        party.session(name).transcript.folded_payloads = vec![MINIMAP, WORLD_MAP];
    }
    party.step(OPERATOR, "shakes hands", &[handshake(MINIMAP), handshake(WORLD_MAP)]);
    party.step(TRACKED, "shakes hands with the world map", &[handshake(WORLD_MAP)]);
    party.step_for(OPERATOR, "waits", &[], QUIET);
    command(party, OPERATOR, &["tp Tracked 8.5 -60 8.5"]);
    party.step_for(OPERATOR, "waits", &[], QUIET);
    command(party, OPERATOR, &["tp @s 3.5 -60 -2.5"]);
    party.step_for(OPERATOR, "waits", &[], QUIET);
    party.leave(TRACKED);
    party.step_for(OPERATOR, "waits", &[], QUIET);
}

/// A serverbound custom payload, as the client mods send it.
fn payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, serverbound::CUSTOM_PAYLOAD);
    write_utf(&mut packet, channel, 32767).expect("short channel");
    packet.extend_from_slice(data);
    packet
}

fn text(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

fn compound(fields: Vec<(&str, Tag)>) -> Compound {
    fields.into_iter().map(|(key, tag)| (key.to_owned(), tag)).collect()
}

/// A XaeroLib packet: its index, then its NBT as `FriendlyByteBuf.writeNbt` writes it.
fn lib(index: u8, fields: Vec<(&str, Tag)>) -> Vec<u8> {
    let mut data = vec![index];
    calcite_nbt::write_any(Some(&Tag::Compound(compound(fields)).into_java_order()), &mut data);
    payload(LIB, &data)
}

/// Which channel the packets after it are about.
fn channel(id: &str) -> Vec<u8> {
    lib(CONFIG_CHANNEL, vec![("c", text(id))])
}

fn request(profile: &str) -> Vec<u8> {
    lib(PROFILE_REQUEST, vec![("i", text(profile))])
}

/// `ConfigProfileEditPacket` as the editor sends it: the options to change, an empty compound for "no value".
fn edit(profile: &str, options: Vec<(&str, Tag)>) -> Vec<u8> {
    lib(PROFILE_EDIT, vec![("o", Tag::Compound(compound(options))), ("i", text(profile))])
}

/// `ConfigProfileInfoPacket` as the editor sends it: renames, and maybe a new default enforced profile.
fn info(renames: &[(&str, &str)], default: Option<&str>) -> Vec<u8> {
    let entries = renames.iter().map(|(id, name)| Tag::Compound(compound(vec![("i", text(id)), ("n", text(name))]))).collect();
    let mut fields = vec![("e", Tag::List(entries)), ("r", Tag::Byte(0))];
    if let Some(default) = default {
        fields.push(("d", text(default)));
    }
    lib(PROFILE_INFO, fields)
}

fn create(profile: &str, name: &str, copied: &str) -> Vec<u8> {
    lib(PROFILE_CREATE, vec![("i", text(profile)), ("n", text(name)), ("c", text(copied))])
}

fn delete(profile: &str) -> Vec<u8> {
    lib(PROFILE_DELETE, vec![("i", text(profile))])
}

/// The handshake both map mods answer the server's with: their network version, 3.
fn handshake(channel: &str) -> Vec<u8> {
    payload(channel, &[1, 0, 0, 0, 3])
}

/// A radar category as the client's editor sends it, with a sub-category, unsorted lists and every kind of setting.
fn radar_categories() -> Tag {
    let sub = compound(vec![
        ("n", text("gui.xaero_entity_category_hostile")),
        ("p", Tag::Byte(1)),
        ("v", Tag::Compound(compound(vec![("displayed", Tag::Byte(0)), ("dotSize", Tag::Int(3)), ("iconScale", Tag::Double(1.5))]))),
        ("s", Tag::List(Vec::new())),
        ("h", text("hostile")),
        ("i", Tag::Byte(0)),
        ("m", text("ALL_BUT")),
        ("l", Tag::List(vec![text("minecraft:zombie"), text("minecraft:creeper")])),
        ("e", Tag::List(vec![text("minecraft:wither")])),
    ]);
    Tag::Compound(compound(vec![
        ("n", text("gui.xaero_entity_category_root")),
        ("p", Tag::Byte(1)),
        ("v", Tag::Compound(compound(vec![("heightLimit", Tag::Int(20)), ("<&>", Tag::Byte(1))]))),
        ("s", Tag::List(vec![Tag::Compound(sub)])),
        ("h", text("anything")),
        ("i", Tag::Byte(1)),
        ("m", text("ONLY")),
        ("l", Tag::List(Vec::new())),
        ("e", Tag::List(Vec::new())),
    ]))
}

fn info_displays() -> Tag {
    let coordinates = compound(vec![("s", text("1")), ("t", Tag::Int(15))]);
    let biome = compound(vec![("b", Tag::Int(4))]);
    Tag::Compound(compound(vec![
        ("o", Tag::List(vec![text("coords"), text("biome"), text("clock")])),
        ("c", Tag::Compound(compound(vec![("coords", Tag::Compound(coordinates)), ("biome", Tag::Compound(biome))]))),
    ]))
}

fn joins(session: &mut Session) {
    session.step("stays", &[], QUIET);
}

/// A player who may not edit profiles: the server ignores what they send. (Fabric lets such a player create a profile,
/// which the port does not: see the crate's docs.)
fn refused(session: &mut Session) {
    session.step("shakes hands", &[handshake(MINIMAP), handshake(WORLD_MAP)], QUIET);
    session.step("tries to edit", &[channel(MINIMAP), request(DEFAULT), edit(DEFAULT, vec![("display_radar", Tag::Byte(0))]), delete(DEFAULT)], QUIET);
}

fn edits(session: &mut Session) {
    session.step("shakes hands", &[handshake(MINIMAP), handshake(WORLD_MAP)], QUIET);
    session.step("asks for the minimap's default profile", &[channel(MINIMAP), request(DEFAULT)], QUIET);
    session.step(
        "edits it",
        &[edit(
            DEFAULT,
            vec![
                ("minimap_cave_mode_allowed", Tag::Byte(0)),
                ("display_radar", Tag::Byte(0)),
                ("minimap_zoom", Tag::Int(3)),
                ("minimap_cave_mode_allowed_dimensions", Tag::List(vec![text("the_nether"), text("minecraft:overworld")])),
                ("radar_name_scale", Tag::Double(2.25)),
                ("default_waypoint_teleport_format", text("/tp {x} {y} {z}")),
                ("entity_radar_categories", radar_categories()),
                ("info_display_config", info_displays()),
                ("no_such_option", Tag::Int(1)),
                ("minimap_size", text("big")),
            ],
        )],
        QUIET,
    );
    session.step("asks for it again", &[request(DEFAULT)], QUIET);
    session.step("clears a value and sets a bad one", &[edit(DEFAULT, vec![("minimap_zoom", Tag::Compound(Compound::new())), ("minimap_opacity", Tag::Int(5))])], QUIET);
    session.step("copies it", &[create("strict", "Strict", DEFAULT)], QUIET);
    session.step("renames the copy and enforces it", &[info(&[("strict", "Very strict"), ("nope", "Nope"), ("", "Blank")], Some("strict"))], QUIET);
    session.step("edits the copy", &[edit("strict", vec![("display_radar", Tag::Byte(1)), ("minimap_frame", Tag::Int(2))])], QUIET);
    session.step("deletes the copy", &[delete("strict")], QUIET);
    session.step("deletes the default", &[delete(DEFAULT)], QUIET);
    session.step("asks for a missing profile", &[request("missing"), edit("missing", vec![("display_radar", Tag::Byte(1))])], QUIET);
    session.step("turns to the world map", &[channel(WORLD_MAP), request(DEFAULT), edit(DEFAULT, vec![("cave_mode_allowed_dimensions", Tag::List(vec![text("minecraft:the_end")]))])], QUIET);
    session.step("turns to an unknown channel", &[channel("xaero:nothing"), request(DEFAULT)], QUIET);
}

/// Dying and coming back sends the level info again, and with it each map's handshake, rules and map id.
fn respawns(session: &mut Session) {
    session.step("shakes hands", &[handshake(MINIMAP), handshake(WORLD_MAP)], QUIET);
    run(session, "kill @s");
    session.step("respawns", &[play::client_command(PERFORM_RESPAWN)], QUIET);
}

/// Losing operator status takes the profiles away on the next tick.
fn deops(session: &mut Session) {
    session.step("shakes hands", &[handshake(MINIMAP), handshake(WORLD_MAP)], QUIET);
    // By name: `@s` could be any entity, which `/deop` refuses ("Only players may be affected…").
    run(session, "deop Operator");
    session.step("waits a tick", &[], QUIET);
    session.step("asks for the profile", &[channel(MINIMAP), request(DEFAULT)], QUIET);
}
