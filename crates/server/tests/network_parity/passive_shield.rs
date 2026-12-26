//! Passive Shield against the modpack's Fabric server (see `fabric.rs`): every kind of hit on a player with a shield in
//! either hand, raised and lowered, what it wears, a shield that breaks, and the mod's settings changed and turned off.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::Reader;
use calcite_protocol::play::{self, ItemAction};

use super::commands::run;
use super::fabric;
use super::interaction::{Sequence, single};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "passive-shield";
pub const RAISED_GROUP: &str = "passive-shield-raised";
pub const CONFIG_GROUP: &str = "passive-shield-config";
pub const OFF_GROUP: &str = "passive-shield-off";

pub const CONFIG: &str = "config/serilum/passiveshield.json";
pub const CONFIG_FILES: &[(&str, &str)] = &[(CONFIG, "{\n  \"passiveShieldPercentageDamageNegated\": 0.5,\n  \"passiveShieldTakesDurabilityDamage\": false,\n}\n")];
pub const OFF_FILES: &[(&str, &str)] = &[(CONFIG, "{\n\t\"Enable Passive Shield\": {\n\t\t\"value\": false\n\t}\n}")];

const SETTLE: Duration = Duration::from_millis(1500);
const SCENE: &[&str] = &[
    "gamerule natural_health_regeneration false",
    "gamerule mob_drops false",
    "difficulty normal",
    "effect give @s minecraft:saturation 5 9 true",
    "tp @s 0.5 -60 0.5 -90 0",
    "fill -4 -61 -3 6 -61 3 stone",
    "tick freeze",
    r#"summon husk 2.5 -60 0.5 {Tags:["front"],NoAI:1b,Silent:1b,PersistenceRequired:1b,Rotation:[90f,0f]}"#,
    r#"summon husk -1.5 -60 0.5 {Tags:["back"],NoAI:1b,Silent:1b,PersistenceRequired:1b,Rotation:[-90f,0f]}"#,
];
const RECOVER: &str = "tick step 21";
const HEAL: &str = "effect give @s minecraft:instant_health 1 9 true";
const LOOKS: &[&str] = &["data get entity @s Health", "data get entity @s equipment", "data get entity @s SelectedItem", "data get entity @s AbsorptionAmount"];
const CLEANUP: &[&str] = &["clear @s", "effect clear @s", "tick unfreeze", "kill @e[type=husk]"];

const FRONT: &str = "damage @s 8 minecraft:mob_attack by @e[tag=front,limit=1]";
const BACK: &str = "damage @s 8 minecraft:mob_attack by @e[tag=back,limit=1]";
const OFF_SHIELD: &str = "item replace entity @s weapon.offhand with minecraft:shield";
const MAIN_SHIELD: &str = "item replace entity @s weapon.mainhand with minecraft:shield";
/// Kinds that do and do not bypass shields, and amounts around the least that wears one.
const HITS: &[&str] = &[
    FRONT,
    "damage @s 2.9 minecraft:mob_attack by @e[tag=front,limit=1]",
    "damage @s 3 minecraft:mob_attack by @e[tag=front,limit=1]",
    "damage @s 7 minecraft:fall",
    "damage @s 4 minecraft:starve",
    "damage @s 5 minecraft:magic",
    "damage @s 5 minecraft:generic",
    "damage @s 5 minecraft:out_of_world",
    "damage @s 6 minecraft:cactus",
];
/// More than a player has, which the shield brings under it.
const DEADLY: &str = "damage @s 25 minecraft:generic";

const REGISTER: &str = "minecraft:register";
const LIBRARY: &str = "collective:";
/// Collective's own command, which edits and reloads the settings of the mods built on it; Calcite does without it.
pub const LIBRARY_COMMAND: &str = "collective";

/// The channels a play `minecraft:register` names on a server with Passive Shield, without those of its library,
/// Collective, which Calcite does not take part in: they carry its settings screens, not the shield. In name order, as
/// the library's channels move the others about in Fabric's hash map.
pub fn own_channels(mut packet: Reader) -> Option<Vec<String>> {
    if !fabric::runnable(GROUP) || packet.varint().is_err() || packet.utf(32767).ok()? != REGISTER {
        return None;
    }
    let names = String::from_utf8_lossy(packet.rest()).into_owned();
    let mut channels: Vec<String> = names.split('\0').filter(|name| !name.is_empty() && !name.starts_with(LIBRARY)).map(str::to_owned).collect();
    channels.sort();
    Some(channels)
}

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), GROUP, &[(OPERATOR, lowered), (OPERATOR, deadly)])
}

pub fn compare_raised(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), RAISED_GROUP, &[(OPERATOR, protected), (OPERATOR, raised), (OPERATOR, breaking)])
}

pub fn compare_settings(fabric: SocketAddr, ours: SocketAddr, group: &str) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), group, &[(OPERATOR, lowered), (OPERATOR, raised)])
}

fn step(session: &mut Session, command: &str) {
    session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
}

fn start(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SCENE);
}

/// The husks are gone from the world before it is saved.
fn end(session: &mut Session) {
    run(session, CLEANUP);
    session.step("lets the husks fall over", &[], SETTLE);
}

fn hit(session: &mut Session, blow: &str) {
    step(session, blow);
    run(session, LOOKS);
    step(session, RECOVER);
    run(session, &[HEAL]);
}

/// A shield held down: in the off hand, in the main hand, in both, and in neither.
fn lowered(session: &mut Session) {
    start(session);
    run(session, &[OFF_SHIELD]);
    for blow in HITS {
        hit(session, blow);
    }
    run(session, &["item replace entity @s weapon.offhand with air", MAIN_SHIELD]);
    hit(session, FRONT);
    run(session, &[OFF_SHIELD]);
    hit(session, FRONT);
    run(session, &["clear @s"]);
    hit(session, FRONT);
    // Any item that blocks attacks counts.
    run(session, &["item replace entity @s weapon.offhand with minecraft:stick[minecraft:blocks_attacks={},minecraft:max_damage=50,minecraft:max_stack_size=1,minecraft:damage=0]"]);
    hit(session, FRONT);
    end(session);
}

fn deadly(session: &mut Session) {
    start(session);
    run(session, &[OFF_SHIELD]);
    hit(session, DEADLY);
    end(session);
}

/// Armour, Resistance and absorption hearts, and a second, harder blow before the first wears off.
fn protected(session: &mut Session) {
    start(session);
    run(session, &[OFF_SHIELD, "item replace entity @s armor.chest with minecraft:iron_chestplate", "effect give @s minecraft:resistance infinite 1 true"]);
    hit(session, FRONT);
    run(session, &["effect clear @s", "effect give @s minecraft:absorption infinite 1 true"]);
    hit(session, FRONT);
    run(session, &["effect clear @s"]);
    step(session, "damage @s 4 minecraft:mob_attack by @e[tag=front,limit=1]");
    run(session, LOOKS);
    hit(session, "damage @s 11 minecraft:mob_attack by @e[tag=front,limit=1]");
    end(session);
}

/// Raised: a blow from the front is blocked, one from behind is not but still reduced, and magic goes past.
fn raised(session: &mut Session) {
    start(session);
    run(session, &[OFF_SHIELD]);
    let hand = Sequence::default();
    session.step("raises the shield", &[hand.use_item(1, [-90.0, 0.0])], SETTLE);
    step(session, "tick step 10");
    for blow in [FRONT, BACK, "damage @s 5 minecraft:magic", "damage @s 7 minecraft:fall"] {
        hit(session, blow);
    }
    session.step("lowers the shield", &[single(ItemAction::ReleaseUseItem)], SETTLE);
    hit(session, FRONT);
    end(session);
}

/// A worn shield breaks on the blow it takes part of, and the next blow lands whole.
fn breaking(session: &mut Session) {
    start(session);
    run(session, &["item replace entity @s weapon.offhand with minecraft:shield[minecraft:damage=334]"]);
    hit(session, FRONT);
    hit(session, FRONT);
    run(session, &["gamemode creative @s", OFF_SHIELD]);
    hit(session, "damage @s 5 minecraft:out_of_world");
    run(session, &["gamemode survival @s"]);
    end(session);
}
