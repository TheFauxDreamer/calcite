//! Friends & Foes against the modpack's Fabric server (see `fabric.rs`).
//!
//! `friendsandfoes-blocks`: the blocks with code of their own. Crab eggs placed on their burrow blocks and elsewhere,
//! stacked, and broken by a player; a penguin egg cracking on its scheduled ticks, far off; copper buttons pressed,
//! waxed with honeycomb in either hand, unwaxed and scraped with an axe.
//!
//! `friendsandfoes-world`: where F&F's structures and the Beekeeper Hut generate, as `/locate` finds them, and the
//! villages whose house pools F&F adds its beekeeper areas to. Every structure start the searches save is compared,
//! pieces and all. The citadel is left out: on Fabric, `/locate` for it throws (see `CitadelStructure` in the
//! modded-content notes).
//!
//! `friendsandfoes-structures`: the structures' pieces placed with `/place jigsaw` on the flat world, so every block,
//! processor and entity is compared. Pools that hold one of F&F's own mobs (moobloom, wildfire, iceologer, illusioner)
//! are left out until those mobs are ported: a mob that isn't there also skips the level random's draws for it.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_data::entity_data_ids::{BEE_DATA_ANGER_END_TIME, WOLF_DATA_ANGER_END_TIME};
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::play;

use super::commands::{resave_chunks, run, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::normalize::hex;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const BLOCKS_GROUP: &str = "friendsandfoes-blocks";
pub const WORLD_GROUP: &str = "friendsandfoes-world";
pub const STRUCTURES_GROUP: &str = "friendsandfoes-structures";

const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 60",
    "gamemode survival",
    "clear",
    "effect give @s haste infinite 255 true",
    "tick freeze",
    "fill -3 -61 1 4 -61 4 minecraft:stone",
    "setblock 1 -61 2 minecraft:sand",
    "setblock 2 -61 2 minecraft:mud",
];
const CRAB_EGGS: &str = "item replace entity @s weapon.mainhand with friendsandfoes:crab_egg 8";
const EMPTY: &str = "item replace entity @s weapon.mainhand with air";
const STACKED: &[&str] = &[
    "execute if block 1 -60 2 friendsandfoes:crab_egg[eggs=2]",
    "execute if block 2 -60 2 friendsandfoes:crab_egg[eggs=1]",
    "execute if block 0 -60 2 friendsandfoes:crab_egg[eggs=1]",
];
const BROKEN: &[&str] = &["execute if block 1 -60 2 friendsandfoes:crab_egg[eggs=1]"];
const GONE: &[&str] = &["execute if block 1 -60 2 minecraft:air"];

const BUTTON: [i32; 3] = [3, -60, 3];
const BUTTON_TOP: [f32; 3] = [0.5, 0.1, 0.5];
const PLACED_BUTTON: &str = "setblock 3 -60 3 friendsandfoes:copper_button[face=floor]";
const PRESSED: &str = "execute if block 3 -60 3 #minecraft:buttons[powered=true]";
const RELEASED: &str = "execute if block 3 -60 3 #minecraft:buttons[powered=false]";
const HONEYCOMB: &str = "item replace entity @s weapon.mainhand with minecraft:honeycomb 2";
const OFFHAND_HONEYCOMB: &[&str] = &["item replace entity @s weapon.mainhand with air", "item replace entity @s weapon.offhand with minecraft:honeycomb"];
const AXE: &str = "item replace entity @s weapon.mainhand with minecraft:iron_axe";
const WAXED: &str = "execute if block 3 -60 3 friendsandfoes:waxed_copper_button";
const PLAIN: &str = "execute if block 3 -60 3 friendsandfoes:copper_button";
const EXPOSED: &str = "setblock 3 -60 3 friendsandfoes:exposed_copper_button[face=floor]";
const HELD: &[&str] = &["data get entity @s SelectedItem", "data get entity @s equipment.offhand"];
/// Longer than any copper button stays pressed.
const RELEASE_TICKS: u64 = 12;

const FAR: &[&str] = &[
    "forceload add 384 -16 431 31",
    "setblock 404 -61 4 minecraft:stone",
    "setblock 404 -60 4 friendsandfoes:penguin_egg",
    "tick rate 10000",
];
/// Each stage waits 8000 ticks and up to 299 more.
const STAGE_TICKS: u64 = 8300;
const CRACKED: [&str; 2] = [
    "execute if block 404 -60 4 friendsandfoes:penguin_egg[hatch=1]",
    "execute if block 404 -60 4 friendsandfoes:penguin_egg[hatch=2]",
];
/// The egg goes, and its next tick, due a random while later, comes and finds nothing: the random's state depends on how
/// many ticks ran before the game froze, so a tick left waiting would differ from run to run.
const EMPTIED: &[&str] = &["setblock 404 -60 4 minecraft:air"];
const CLEARED: &[&str] = &["tick rate 20", "forceload remove 384 -16 431 31", "effect clear @s", "clear"];
const RESAVED: &[&str] = &["4 -60 4", "410 -60 10"];

pub fn compare_blocks(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), BLOCKS_GROUP, &[(OPERATOR, blocks)])
}

fn click(session: &mut Session, hand: &Sequence, label: &str) {
    session.answered(label, &[hand.click(MAIN_HAND, BUTTON, Direction::Up, BUTTON_TOP)]);
}

fn blocks(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, FIELD);

    run(session, &[CRAB_EGGS]);
    session.answered("lays a crab egg on sand", &[hand.place_on_top([1, -61, 2])]);
    session.answered("adds a second egg to it", &[hand.place_on_top([1, -61, 2])]);
    session.answered("lays a crab egg on mud", &[hand.place_on_top([2, -61, 2])]);
    session.answered("lays a crab egg on stone", &[hand.place_on_top([0, -61, 2])]);
    run(session, STACKED);
    run(session, &[EMPTY]);
    session.answered("breaks one of two crab eggs", &[hand.start([1, -60, 2])]);
    run(session, BROKEN);
    session.answered("breaks the last crab egg", &[hand.start([1, -60, 2])]);
    run(session, GONE);

    run(session, &[PLACED_BUTTON]);
    click(session, &hand, "presses a copper button");
    run(session, &[PRESSED]);
    step_ticks_at_once(session, RELEASE_TICKS);
    run(session, &[RELEASED, HONEYCOMB]);
    click(session, &hand, "waxes it with honeycomb");
    run(session, &[WAXED]);
    run(session, HELD);
    click(session, &hand, "presses it, waxed, with honeycomb");
    run(session, &[PRESSED]);
    step_ticks_at_once(session, RELEASE_TICKS);
    run(session, &[AXE]);
    click(session, &hand, "takes the wax off with an axe");
    run(session, &[PLAIN]);
    run(session, &[EXPOSED]);
    click(session, &hand, "scrapes an exposed button with an axe");
    run(session, &[PLAIN]);
    run(session, HELD);
    run(session, OFFHAND_HONEYCOMB);
    click(session, &hand, "waxes it with honeycomb in the off hand");
    run(session, &[WAXED]);
    run(session, HELD);

    run(session, FAR);
    for check in CRACKED {
        step_ticks_at_once(session, STAGE_TICKS);
        run(session, &[check]);
    }
    run(session, EMPTIED);
    step_ticks_at_once(session, STAGE_TICKS);
    run(session, CLEARED);
    resave_chunks(session, RESAVED);
}

/// Long enough for `/locate` to search its hundred chunks around the player: the Fabric server assembles each candidate
/// jigsaw structure as it goes, which takes it minutes.
const LOCATING: Duration = Duration::from_secs(900);
const LOCATED: [&str; 7] = [
    "locate structure friendsandfoes:iceologer_cabin",
    "locate structure friendsandfoes:illusioner_shack",
    "locate structure friendsandfoes:illusioner_training_grounds",
    "locate structure friendsandfoes:beekeeper_hut",
    "locate structure minecraft:village_plains",
    "locate structure minecraft:village_taiga",
    "locate structure minecraft:village_savanna",
];

pub fn compare_world(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WORLD_GROUP, &[(OPERATOR, world)])
}

/// The world is set up as the vanilla `locate` group sets it up: spawn in the air, ticks frozen and the area around it
/// loaded before anyone joins, so the join holds no entities.
fn world(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for command in LOCATED {
        session.awaiting_up_to(&format!("/{command}"), &[play::chat_command(command)], answers, STEP, LOCATING);
    }
}

fn answers(entry: &str) -> bool {
    entry.starts_with(&hex(&[play_out::SYSTEM_CHAT as u8]))
}

/// Each structure's pieces, a grid cell apart in the force-loaded square, with the depth that stops short of F&F's
/// own mobs. The flat world's ground is at -61; the citadel's pieces hang in the air, as in the Nether.
const FORCED: &[&str] = &["gamerule random_tick_speed 0", "tick freeze", "forceload add -128 -128 127 127"];
/// Long enough for the force-loaded square's edge chunks to finish their light before anything is placed.
const FORCED_SETTLE: Duration = Duration::from_secs(5);
const PLACED: &[&str] = &[
    // The iceologer cabin's base plate, cabin and campfire; its goats on their own.
    "place jigsaw friendsandfoes:iceologer_cabin/base_plates minecraft:entrance 1 -96 -60 -80",
    "place jigsaw friendsandfoes:iceologer_cabin/entity/goats minecraft:bottom 0 -40 -60 -80",
    // The illusioner shack's base plate with its basement, shack, campfire and wolf fence, and the basement with its
    // villager. (The fence with its wolves is in `OLD_ANGER`.)
    "place jigsaw friendsandfoes:illusioner_shack/base_plates minecraft:entrance 1 0 -60 -80",
    "place jigsaw friendsandfoes:illusioner_shack/shack/basement minecraft:basement 1 96 -60 -80",
    // The training grounds, and a target dummy.
    "place jigsaw friendsandfoes:illusioner_training_grounds/illusioner_training_grounds minecraft:target_dummy_entry 0 -96 -60 -32",
    "place jigsaw friendsandfoes:illusioner_training_grounds/target_dummy minecraft:target_dummy_entry 0 -56 -60 -32",
    // The citadel: its keep, a bridge out to a platform and portal, and a wither skeleton.
    "place jigsaw friendsandfoes:citadel/base_plate minecraft:bridge_beginning_entrance 0 0 -40 -32",
    "place jigsaw friendsandfoes:citadel/bridge/bridge_beginning minecraft:bridge_beginning_entrance 7 -96 -40 48",
    "place jigsaw friendsandfoes:citadel/entity/wither_skeleton minecraft:bottom 0 64 -60 -32",
    // The Beekeeper Hut: its base plate, the hut with its walls and villager, a tree and a bee. (Its beehive pool names
    // templates the mod doesn't have, and nothing uses it.)
    "place jigsaw friendsandfoes:beekeeper_hut/base_plate minecraft:entrance 0 -96 -60 96",
    "place jigsaw friendsandfoes:beekeeper_hut/hut/hut minecraft:entrance 1 -48 -60 96",
    "place jigsaw friendsandfoes:beekeeper_hut/feature/tree minecraft:entrance 0 0 -60 96",
    "place jigsaw friendsandfoes:beekeeper_hut/entity/bee minecraft:bottom 0 48 -60 96",
    // The buttercup patch. (A village's beekeeper area is in `OLD_ANGER`.)
    "place feature friendsandfoes:buttercup_patch 96 -60 -32",
];
/// Pieces whose mobs were saved by an older version and keep an `AngerTime` of 0, which loading turns into an anger end
/// time of the level's game time then: each server's own clock, which is all that differs. So the mobs' end time is
/// checked against the clock, and cleared before anything else sees it.
const OLD_ANGER: [(&str, &str, u8); 2] = [
    ("place jigsaw friendsandfoes:illusioner_shack/feature/wolf_fence minecraft:plate_entry 1 56 -60 -80", "minecraft:wolf", WOLF_DATA_ANGER_END_TIME),
    ("place template friendsandfoes:village/plains/houses/plains_beekeeper_area 64 -60 32", "minecraft:bee", BEE_DATA_ANGER_END_TIME),
];
const LIGHT_SETTLES: Duration = Duration::from_secs(2);

pub fn compare_structures(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), STRUCTURES_GROUP, &[(OPERATOR, structures)])
}

fn structures(session: &mut Session) {
    run(session, FORCED);
    session.step("lets the forced chunks settle", &[], FORCED_SETTLE);
    for (placed, kind, slot) in OLD_ANGER {
        place_with_old_anger(session, placed, kind, slot);
    }
    run(session, PLACED);
    session.step("lets the light settle", &[], LIGHT_SETTLES);
}

fn place_with_old_anger(session: &mut Session, placed: &str, kind: &str, slot: u8) {
    session.transcript.dropped_data = vec![slot];
    run(session, &[placed, "scoreboard objectives add anger dummy"]);
    // Their answers hold each server's clock, or name the mobs by their UUIDs.
    let clocks = [
        "execute store result score #now anger run time query gametime".to_owned(),
        format!("execute as @e[type={kind}] store result score @s anger run data get entity @s anger_end_time"),
        format!("execute as @e[type={kind}] run scoreboard players operation @s anger -= #now anger"),
    ];
    session.transcript.hide_system_chat = true;
    run(session, &clocks.each_ref().map(String::as_str));
    session.transcript.hide_system_chat = false;
    run(session, &[&format!("execute as @e[type={kind}] if score @s anger matches 0")]);
    session.transcript.hide_system_chat = true;
    run(session, &[&format!("execute as @e[type={kind}] run data merge entity @s {{anger_end_time:-1L}}")]);
    session.transcript.hide_system_chat = false;
    run(session, &["scoreboard objectives remove anger"]);
    session.transcript.dropped_data = Vec::new();
}
