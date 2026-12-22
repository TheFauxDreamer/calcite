use std::net::SocketAddr;

use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::play::MovePlayer;
use calcite_protocol::{Reader, play};

use super::join::Session;
use super::normalize::hex;
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::sight::short_view;
use super::tick::TIMINGS_MASKED;
use super::waits::STEP;

pub const MEDIC: &str = "Medic";
pub const VICTIM: &str = "Victim";
pub const REMOVED_EFFECT: &str = "remove_mob_effect";
const COMBAT_END: &str = "player_combat_end duration masked";
pub const OPERATOR_STOPS: [[f64; 2]; 2] = [[-8.5, 0.5], [-17.5, 0.5]];
pub const WATCHER_STOPS: [[f64; 2]; 1] = [[7.5, 0.5]];
const GROUND: f64 = -60.0;
pub const HURT_COOLDOWN_TICKS: u32 = 20;
const HURT_MEMORY_TICKS: u32 = 120;
const DAMAGE_STEPS: &[&str] = &[
    "attribute Victim minecraft:knockback_resistance base set 1",
    "damage Victim 3",
    "damage Nobody 1",
    "damage Victim -1",
    "damage Victim 1 minecraft:nosuch",
    "kill Nobody",
    "damage Victim 1 minecraft:magic by Operator",
    "damage Victim 1 minecraft:mob_attack at 8.5 -60 2.5",
    "effect give Victim resistance infinite 1",
    "damage Victim 4 minecraft:arrow at 3.5 -60 -2.5",
    "effect give Victim absorption infinite 0",
    "damage Victim 6 minecraft:magic",
    "effect give Victim fire_resistance infinite",
    "damage Victim 2 minecraft:in_fire",
    "gamemode creative Victim",
    "damage Victim 1",
    "damage Victim 1 minecraft:out_of_world",
    "gamemode survival Victim",
];
const BYTE_SERIALIZER: i32 = 0;
const INT_SERIALIZER: i32 = 1;
const LONG_SERIALIZER: i32 = 2;
const FLOAT_SERIALIZER: i32 = 3;
const BOOLEAN_SERIALIZER: i32 = 8;
pub const PARTICLES_SERIALIZER: i32 = 17;
const POSE_SERIALIZER: i32 = 20;
const ARM_SERIALIZER: i32 = 42;
/// Serializers that write a registry id (`ByteBufCodecs.holderRegistry`), shown as the id.
const WOLF_VARIANT_SERIALIZER: i32 = calcite_data::data_serializers::WOLF_VARIANT as i32;
const WOLF_SOUND_VARIANT_SERIALIZER: i32 = calcite_data::data_serializers::WOLF_SOUND_VARIANT as i32;
const ENTITY_EFFECT_PARTICLE: i32 = 28;
const ENTITY_DATA_END: u8 = 0xff;
const EFFECT_COMMANDS: &[&str] = &[
    "effect give @s minecraft:speed infinite 1",
    "effect give @s speed infinite",
    "effect give @s invisibility infinite 0 true",
    "effect give @s glowing infinite",
    "effect give Medic regeneration infinite 2",
    "effect give @a haste infinite 1",
    "effect give @s strength 20",
    "effect give @s strength 10 1",
    "effect give @s strength 5 1",
    "effect give @s strength 30 1",
    "effect clear @s strength",
    "effect clear @s invisibility",
    "effect clear @s jump_boost",
    "effect clear @a",
    "effect clear @a",
    "effect give @s instant_health",
    "effect give @s absorption infinite 1",
    "effect give @s health_boost infinite 2",
    "effect give @s saturation 1 3",
    "effect give @s bad_omen infinite",
    "effect give @s nosuch",
    "effect give Nobody speed",
    "effect give @s speed 1000001",
    "effect give @s speed 10 256",
    "effect clear Medic speed",
    "effect clear",
    "effect clear",
];

pub fn compare_effects(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), "combat-effects", give_and_clear)
}

pub fn compare_damage(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), "combat-damage", hurt_and_kill)
}

pub fn command(party: &mut Party<'_>, actor: &str, commands: &[&str]) {
    let packets: Vec<Vec<u8>> = commands.iter().map(|command| play::chat_command(command)).collect();
    party.step_awaiting(actor, &format!("/{}", commands.join(" | ")), &packets, answered);
}

fn answered(_: &str) -> bool {
    true
}

pub fn creep(party: &mut Party<'_>, walker: &str, stops: &[[f64; 2]]) {
    party.step(walker, "sneaks", &[play::player_input(true), play::client_tick_end()]);
    for &[x, z] in stops {
        let movement = MovePlayer {
            position: Some([x, GROUND, z]),
            rotation: None,
            on_ground: true,
            horizontal_collision: false,
        };
        party.step(walker, &format!("creeps to {x} {z}"), &[play::move_player(&movement), play::client_tick_end()]);
    }
    party.step(walker, "stands up", &[play::player_input(false), play::client_tick_end()]);
}

fn give_and_clear(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.step(OPERATOR, "shortens view", &[short_view()]);
    command(party, OPERATOR, &["gamerule natural_health_regeneration false"]);
    creep(party, OPERATOR, &OPERATOR_STOPS);
    party.join(MEDIC);
    party.step(MEDIC, "shortens view", &[short_view()]);
    creep(party, MEDIC, &WATCHER_STOPS);
    for line in EFFECT_COMMANDS {
        command(party, OPERATOR, &[line]);
    }
    party.leave(MEDIC);
}

fn hurt_and_kill(party: &mut Party<'_>) {
    party.join(OPERATOR);
    party.step(OPERATOR, "shortens view", &[short_view()]);
    command(party, OPERATOR, &["gamerule natural_health_regeneration false"]);
    creep(party, OPERATOR, &OPERATOR_STOPS);
    party.join(VICTIM);
    party.step(VICTIM, "shortens view", &[short_view()]);
    creep(party, VICTIM, &WATCHER_STOPS);
    command(party, OPERATOR, &["difficulty normal"]);
    for step in DAMAGE_STEPS {
        command(party, OPERATOR, &[step]);
        if step.starts_with("damage Victim") {
            sprint(party, HURT_COOLDOWN_TICKS);
        }
    }
    command(party, OPERATOR, &["damage Victim 1 minecraft:magic by Operator"]);
    command(party, OPERATOR, &["kill Victim"]);
    command(party, OPERATOR, &["damage Victim 1"]);
    sprint(party, HURT_MEMORY_TICKS);
    party.leave(VICTIM);
}

pub fn sprint(party: &mut Party<'_>, ticks: u32) {
    let command = format!("tick sprint {ticks}");
    party.step_awaiting(OPERATOR, &format!("/{command}"), &[play::chat_command(&command)], sprint_report);
}

pub fn sprinted(session: &mut Session, ticks: u32) {
    let command = format!("tick sprint {ticks}");
    session.awaiting(&format!("/{command}"), &[play::chat_command(&command)], sprint_report, STEP);
}

pub fn forgotten(session: &mut Session) {
    session.awaiting("waits until the fight is forgotten", &[], combat_ended, STEP);
}

fn combat_ended(entry: &str) -> bool {
    entry == COMBAT_END
}

fn sprint_report(entry: &str) -> bool {
    entry.starts_with(TIMINGS_MASKED)
}

pub fn handles(id: i32) -> bool {
    [
        play_out::UPDATE_MOB_EFFECT,
        play_out::REMOVE_MOB_EFFECT,
        play_out::DAMAGE_EVENT,
        play_out::HURT_ANIMATION,
        play_out::PLAYER_COMBAT_KILL,
        play_out::PLAYER_COMBAT_END,
    ]
    .contains(&id)
}

pub fn shown(id: i32, mut reader: Reader) -> String {
    if id == play_out::PLAYER_COMBAT_END {
        return COMBAT_END.to_owned();
    }
    reader.varint().expect("entity id");
    match id {
        play_out::REMOVE_MOB_EFFECT => format!("{REMOVED_EFFECT} {}", hex(reader.rest())),
        play_out::DAMAGE_EVENT => {
            let kind = reader.varint().expect("damage type");
            let cause = reader.varint().expect("cause") != 0;
            let direct = reader.varint().expect("direct") != 0;
            format!("damage_event type {kind} cause {cause} direct {direct} position {}", hex(reader.rest()))
        }
        _ => format!("{id:02x} own entity {}", hex(reader.rest())),
    }
}

pub fn particle_list(reader: &mut Reader) -> Option<String> {
    let count = reader.varint().ok()?;
    let mut particles = Vec::new();
    for _ in 0..count {
        let kind = reader.varint().ok()?;
        let color = if kind == ENTITY_EFFECT_PARTICLE { Some(reader.i32().ok()?) } else { None };
        particles.push(format!("{kind}:{color:?}"));
    }
    particles.sort();
    Some(format!("particles [{}]", particles.join(",")))
}

pub fn entity_data(rest: &[u8]) -> String {
    let mut reader = Reader::new(rest);
    let mut entries = Vec::new();
    loop {
        let Ok(index) = reader.u8() else {
            return hex(rest);
        };
        if index == ENTITY_DATA_END {
            return entries.join(" ");
        }
        let value = match reader.varint() {
            Ok(PARTICLES_SERIALIZER) => particle_list(&mut reader),
            Ok(BYTE_SERIALIZER | BOOLEAN_SERIALIZER) => reader.u8().ok().map(|value| format!("{value:02x}")),
            Ok(FLOAT_SERIALIZER) => reader.f32().ok().map(|value| format!("{value}")),
            Ok(INT_SERIALIZER | POSE_SERIALIZER | ARM_SERIALIZER | WOLF_VARIANT_SERIALIZER | WOLF_SOUND_VARIANT_SERIALIZER) => reader.varint().ok().map(|value| format!("{value}")),
            Ok(LONG_SERIALIZER) => reader.varlong().ok().map(|value| format!("{value}")),
            _ => None,
        };
        let Some(value) = value else {
            return hex(rest);
        };
        entries.push(format!("{index}={value}"));
    }
}
