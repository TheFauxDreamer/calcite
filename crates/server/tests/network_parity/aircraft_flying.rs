//! Aircraft no player flies, the fuel they burn, and what hurts them.

use std::net::SocketAddr;

use calcite_protocol::play;

use super::aircraft::{END, FLIGHT, KINDS, SETTLE, STATE, look, start, summon};
use super::boats::use_on;
use super::commands::{run, step_ticks_at_once, step_ticks_in_phase, synced_command};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::{Script, compare_scattered_scenarios};
use super::sight::punch;
use super::waits::STEP;

pub const DRIFT_GROUP: &str = "aircraft-drift";
pub const FUEL_GROUP: &str = "aircraft-fuel";
pub const DAMAGE_GROUP: &str = "aircraft-damage";

const RIDER: &str = r#"summon cow 4.5 -40 0.5 {NoAI:1b,Silent:1b,Tags:["mate"],UUID:[I;7,3,1,1]}"#;
/// Another one, as killing a creature keeps its UUID taken until it has died.
fn rider(session: &Session) -> String {
    RIDER.replace("7,3,1,1", &format!("7,3,1,{}", session.transcript.spawned.len()))
}

const BOARD_RIDER: &str = "ride @e[tag=mate,limit=1] mount @e[tag=ship,limit=1]";
const CLEAR: &str = "kill @e[type=!player]";

fn ticks(session: &mut Session, steps: &[u64]) {
    for step in steps {
        step_ticks_at_once(session, *step);
        look(session, FLIGHT);
    }
}

fn drifting(session: &mut Session) {
    start(session);
    for kind in KINDS {
        summon(session, kind, "4.5 -40 0.5", ",Motion:[0.3d,0.2d,-0.1d],Rotation:[30f,10f]");
        ticks(session, &[1, 1, 1, 10]);
        let rider = rider(session);
        run(session, &[&rider, BOARD_RIDER]);
        ticks(session, &[1, 10, 60]);
        look(session, &["VehicleHealth"]);
        run(session, &[CLEAR]);
    }
    run(session, END);
}

/// On the ground, in water, on ice, against a wall, in a bubble column, in rain, and without gravity.
fn rolling(session: &mut Session) {
    start(session);
    run(session, &["fill 8 -61 -4 12 -61 4 packed_ice", "fill 13 -62 -4 18 -61 4 water", "fill 19 -61 -4 19 -57 4 stone"]);
    for kind in ["biplane", "airship", "bamboo_hopper", "quadrocopter", "gyrodyne"] {
        for at in ["4.5 -60 0.5", "9.5 -60 0.5", "15.5 -61 0.5", "17.0 -60 0.5"] {
            summon(session, kind, at, ",Motion:[0.6d,0.0d,0.05d],Rotation:[270f,0f]");
            ticks(session, &[1, 1, 20]);
            run(session, &[CLEAR]);
        }
    }
    run(session, &["fill 8 -61 -4 19 -57 4 air", "fill 8 -62 -4 19 -61 4 grass_block"]);
    run(session, &["weather rain"]);
    // Until it rains at full strength, which is told each tick.
    step_ticks_at_once(session, 120);
    for kind in ["biplane", "airship"] {
        summon(session, kind, "4.5 -30 0.5", ",Motion:[0.3d,0.0d,0.0d]");
        let rider = rider(session);
        run(session, &[&rider, BOARD_RIDER]);
        ticks(session, &[2, 30]);
        run(session, &[CLEAR]);
    }
    run(session, &["weather clear"]);
    summon(session, "biplane", "4.5 -40 0.5", ",NoGravity:1b,Motion:[0.3d,0.0d,0.0d]");
    ticks(session, &[1, 10]);
    run(session, END);
}

pub fn compare_drift(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let scenes: &[(&str, Script)] = &[(OPERATOR, drifting), (OPERATOR, rolling)];
    compare_scattered_scenarios((fabric, None), (ours, None), DRIFT_GROUP, scenes)
}

// Fuel.

const TANKS: &[&str] = &["Pos", "Fuel0", "Fuel1", "Fuel2", "Inventory"];
const FUELS: [&str; 10] = ["coal", "charcoal", "blaze_powder", "lava_bucket", "coal_block", "stick", "stone", "water_bucket", "oak_log", "dried_kelp_block"];

/// What a boiler burns while a creature or the player sits aboard. An engine at rest burns nothing, so the tanks only fill.
fn refuelling(session: &mut Session) {
    start(session);
    for fuel in FUELS {
        summon(session, "airship", "4.5 -60 0.5", &format!(r#",Inventory:[{{Slot:6b,id:"minecraft:{fuel}",count:3}}]"#));
        let rider = rider(session);
        run(session, &[&rider, BOARD_RIDER]);
        for _ in 0..3 {
            step_ticks_at_once(session, 1);
            look(session, TANKS);
        }
        run(session, &[CLEAR]);
    }
    let boilers = r#",Fuel0:999,Fuel1:1000,Fuel2:1001,Inventory:[{Slot:10b,id:"minecraft:coal",count:3},{Slot:11b,id:"minecraft:stick",count:30},{Slot:12b,id:"minecraft:coal",count:1}]"#;
    summon(session, "warship", "6.5 -60 0.5", boilers);
    step_ticks_at_once(session, 2);
    look(session, TANKS);
    let rider = rider(session);
    run(session, &[&rider, BOARD_RIDER]);
    step_ticks_at_once(session, 2);
    look(session, TANKS);
    run(session, &[CLEAR]);
    // What the pilot is told.
    for (kind, tank) in [("airship", ""), ("airship", ",Fuel0:800"), ("airship", ",Fuel0:5000"), ("biplane", ",Fuel0:20"), ("gyrodyne", "")] {
        let ship = summon(session, kind, "4.5 -60 0.5", tank);
        session.transcript.flown.push(ship);
        session.step("gets aboard", &[use_on(ship, false)], SETTLE);
        run(session, &["ride @s dismount", CLEAR, "tp @s 0.5 -60 0.5 270 0"]);
    }
    run(session, &["gamemode creative"]);
    let ship = summon(session, "airship", "4.5 -60 0.5", "");
    session.transcript.flown.push(ship);
    session.step("gets aboard in creative", &[use_on(ship, false)], SETTLE);
    run(session, &["ride @s dismount"]);
    run(session, END);
}

pub fn compare_fuel(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), FUEL_GROUP, &[(OPERATOR, refuelling)])
}

// Damage.

const HURTS: [&str; 9] = [
    "damage @e[tag=ship,limit=1] 4 minecraft:arrow",
    "damage @e[tag=ship,limit=1] 4 minecraft:in_fire",
    "damage @e[tag=ship,limit=1] 4 minecraft:in_fire",
    "damage @e[tag=ship,limit=1] 4 minecraft:lava",
    "damage @e[tag=ship,limit=1] 0 minecraft:generic",
    "damage @e[tag=ship,limit=1] 2 minecraft:player_attack by @s",
    "damage @e[tag=ship,limit=1] 9 minecraft:explosion",
    "damage @e[tag=ship,limit=1] 9 minecraft:out_of_world",
    "damage @e[tag=ship,limit=1] 500 minecraft:generic",
];

fn hurting(session: &mut Session) {
    start(session);
    let hold = r#",Inventory:[{Slot:1b,id:"immersive_aircraft:hull_reinforcement",count:1},{Slot:2b,id:"immersive_aircraft:sturdy_pipes",count:1},{Slot:7b,id:"minecraft:coal",count:4}]"#;
    for kind in KINDS {
        summon(session, kind, "6.5 -60 0.5", hold);
        for hurt in HURTS {
            run(session, &[hurt]);
            look(session, &["VehicleHealth"]);
        }
        run(session, &["execute as @e[type=item] run data get entity @s Item.id", "data get entity @s Health", CLEAR, "effect give @s instant_health 1 9"]);
    }
    // Going down in the air, with somebody aboard who dies of it or does not.
    for kind in ["biplane", "airship"] {
        summon(session, kind, "6.5 -50 0.5", hold);
        let rider = rider(session).replace("-40", "-50");
        run(session, &[&rider, BOARD_RIDER, "damage @e[tag=ship,limit=1] 500 minecraft:arrow", "data get entity @e[tag=mate,limit=1] Health", CLEAR]);
    }
    for at in ["4.5 -60 0.5", "6.5 -61 0.5"] {
        run(session, &[if at.starts_with('4') { "setblock 4 -60 0 fire" } else { "fill 6 -61 0 7 -61 1 lava" }]);
        summon(session, "airship", at, "");
        for _ in 0..4 {
            step_ticks_at_once(session, 5);
            look(session, &["VehicleHealth", "Fire", "Pos"]);
        }
        run(session, &[CLEAR]);
    }
    run(session, &["setblock 4 -60 0 air", "fill 6 -61 0 7 -61 1 grass_block"]);
    // Repairs, from red to green and past whole.
    let ship = summon(session, "biplane", "4.5 -60 0.5", ",VehicleHealth:0.3f");
    for (index, health) in ["0.3f", "0.6f", "0.9f", "0.99f"].iter().enumerate() {
        run(session, &[&format!("data modify entity @e[tag=ship,limit=1] VehicleHealth set value {health}")]);
        session.step(&format!("repairs ({index})"), &[use_on(ship, false)], STEP);
        look(session, &["VehicleHealth"]);
    }
    run(session, &["data get entity @s foodExhaustionLevel"]);
    session.step("gets aboard", &[use_on(ship, false)], SETTLE);
    run(session, &["ride @s dismount"]);
    run(session, END);
}

/// Shots at the hull, at the wings and past them. Arrows only hit the hull; tridents and thrown things hit both.
fn wings(session: &mut Session) {
    start(session);
    let targets = [("biplane", ["6.5 -59.5 1.6", "6.5 -59.2 3.4", "6.5 -58.3 3.4"]), ("gyrodyne", ["6.5 -59.7 0.6", "6.5 -59.75 2.3", "6.5 -59 2.3"]), ("bamboo_hopper", ["6.5 -59.5 0.6", "6.5 -58.3 5.4", "6.5 -57 5.4"]), ("airship", ["6.5 -59.5 0.6", "6.5 -58 2.0", "6.5 -56 0.6"])];
    for (kind, places) in targets {
        for shot in ["arrow", "trident", "snowball", "small_fireball", "immersive_aircraft:bullet", "llama_spit"] {
            for at in places {
                summon(session, kind, "10.5 -60 0.5", ",Rotation:[90f,0f]");
                let summoned = synced_command(session, &format!("summon {shot} {at} {{Motion:[1.5d,0.0d,0.0d],Tags:[\"shot\"]}}"), STEP);
                step_ticks_in_phase(session, summoned, 5);
                look(session, &["VehicleHealth", "Pos"]);
                run(session, &["data get entity @e[tag=shot,limit=1] Pos", CLEAR]);
            }
        }
    }
    // Reaching a wing from beside it, and the hull from too far off.
    let ship = summon(session, "biplane", "4.5 -60 5.0", ",Rotation:[90f,0f]");
    session.step("hits a wing", &[play::attack(ship), punch()], STEP);
    look(session, &["VehicleHealth"]);
    run(session, &["tp @s 0.5 -60 -4.5 270 0"]);
    session.step("hits from too far off", &[play::attack(ship), punch()], STEP);
    look(session, &["VehicleHealth"]);
    run(session, &["tp @s 0.5 -60 0.5 270 0"]);
    run(session, END);
}

pub fn compare_damage(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), DAMAGE_GROUP, &[(OPERATOR, hurting)])
}

pub const WINGS_GROUP: &str = "aircraft-wings";

pub fn compare_wings(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), WINGS_GROUP, &[(OPERATOR, wings)])
}

/// Saved with its chunk and loaded again while nobody sees it, with a creature aboard.
fn saving(session: &mut Session) {
    start(session);
    for (index, kind) in KINDS.iter().enumerate() {
        let hold = r#",Color:255,VehicleHealth:0.5f,Fuel0:321,CustomName:"Bess",Rotation:[45f,0f],Inventory:[{Slot:0b,id:"minecraft:stone",count:4},{Slot:12b,id:"minecraft:coal",count:7}]"#;
        summon(session, kind, "4.5 -60 0.5", hold);
        run(session, &[&RIDER.replace("7,3,1,1", &format!("7,3,3,{index}")), BOARD_RIDER]);
        step_ticks_at_once(session, 2);
        run(session, &["tp @s 1000.5 -60 0.5"]);
        session.step("is far away", &[], SETTLE * 4);
        run(session, &["execute if entity @e[tag=ship]", "forceload add 4 0"]);
        session.step("the chunk loads", &[], SETTLE * 2);
        look(session, STATE);
        look(session, FLIGHT);
        look(session, &["NoGravity", "Passengers[0].id"]);
        run(session, &["execute as @e[tag=ship] on passengers run say aboard", CLEAR, "forceload remove 4 0", "tp @s 0.5 -60 0.5 270 0"]);
        session.step("is back", &[], SETTLE);
    }
    run(session, END);
}

pub const SAVE_GROUP: &str = "aircraft-save";

pub fn compare_saving(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), SAVE_GROUP, &[(OPERATOR, saving)])
}
