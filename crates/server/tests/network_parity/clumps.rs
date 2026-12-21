//! Clumps against the modpack's Fabric server (see `fabric.rs`): orbs of every value clumping as they are awarded and
//! as they scan for merges, what a clumped orb saves, how an orb loads with a vanilla count or Clumps' older key, and a
//! player taking whole orbs at once, Mending first.
//!
//! Orbs' movement packets are left out: Calcite's orb motion already differs from vanilla's in when it is sent, with or
//! without Clumps (the same scene against vanilla shows it), and Clumps does not move orbs.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::spawned::type_id;

pub const GROUP: &str = "clumps";

const SETTLE: Duration = Duration::from_millis(1500);
const SCENE: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 -90 0",
    "fill 18 -61 -2 22 -61 2 stone",
    "tick freeze",
];
/// Sculk drops one experience every time, so each break awards an orb of value 1, which joins the first.
const BREAKS: usize = 24;
const GROW: &str = "setblock 20 -60 0 sculk";
const BREAK: &str = "setblock 20 -60 0 air destroy";
/// Orbs of other values next to it: plain, with a vanilla count, and with Clumps' older key.
const SUMMONS: &[&str] = &[
    "summon experience_orb 20.5 -60 0.9 {Value:7s,Motion:[0d,0d,0d]}",
    "summon experience_orb 20.9 -60 0.5 {Value:17s,Count:3,Motion:[0d,0d,0d]}",
    "summon experience_orb 20.1 -60 0.5 {Value:5s,clumpedMap:{\"5\":2,\"9\":1},Motion:[0d,0d,0d]}",
];
const LOOKS: &[&str] = &[
    "execute store result score @s orbs if entity @e[type=experience_orb]",
    "scoreboard players get @s orbs",
];
const MERGE_SCANS: &str = "tick step 45";
const SHOWN: [&str; 4] = ["Value", "Count", "Age", "ClumpsStoredValues"];
const MENDING: &str = "item replace entity @s weapon.mainhand with minecraft:diamond_pickaxe[minecraft:damage=200,minecraft:enchantments={\"minecraft:mending\":1}]";
const CLEANUP: &[&str] = &["kill @e[type=experience_orb]", "scoreboard objectives remove orbs", "clear @s", "xp set @s 0 levels", "xp set @s 0 points", "tick unfreeze"];

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), GROUP, &[(OPERATOR, clump), (OPERATOR, mend)])
}

fn step(session: &mut Session, command: &str) {
    session.step(&format!("/{command}"), &[play::chat_command(command)], SETTLE);
}

fn show_orbs(session: &mut Session) {
    run(session, LOOKS);
    for key in SHOWN {
        run(session, &[&format!("data get entity @e[type=experience_orb,limit=1,sort=nearest] {key}")]);
        run(session, &[&format!("data get entity @e[type=experience_orb,limit=1,sort=furthest] {key}")]);
    }
}

fn hide_orb_movement(session: &mut Session) {
    session.transcript.hidden_mover_kinds.push(type_id("minecraft:experience_orb"));
}

fn clump(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    hide_orb_movement(session);
    for command in SCENE {
        step(session, command);
    }
    run(session, &["scoreboard objectives add orbs dummy"]);
    for _ in 0..BREAKS {
        run(session, &[GROW, BREAK]);
    }
    show_orbs(session);
    for command in SUMMONS {
        run(session, &[command]);
    }
    show_orbs(session);
    step(session, MERGE_SCANS);
    show_orbs(session);
    // The player takes the whole clump at once.
    step(session, "tp @s 20.5 -60 0.5");
    step(session, "tick step 2");
    run(session, &["xp query @s points", "xp query @s levels"]);
    show_orbs(session);
    run(session, CLEANUP);
}

/// Mending takes what it repairs from each value in turn; the rest is given in one go.
fn mend(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    hide_orb_movement(session);
    for command in SCENE {
        step(session, command);
    }
    run(session, &["scoreboard objectives add orbs dummy", MENDING]);
    run(session, &["summon experience_orb 0.5 -60 3.5 {Value:37s,Motion:[0d,0d,0d]}", "summon experience_orb 0.5 -60 3.6 {Value:73s,Motion:[0d,0d,0d]}"]);
    step(session, "tick step 21");
    show_orbs(session);
    step(session, "tp @s 0.5 -60 3.5");
    step(session, "tick step 2");
    run(session, &["data get entity @s SelectedItem.components", "xp query @s points", "xp query @s levels"]);
    run(session, CLEANUP);
}
