//! Copper Rails on a modpack build against the modpack's own Fabric server (see `fabric.rs`): carts on copper track,
//! tick by tick, with every packet a player would get. Straight runs, starts from rest, the end of copper track, curves
//! with and without corner momentum, braking, slopes, activator and detector rails, other speeds, other carts, and a
//! player riding.

use std::net::SocketAddr;

use super::boats::run;
use super::commands::step_ticks;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;

pub const GROUP: &str = "copper-rails";

/// Track for every scenario, one lane each along x, built while the game is frozen.
const TRACK: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamemode creative",
    "tp @s 10.5 -60 -6.5 0 30",
    "tick freeze",
    // Lane 0: plain copper rail.
    "fill 0 -60 0 40 -60 0 copper_rails:copper_rail[shape=east_west]",
    // Lane 3: powered copper rail, from a block a cart starts away from.
    "setblock -1 -60 3 minecraft:stone",
    "fill 0 -61 3 40 -61 3 minecraft:redstone_block",
    "fill 0 -60 3 40 -60 3 copper_rails:copper_powered_rail[shape=east_west]",
    // Lane 6: powered copper rail running into vanilla rail.
    "fill 0 -61 6 9 -61 6 minecraft:redstone_block",
    "fill 0 -60 6 9 -60 6 copper_rails:copper_powered_rail[shape=east_west]",
    "fill 10 -60 6 30 -60 6 minecraft:rail[shape=east_west]",
    // Lane 9: powered copper rail into a curve, then on along z.
    "fill 0 -61 9 9 -61 9 minecraft:redstone_block",
    "fill 0 -60 9 9 -60 9 copper_rails:copper_powered_rail[shape=east_west]",
    "setblock 10 -60 9 minecraft:rail[shape=south_west]",
    "fill 10 -60 10 10 -60 30 copper_rails:copper_rail[shape=north_south]",
    // Lane 12: the same with a copper curve.
    "fill 13 -61 12 22 -61 12 minecraft:redstone_block",
    "fill 13 -60 12 22 -60 12 copper_rails:copper_powered_rail[shape=east_west]",
    "setblock 23 -60 12 copper_rails:copper_rail[shape=south_west]",
    "fill 23 -60 13 23 -60 30 copper_rails:copper_rail[shape=north_south]",
    // Lane 33: unpowered copper powered rail, which brakes.
    "fill 0 -60 33 12 -60 33 copper_rails:copper_powered_rail[shape=east_west]",
    // Lane 36: powered copper rail up a slope, on redstone blocks that power it.
    "fill 0 -61 36 6 -61 36 minecraft:redstone_block",
    "fill 0 -60 36 5 -60 36 copper_rails:copper_powered_rail[shape=east_west]",
    "setblock 6 -60 36 copper_rails:copper_powered_rail[shape=ascending_east]",
    "setblock 7 -60 36 minecraft:redstone_block",
    "setblock 7 -59 36 copper_rails:copper_powered_rail[shape=ascending_east]",
    "fill 8 -59 36 20 -59 36 minecraft:stone",
    "fill 8 -58 36 20 -58 36 copper_rails:copper_rail[shape=east_west]",
    // Lane 39: copper rail with a powered copper activator rail in it.
    "fill 0 -60 39 20 -60 39 copper_rails:copper_rail[shape=east_west]",
    "setblock 6 -61 39 minecraft:redstone_block",
    "setblock 6 -60 39 copper_rails:copper_activator_rail[shape=east_west]",
    // Lane 42: copper rail with a copper detector rail and a comparator reading it.
    "fill 0 -60 42 20 -60 42 copper_rails:copper_rail[shape=east_west]",
    "setblock 6 -60 42 copper_rails:copper_detector_rail[shape=east_west]",
    "setblock 6 -60 43 minecraft:comparator[facing=north]",
];

const ROLL_TICKS: u64 = 16;

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, carts), (OPERATOR, riding)])
}

/// Prints the cart's place and motion each tick for `ticks` ticks, then removes it.
fn roll(session: &mut Session, summon: &str, tag: &str, ticks: u64) {
    roll_kept(session, summon, tag, ticks);
    run(session, &format!("kill @e[tag={tag}]"));
}

/// `roll` for a cart with items, emptied before it goes: a broken chest cart scatters its items in stacks of random
/// sizes.
fn roll_emptied(session: &mut Session, summon: &str, tag: &str, ticks: u64) {
    roll_kept(session, summon, tag, ticks);
    run(session, &format!("data merge entity @e[tag={tag},limit=1] {{Items:[]}}"));
    run(session, &format!("kill @e[tag={tag}]"));
}

fn roll_kept(session: &mut Session, summon: &str, tag: &str, ticks: u64) {
    run(session, &format!("summon {summon}"));
    for _ in 0..ticks {
        step_ticks(session, 1);
        run(session, &format!(r#"tellraw @s [{{"nbt":"Pos","entity":"@e[tag={tag},limit=1]"}},{{"nbt":"Motion","entity":"@e[tag={tag},limit=1]"}}]"#));
    }
}

fn carts(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for command in TRACK {
        run(session, command);
    }
    // Faster than vanilla's top speed on plain copper rail, which lets a cart keep it.
    roll(session, r#"minecraft:minecart 1.5 -60 0.5 {Tags:["coasting"],Motion:[0.8d,0d,0d]}"#, "coasting", ROLL_TICKS);
    roll(session, r#"minecraft:minecart 30.5 -60 0.5 {Tags:["backwards"],Motion:[-0.8d,0d,0d]}"#, "backwards", 8);
    // Powered copper rail: from rest against a block, and already moving.
    roll(session, r#"minecraft:minecart 0.5 -60 3.5 {Tags:["started"]}"#, "started", 24);
    roll(session, r#"minecraft:minecart 1.5 -60 3.5 {Tags:["pushed"],Motion:[0.4d,0d,0d]}"#, "pushed", ROLL_TICKS);
    // The end of copper track ahead brings the game's top speed back.
    roll(session, r#"minecraft:minecart 1.5 -60 6.5 {Tags:["leaving"],Motion:[0.4d,0d,0d]}"#, "leaving", 20);
    // Curves keep the speed with corner momentum, and drop it without.
    roll(session, r#"minecraft:minecart 1.5 -60 9.5 {Tags:["turning"],Motion:[0.4d,0d,0d]}"#, "turning", 24);
    roll(session, r#"minecraft:minecart 14.5 -60 12.5 {Tags:["copper_turn"],Motion:[0.4d,0d,0d]}"#, "copper_turn", 24);
    run(session, "copperrails cornermomentum false");
    roll(session, r#"minecraft:minecart 1.5 -60 9.5 {Tags:["slowed"],Motion:[0.4d,0d,0d]}"#, "slowed", 24);
    run(session, "copperrails cornermomentum true");
    // An unpowered copper powered rail brakes like a vanilla one.
    roll(session, r#"minecraft:minecart 0.5 -60 33.5 {Tags:["braking"],Motion:[0.6d,0d,0d]}"#, "braking", 10);
    // Slopes keep the game's top speed.
    roll(session, r#"minecraft:minecart 1.5 -60 36.5 {Tags:["climbing"],Motion:[0.4d,0d,0d]}"#, "climbing", 24);
    // A powered copper activator rail ejects a rider, primes TNT and stops a hopper, as vanilla's does.
    roll(session, r#"minecraft:minecart 1.5 -60 39.5 {Tags:["ejecting"],Motion:[0.4d,0d,0d],Passengers:[{id:"minecraft:villager",NoAI:1b,Silent:1b,Tags:["rider"]}]}"#, "ejecting", 14);
    run(session, "kill @e[tag=rider]");
    roll(session, r#"minecraft:tnt_minecart 1.5 -60 39.5 {Tags:["primed"],Motion:[0.4d,0d,0d]}"#, "primed", 10);
    roll(session, r#"minecraft:hopper_minecart 1.5 -60 39.5 {Tags:["stopped"],Motion:[0.4d,0d,0d]}"#, "stopped", 10);
    // A copper detector rail powers a comparator from a chest cart's items.
    run(session, r#"summon minecraft:chest_minecart 6.5 -60 42.5 {Tags:["detected"],Items:[{Slot:0b,id:"minecraft:stone",count:64}]}"#);
    step_ticks(session, 3);
    run(session, r#"tellraw @s [{"nbt":"Pos","entity":"@e[tag=detected,limit=1]"}]"#);
    // Emptied first: a broken chest cart scatters its items in stacks of random sizes.
    run(session, "data merge entity @e[tag=detected,limit=1] {Items:[]}");
    run(session, "kill @e[tag=detected]");
    step_ticks(session, 22);
    // Other speeds from the command.
    run(session, "copperrails speed both 3.5");
    roll(session, r#"minecraft:minecart 1.5 -60 3.5 {Tags:["fastest"],Motion:[0.4d,0d,0d]}"#, "fastest", 12);
    run(session, "copperrails speed both 0.5");
    roll(session, r#"minecraft:minecart 1.5 -60 0.5 {Tags:["slower"],Motion:[0.4d,0d,0d]}"#, "slower", 8);
    run(session, "copperrails speed both 2");
    // Other carts: a furnace cart's own top speed, a loaded chest cart.
    roll(session, r#"minecraft:furnace_minecart 1.5 -60 0.5 {Tags:["furnace"],Fuel:200s,PushX:1.0d,PushZ:0.0d}"#, "furnace", 12);
    roll_emptied(session, r#"minecraft:chest_minecart 1.5 -60 3.5 {Tags:["laden"],Motion:[0.4d,0d,0d],Items:[{Slot:0b,id:"minecraft:stone",count:64}]}"#, "laden", 12);
    run(session, "kill @e[type=item]");
    run(session, "tick unfreeze");
}

/// The operator rides a cart down powered copper rail.
fn riding(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, "tick freeze");
    run(session, "tp @s 2.5 -60 4.5");
    run(session, r#"summon minecraft:minecart 1.5 -60 3.5 {Tags:["seat"],Motion:[0.4d,0d,0d]}"#);
    run(session, "ride @s mount @e[tag=seat,limit=1]");
    for _ in 0..20 {
        step_ticks(session, 1);
        run(session, r#"tellraw @s [{"nbt":"Pos","entity":"@e[tag=seat,limit=1]"},{"nbt":"Pos","entity":"@s"}]"#);
    }
    run(session, "ride @s dismount");
    run(session, "kill @e[tag=seat]");
    run(session, "tick unfreeze");
}
