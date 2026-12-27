//! Firing every weapon from every aircraft that takes it.

use std::net::SocketAddr;

use super::aircraft::{CONFIG, END, SETTLE, change_seat, look, payload, start, summon};
use super::boats::use_on;
use super::commands::{run, step_ticks_at_once, step_ticks_in_phase};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::stepping::synced_step;
use super::waits::STEP;

pub const WEAPONS_GROUP: &str = "aircraft-weapons";
pub const DESTRUCTIVE_GROUP: &str = "aircraft-destructive";
pub const DESTRUCTIVE_FILES: &[(&str, &str)] = &[(
    CONFIG,
    r#"{"version": 1, "weaponsAreDestructive": true, "rotaryCannonDamage": 2.5, "heavyCrossBowVelocity": 1.5, "gunpowderAmmunition": {"minecraft:gunpowder": 10, "minecraft:sugar": 25}, "bombBayAmmunition": {"minecraft:tnt": 100, "minecraft:egg": 20, "minecraft:creeper_head": 20, "minecraft:gravel": 20}, "bombBayEntity": {"minecraft:egg": "minecraft:oak_boat", "minecraft:creeper_head": "armor_stand", "minecraft:gravel": "minecraft:nothing"}}"#,
)];

const WEAPONS: [&str; 4] = ["rotary_cannon", "heavy_crossbow", "bomb_bay", "telescope"];
/// Each aircraft with its weapon slots.
const MOUNTS: [(&str, &[i32]); 6] = [("airship", &[0]), ("bamboo_hopper", &[2, 3]), ("biplane", &[1]), ("gyrodyne", &[0]), ("quadrocopter", &[1]), ("warship", &[3, 8])];
const SHOTS: &[&str] = &["Pos", "Motion", "Rotation", "Owner", "pickup", "weapon", "item", "fuse", "acceleration_power", "damage"];
const CLEAR: &str = "kill @e[type=!player]";
const HOME: &str = "tp @s 0.5 -60 0.5 270 0";
/// Where a blast does not push the player out of their chunk section, which would change who the next one hits first.
const ASIDE: &str = "tp @s 11.5 -60 7.5 90 0";

fn fire(slot: i32, index: i32, direction: [f32; 3]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend(slot.to_be_bytes());
    data.extend(index.to_be_bytes());
    direction.iter().for_each(|axis| data.extend(axis.to_be_bytes()));
    payload("fire", &data)
}

fn look_at_shots(session: &mut Session) {
    for key in SHOTS {
        run(session, &[&format!("execute as @e[type=!player,tag=!ship,type=!item] run data get entity @s {key}")]);
    }
}

fn board(session: &mut Session, kind: &str, rest: &str) -> i32 {
    let ship = summon(session, kind, "4.5 -56 0.5", rest);
    session.transcript.flown.push(ship);
    session.step("gets aboard", &[use_on(ship, false)], SETTLE);
    ship
}

fn ashore(session: &mut Session) {
    run(session, &["ride @s dismount", CLEAR, HOME]);
}

fn mounts(session: &mut Session) {
    start(session);
    // Held up, so an aircraft that is not flown stays where it is.
    run(session, &["fill 2 -57 -3 8 -57 4 barrier"]);
    for (kind, slots) in MOUNTS {
        for weapon in WEAPONS {
            for slot in slots {
                board(session, kind, &format!(r#",Rotation:[30f,0f],Inventory:[{{Slot:{slot}b,id:"immersive_aircraft:{weapon}",count:1}},{{Slot:15b,id:"minecraft:gunpowder",count:2}},{{Slot:16b,id:"minecraft:arrow",count:2}},{{Slot:17b,id:"minecraft:tnt",count:2}}]"#));
                for index in [-1, 0, 1, 2, 4] {
                    session.step(&format!("fires {kind} {weapon} {slot} {index}"), &[fire(*slot, index, [0.6, 0.1, 0.8])], STEP);
                }
                look_at_shots(session);
                look(session, &["Inventory"]);
                ashore(session);
            }
        }
    }
    run(session, &["fill 2 -57 -3 8 -57 4 air"]);
    run(session, END);
}

/// Running out, creative, the turret, someone else's weapon, and what the shots do when they land.
fn ammunition(session: &mut Session) {
    start(session);
    run(session, &["fill 2 -57 -3 8 -57 4 barrier"]);
    for (weapon, ammo) in [("rotary_cannon", "gunpowder"), ("heavy_crossbow", "spectral_arrow"), ("bomb_bay", "tnt")] {
        board(session, "biplane", &format!(r#",Inventory:[{{Slot:1b,id:"immersive_aircraft:{weapon}",count:1}},{{Slot:9b,id:"minecraft:{ammo}",count:1}}]"#));
        for shot in 0..12 {
            session.step(&format!("fires the {weapon} ({shot})"), &[fire(1, 0, [0.0, 0.2, 1.0])], STEP);
        }
        look(session, &["Inventory"]);
        run(session, &["execute if entity @e[type=!player,tag=!ship]", "gamemode creative"]);
        session.step("fires in creative", &[fire(1, 0, [0.0, 0.2, 1.0])], STEP);
        look_at_shots(session);
        run(session, &["gamemode survival"]);
        ashore(session);
    }
    let ship = board(session, "warship", r#",Inventory:[{Slot:3b,id:"immersive_aircraft:heavy_crossbow",count:1},{Slot:40b,id:"minecraft:tipped_arrow",count:3,components:{"minecraft:potion_contents":{potion:"minecraft:poison"}}}]"#);
    for (slot, index) in [(-1, -1), (3, 0)] {
        session.step(&format!("the pilot fires {slot} {index}"), &[fire(slot, index, [0.0, 0.0, 1.0])], STEP);
    }
    // The turret eases round to its gunner.
    session.step("sits at the turret", &[change_seat(ship, 1)], SETTLE * 6);
    for (slot, index) in [(3, 0), (-1, 0), (-1, -1), (-1, -1)] {
        session.step(&format!("the gunner fires {slot} {index}"), &[fire(slot, index, [0.3, 0.1, 1.0])], STEP);
    }
    look_at_shots(session);
    look(session, &["Inventory"]);
    session.step("fires at nothing in particular", &[fire(-1, -1, [0.0, 0.0, 0.0])], STEP);
    ashore(session);
    run(session, &["fill 2 -57 -3 8 -57 4 air"]);
    run(session, END);
}

/// What bullets, bolts and bombs do to whom they hit and to the ground.
fn landing(session: &mut Session) {
    start(session);
    run(session, &["fill 2 -57 -3 8 -57 4 barrier"]);
    for (weapon, ammo, direction) in [("rotary_cannon", "gunpowder", [0.0, -0.35, 1.0]), ("heavy_crossbow", "arrow", [0.0, -0.4, 1.0]), ("bomb_bay", "tnt", [0.0, 1.0, 0.0])] {
        run(session, &[r#"summon iron_golem 5.5 -60 13.5 {NoAI:1b,Silent:1b,Tags:["target"]}"#, r#"summon iron_golem 3.5 -60 13.5 {NoAI:1b,Silent:1b,Tags:["target"]}"#]);
        step_ticks_at_once(session, 1);
        board(session, "biplane", &format!(r#",Inventory:[{{Slot:1b,id:"immersive_aircraft:{weapon}",count:1}},{{Slot:9b,id:"minecraft:{ammo}",count:2}}]"#));
        let fired = synced_step(session, &format!("fires the {weapon}"), &[fire(1, 0, direction), fire(1, 1, direction)], STEP);
        run(session, &["ride @s dismount", "kill @e[tag=ship]", ASIDE, "fill 2 -57 -3 8 -57 4 air"]);
        for steps in [1, 4, 30, 60] {
            step_ticks_in_phase(session, fired, steps);
            look_at_shots(session);
            run(session, &["execute as @e[tag=target] run data get entity @s Health"]);
        }
        run(session, &[CLEAR, HOME, "fill 0 -63 -8 12 -62 16 dirt", "fill 0 -61 -8 12 -61 16 grass_block", "fill 2 -57 -3 8 -57 4 barrier"]);
    }
    run(session, &["fill 2 -57 -3 8 -57 4 air", "effect give @s instant_health 1 9"]);
    run(session, END);
}

pub fn compare_weapons(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), WEAPONS_GROUP, &[(OPERATOR, mounts)])
}

pub const SHOTS_GROUP: &str = "aircraft-shots";

pub fn compare_shots(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), SHOTS_GROUP, &[(OPERATOR, ammunition), (OPERATOR, landing)])
}

fn odd_bombs(session: &mut Session) {
    start(session);
    run(session, &["fill 2 -57 -3 8 -57 4 barrier"]);
    for bomb in ["egg", "creeper_head", "sugar"] {
        let weapon = if bomb == "sugar" { "rotary_cannon" } else { "bomb_bay" };
        board(session, "quadrocopter", &format!(r#",Inventory:[{{Slot:1b,id:"immersive_aircraft:{weapon}",count:1}},{{Slot:4b,id:"minecraft:{bomb}",count:3}}]"#));
        for _ in 0..4 {
            session.step(&format!("fires {bomb}"), &[fire(1, 0, [0.0, 1.0, 0.0])], STEP);
        }
        look_at_shots(session);
        look(session, &["Inventory"]);
        ashore(session);
    }
    run(session, END);
}

pub fn compare_destructive(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), DESTRUCTIVE_GROUP, &[(OPERATOR, landing), (OPERATOR, odd_bombs)])
}
