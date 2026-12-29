//! What Better End changes of vanilla's world, against the modpack's Fabric server (see `fabric.rs`).
//!
//! `betterend-dragon`: the mod's pillars and exit portal in a generated End, a dragon brought back by crystals on the
//! portal, which rebuilds the pillars, and its death.
//!
//! `betterend-ground`: bone meal by hand on the mod's grounds and on the stone beside them, saplings in creative mode,
//! chorus plants on End stones and chorus nylium, water that freezes in the mod's biomes, and what pistons can't push.
//!
//! `betterend-spawn`: a spawn point of the End's own in the mod's config, and a data pack that makes another tool shears.

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play::{self, InteractRequest};

use super::commands::{run, step_ticks_at_once, step_ticks_in_phase, synced_command};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::spawned::type_id;

pub const DRAGON_GROUP: &str = "betterend-dragon";
pub const GROUND_GROUP: &str = "betterend-ground";
pub const SPAWN_GROUP: &str = "betterend-spawn";

const DRAGON: &str = "minecraft:ender_dragon";
const SETTLE: Duration = Duration::from_millis(1500);
const TRAVEL: Duration = Duration::from_secs(4);
pub const DRAGON_SETUP: &[&str] = super::dragons::SETUP;

pub fn compare(group: &str, fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let script = match group {
        DRAGON_GROUP => dragon,
        GROUND_GROUP => ground,
        _ => own_spawn,
    };
    compare_scattered_scenarios((fabric, None), (ours, None), group, &[(OPERATOR, script)])
}

/// Runs a command that has to work, so that two servers that both did nothing don't pass for the same.
fn must(session: &mut Session, command: &str, answer: &str) {
    let start = session.transcript.packets.len();
    run(session, &[command]);
    let answer: String = answer.bytes().map(|byte| format!("{byte:02x}")).collect();
    assert!(session.transcript.packets[start..].iter().any(|packet| packet.contains(&answer)), "/{command} didn't work");
}

const FILLED: &str = "commands.fill.success";
const PASSED: &str = "commands.execute.conditional.pass";

const ARRIVAL: &[&str] = &[
    "gamerule mob_drops false",
    "gamerule block_drops false",
    "gamemode creative @s",
    "difficulty normal",
    "clear @s",
    "scoreboard objectives add n dummy",
    "tick freeze",
    "execute in minecraft:the_end positioned 6 0 6 positioned over world_surface run tp @s ~ ~ ~ 135 30",
];
/// Where the crystals go: on the bedrock four blocks from the middle.
const SIDES: [[i32; 2]; 4] = [[0, -4], [4, 0], [0, 4], [-4, 0]];
const DEATH_TICKS: u64 = 205;
const RESPAWN_TICKS: u64 = 151;
const RESPAWN_STEPS: usize = 4;
const PORTAL_LOOKS: &[&str] = &[
    "data get entity @s Pos",
    "execute store result score @s n run fill -7 40 -7 7 90 7 sponge replace bedrock",
    "scoreboard players get @s n",
    "fill -7 40 -7 7 90 7 bedrock replace sponge",
    "execute if entity @e[type=minecraft:end_crystal,distance=..12]",
];

/// `tryRespawn` runs when a crystal is set down by hand, so the last one is.
fn dragon(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.mask_hatched = true;
    session.transcript.hidden_mover_kinds.push(type_id(DRAGON));
    let start = session.transcript.packets.len();
    run(session, ARRIVAL);
    session.step("arrives in the End", &[], TRAVEL);
    // Which pillar's crystal comes first depends on which chunk was ready first, so new ones take their places in order.
    run(session, &["execute as @e[type=minecraft:end_crystal,sort=nearest] at @s run summon end_crystal ~ ~ ~ {Tags:[\"ordered\"]}", "kill @e[type=minecraft:end_crystal,tag=!ordered]"]);
    session.transcript.packets.truncate(start);
    // The first dragon comes, and dies.
    step_ticks_at_once(session, 30);
    run(session, PORTAL_LOOKS);
    run(session, &["execute if entity @e[type=minecraft:ender_dragon]", "kill @e[type=minecraft:ender_dragon]"]);
    step_ticks_at_once(session, DEATH_TICKS);
    run(session, PORTAL_LOOKS);
    let mut summoned = None;
    for (index, [x, z]) in SIDES.into_iter().take(3).enumerate() {
        let crystal = format!("execute in minecraft:the_end positioned {x} 0 {z} positioned over world_surface run summon end_crystal ~ ~ ~ {{ShowBottom:0b,UUID:[I;7,24,6,{index}]}}");
        summoned = Some(synced_command(session, &crystal, SETTLE));
    }
    let summoned = summoned.expect("three crystals were summoned");
    let hand = Sequence::default();
    let [x, z] = SIDES[3];
    run(session, &["give @s end_crystal"]);
    let start = session.transcript.packets.len();
    run(session, &[&format!("execute positioned {x} 0 {z} positioned over world_surface run tp @s ~ ~ ~2 180 60")]);
    session.transcript.packets.truncate(start);
    run(session, &["data get entity @s Pos"]);
    session.step("sets the last crystal on the exit portal", &[hand.place_on_top([x, PORTAL_TOP, z])], SETTLE);
    run(session, &["execute if entity @e[type=minecraft:end_crystal,distance=..12]"]);
    for _ in 0..RESPAWN_STEPS {
        step_ticks_in_phase(session, summoned, RESPAWN_TICKS);
        run(session, &["execute if entity @e[type=minecraft:end_crystal]", "execute if entity @e[type=minecraft:ender_dragon]"]);
    }
    step_ticks_in_phase(session, summoned, 2);
    // The new pillars have crying obsidian by chance.
    run(session, &["execute store result score @s n run execute if entity @e[type=minecraft:end_crystal]", "scoreboard players get @s n"]);
    run(session, &["execute as @e[type=minecraft:end_crystal,sort=nearest] run data get entity @s Pos", "execute as @e[type=minecraft:end_crystal,sort=nearest] run data get entity @s Invulnerable"]);
    run(session, PORTAL_LOOKS);
    run(session, &["kill @e[type=minecraft:ender_dragon]"]);
    step_ticks_in_phase(session, summoned, 3);
    run(session, PORTAL_LOOKS);
    run(session, &["execute positioned 0 0 0 positioned over world_surface if block ~ ~-1 ~ dragon_egg"]);
    session.transcript.hide_system_chat = true;
    for x in (-48..=32).step_by(16) {
        for z in (-48..=32).step_by(16) {
            run(session, &[&format!("fill {x} 0 {z} {} 127 {} obsidian replace crying_obsidian", x + 15, z + 15)]);
        }
    }
}

/// The highest block of the portal's rim.
const PORTAL_TOP: i32 = 66;

const GROUNDS: [&str; 13] = [
    "end_moss",
    "rutiscus",
    "end_mycelium",
    "jungle_moss",
    "sangnum",
    "mossy_obsidian",
    "mossy_dragon_bone",
    "cave_moss",
    "chorus_nylium",
    "crystal_moss",
    "shadow_grass",
    "pink_moss",
    "amber_moss",
];
/// What bone meal turns into what lies beside it.
const SPREADS: [(&str, &str); 7] = [
    ("end_stone", "betterend:end_moss"),
    ("end_stone", "betterend:pallidium_thin"),
    ("obsidian", "betterend:mossy_obsidian"),
    ("betterend:dragon_bone_block", "betterend:mossy_dragon_bone"),
    ("netherrack", "warped_nylium"),
    ("end_stone", "betterend:end_mycelium"),
    ("end_stone", "end_stone"),
];
const SAPLINGS: [(&str, &str); 2] = [("betterend:tenanea_sapling", "betterend:pink_moss"), ("betterend:lucernia_sapling", "betterend:rutiscus")];
const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule spawn_mobs false",
    "gamerule max_block_modifications 2000000",
    "difficulty peaceful",
    "gamemode creative",
    "tp @s 0.5 -60 0.5 0 60",
    "clear",
    "tick freeze",
];
const BED: [i32; 3] = [0, -61, 3];
const BONE_MEAL: &str = "item replace entity @s weapon.mainhand with bone_meal 9";
const COUNT: &str = "data get entity @s SelectedItem.count";

fn feed(session: &mut Session, hand: &Sequence, label: &str) {
    let [x, y, z] = BED;
    // Freezing puts the levels' shared random back to its start.
    run(session, &["tick freeze", BONE_MEAL]);
    session.answered(&format!("feeds {label}"), &[hand.click(MAIN_HAND, [x, y, z], Direction::Up, [0.5, 1.0, 0.5])]);
    run(session, &[COUNT]);
}

fn ground(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, FIELD);
    let clear: &[&str] = &["fill -12 -60 -9 12 -30 15 air", "fill -12 -61 -9 12 -61 15 stone"];
    for mode in ["creative", "survival"] {
        run(session, &[&format!("gamemode {mode}")]);
        for ground in GROUNDS {
            run(session, clear);
            run(session, &[&format!("fill -5 -61 -2 5 -61 8 betterend:{ground}")]);
            feed(session, &hand, ground);
        }
        for (bare, source) in SPREADS {
            run(session, clear);
            run(session, &["setblock 0 -61 3 stone", &format!("setblock 1 -61 3 {source}"), &format!("setblock 0 -61 3 {bare}")]);
            feed(session, &hand, bare);
            let took = format!("execute if block 0 -61 3 {source}");
            if source == "betterend:end_mycelium" {
                // It isn't one of the grounds that spread.
                run(session, &[&took]);
            } else {
                must(session, &took, PASSED);
            }
        }
        run(session, clear);
        run(session, &["fill -8 -61 -5 8 -60 11 end_stone", "fill -7 -60 -4 7 -60 10 water", "tp @s 0.5 -59 0.5 0 60"]);
        feed(session, &hand, "the bed of a pond");
        run(session, &[clear[0], clear[1], "tp @s 0.5 -60 0.5 0 60", "fill 0 -61 3 0 -61 3 end_stone", "setblock 0 -60 3 water"]);
        feed(session, &hand, "a bed with no room");
    }
    run(session, &["gamemode creative"]);
    for (sapling, ground) in SAPLINGS {
        run(session, clear);
        run(session, &[&format!("fill -5 -62 -2 5 -62 8 {ground}"), "fill -5 -61 -2 5 -61 8 air", "tp @s 0.5 -61 -3.5 0 60", "setblock 0 -62 -4 stone", "setblock 0 -61 -4 air", &format!("setblock 0 -61 3 {sapling}")]);
        feed(session, &hand, sapling);
        run(session, &["fill -5 -62 -2 5 -62 8 dirt"]);
    }
    run(session, clear);
    run(session, &["fill -12 -61 -9 12 -30 15 air", "fill -12 -61 -9 12 -61 15 stone", "tp @s 0.5 -60 0.5 0 60"]);
    chorus(session);
    freezing(session);
    pistons(session);
}

fn chorus(session: &mut Session) {
    let beds = ["end_stone", "betterend:chorus_nylium", "betterend:end_moss", "betterend:flavolite", "stone"];
    run(session, &["gamemode spectator", "tp @s 0.5 -30 -20.5 0 40"]);
    for (index, bed) in beds.into_iter().enumerate() {
        let x = index as i32 * 24 - 48;
        run(session, &["tick freeze", &format!("fill {} -61 20 {} -61 24 {bed}", x - 2, x + 2), &format!("place feature chorus_plant {x} -60 22")]);
        run(session, &[&format!("setblock {x} -60 40 chorus_flower"), &format!("setblock {x} -61 40 {bed}"), &format!("setblock {x} -60 40 chorus_flower"), &format!("setblock {x} -60 50 chorus_plant"), &format!("setblock {x} -61 50 {bed}"), &format!("setblock {x} -60 50 chorus_plant[down=true]")]);
    }
    session.transcript.burst_outcomes = true;
    run(session, &["gamerule random_tick_speed 400", "tick freeze"]);
    for _ in 0..12 {
        step_ticks_at_once(session, 10);
    }
    run(session, &["gamerule random_tick_speed 0"]);
    session.transcript.burst_outcomes = false;
    must(session, "fill -60 -60 36 60 -30 44 air replace chorus_plant", FILLED);
    must(session, "fill -60 -60 15 60 -30 30 air replace chorus_plant", FILLED);
    run(session, &["fill -60 -60 15 60 -30 60 air", "fill -60 -61 15 60 -61 60 stone"]);
}

fn freezing(session: &mut Session) {
    run(session, &["fillbiome -16 -64 16 15 -40 47 betterend:ice_starfield", "fillbiome 16 -64 16 47 -40 47 minecraft:snowy_plains", "fill -16 -61 16 47 -61 47 water", "gamerule random_tick_speed 100", "tick freeze"]);
    session.transcript.burst_outcomes = true;
    for _ in 0..10 {
        step_ticks_at_once(session, 100);
    }
    session.transcript.burst_outcomes = false;
    run(session, &["gamerule random_tick_speed 0"]);
    must(session, "fill -16 -61 16 15 -61 47 stone replace betterend:emerald_ice", FILLED);
    must(session, "fill 16 -61 16 47 -61 47 stone replace ice", FILLED);
    run(session, &["fill -16 -61 16 47 -61 47 stone"]);
    // The water's last ticks run out, and the chunks are saved again without them.
    step_ticks_at_once(session, 10);
    run(session, &["fill -16 -61 16 47 -61 47 dirt"]);
}

fn pistons(session: &mut Session) {
    run(session, &["gamemode creative", "tp @s 0.5 -60 0.5 0 60", "tick freeze"]);
    for block in ["betterend:mossy_obsidian", "betterend:end_moss"] {
        run(session, &["setblock 0 -60 4 piston[facing=east]", &format!("setblock 1 -60 4 {block}"), "setblock 0 -60 3 redstone_block"]);
        step_ticks_at_once(session, 5);
        run(session, &[&format!("execute if block 2 -60 4 {block}"), "setblock 0 -60 3 air"]);
        step_ticks_at_once(session, 5);
        run(session, &["fill 0 -60 4 3 -60 4 air"]);
    }
}

const POINT: [i32; 3] = [30, 70, -20];
/// Something with durability that does nothing to a block.
const TOOL: &str = "warped_fungus_on_a_stick";

/// Gives the group's server its config and its data pack.
pub fn configure(group: &str, dir: &Path) {
    if group != SPAWN_GROUP {
        return;
    }
    let write = |path: &str, text: String| {
        let target = dir.join(path);
        fs::create_dir_all(target.parent().expect("the file is in the run folder")).expect("writable");
        fs::write(target, text).expect("writable");
    };
    let [x, y, z] = POINT;
    write("config/betterend/generator.json", serde_json::json!({"entity": {"spawn": {"has_spawn": true, "point": {"x": x, "y": y, "z": z}}}}).to_string());
    write("world/datapacks/shears/pack.mcmeta", serde_json::json!({"pack": {"description": "More shears", "min_format": 121, "max_format": 9999}}).to_string());
    write("world/datapacks/shears/data/c/tags/item/tools/shear.json", serde_json::json!({"values": [format!("minecraft:{TOOL}")]}).to_string());
}

const SHORN: [(&str, &str); 4] = [
    ("sheep", "{Sheared:1b}"),
    ("mooshroom", ""),
    ("snow_golem", "{Pumpkin:0b}"),
    ("bogged", "{sheared:1b}"),
];

fn own_spawn(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, &["gamerule random_tick_speed 0", "gamerule spawn_mobs false", "gamerule mob_drops false", "difficulty normal", "gamemode survival", "effect give @s resistance infinite 255 true", "tp @s 0.5 -60 0.5 0 40", "clear", "tick freeze"]);
    let hold = format!("item replace entity @s weapon.mainhand with {TOOL}");
    for (index, (kind, shorn)) in SHORN.into_iter().enumerate() {
        run(session, &["tick freeze", &hold, &format!("summon {kind} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,UUID:[I;7,24,7,{index}],Tags:[\"shorn\"]}}")]);
        let wanted = type_id(&format!("minecraft:{kind}"));
        let id = session.transcript.spawned.iter().rev().find(|(_, kind)| *kind == wanted).map(|(id, _)| *id).expect("the animal was summoned");
        session.answered(&format!("shears a {kind}"), &[play::interact(&InteractRequest { entity: id, hand: MAIN_HAND, location: [0.0, 0.5, 0.0], secondary: false })]);
        run(session, &[&format!("execute if entity @e[type={kind},nbt={}]", if shorn.is_empty() { "{Tags:[\"shorn\"]}" } else { shorn }), "data get entity @s SelectedItem", "kill @e[tag=shorn]", "kill @e[type=item]", "kill @e[type=cow]"]);
    }
    for (block, after) in [("pumpkin", "carved_pumpkin"), ("beehive[honey_level=5]", "beehive[honey_level=0]")] {
        run(session, &["tick freeze", &hold, &format!("setblock 0 -60 2 {block}")]);
        session.answered(&format!("shears a {block}"), &[hand.click(MAIN_HAND, [0, -60, 2], Direction::North, [0.5, 0.5, 0.0])]);
        must(session, &format!("execute if block 0 -60 2 {after}"), PASSED);
        run(session, &["data get entity @s SelectedItem", "kill @e[type=item]", "setblock 0 -60 2 air"]);
    }
    // What falls of plants that only shears take whole.
    run(session, &["attribute @s block_break_speed base set 1000"]);
    for block in ["short_grass", "oak_leaves", "vine[south=true]", "dead_bush", "betterend:dragon_tree_leaves", "tripwire[attached=true,east=true,west=true]"] {
        run(session, &["tick freeze", &hold, "setblock 0 -60 3 stone"]);
        if block.starts_with("tripwire") {
            // Cut with shears, the wire doesn't pull its hooks.
            run(session, &["setblock -2 -60 2 stone", "setblock 2 -60 2 stone", "setblock -1 -60 2 tripwire_hook[facing=east,attached=true]", "setblock 1 -60 2 tripwire_hook[facing=west,attached=true]"]);
        }
        must(session, &format!("setblock 0 -60 2 {block}"), "commands.setblock.success");
        session.answered(&format!("breaks {block}"), &[hand.start([0, -60, 2])]);
        run(session, &["execute as @e[type=item] run data get entity @s Item.id", "kill @e[type=item]", "fill -2 -60 2 2 -60 3 air"]);
    }
    let [x, y, z] = POINT;
    run(session, &["gamemode creative", "clear", "execute in minecraft:the_end run forceload add 0 -48 63 15", "setblock 0 -60 6 end_portal"]);
    session.step("waits for the End", &[], TRAVEL);
    // The dragon's fight stands still, because the levels do.
    let start = session.transcript.packets.len();
    run(session, &["tp @s 0.5 -60 6.5"]);
    session.step("goes to the End", &[], TRAVEL);
    // The packet that tells the client where the spawn is, without the chunks that come in any order.
    let told: Vec<String> = session.transcript.packets.drain(start..).filter(|packet| packet.starts_with(&spawn_packet())).collect();
    session.transcript.packets.extend(told);
    must(session, &format!("execute in minecraft:the_end if entity @s[x={x},y={},z={z},dx=0,dy=2,dz=0]", y - 1), PASSED);
    run(session, &["data get entity @s Pos"]);
    // An animal that leaves by the exit portal comes back to the same point.
    run(session, &[&format!("setblock {} {} {z} end_portal", x + 6, y - 1), &format!("summon pig {} {} {} {{NoAI:1b,Silent:1b,UUID:[I;7,24,7,9],Tags:[\"guest\"]}}", f64::from(x) + 6.5, y - 1, f64::from(z) + 0.5)]);
    // The dragon's fight takes the portal for a dragon that died; it needs the chunks around it for that.
    let start = session.transcript.packets.len();
    for _ in 0..3 {
        step_ticks_at_once(session, 25);
        session.step("waits for the arena", &[], TRAVEL);
    }
    session.transcript.packets.truncate(start);
    run(session, &["execute as @e[tag=guest] run data get entity @s Dimension", "execute as @e[tag=guest] run data get entity @s Pos", "kill @e[tag=guest]"]);
}

fn spawn_packet() -> String {
    format!("{:02x}", calcite_data::packets::play::clientbound::SET_DEFAULT_SPAWN_POSITION)
}
