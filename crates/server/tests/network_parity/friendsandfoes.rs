//! Friends & Foes against the modpack's Fabric server (see `fabric.rs`).
//!
//! `friendsandfoes-blocks`: the blocks with code of their own. Crab eggs placed on their burrow blocks and elsewhere,
//! stacked, and broken by a player; a penguin egg cracking on its scheduled ticks, far off; copper buttons pressed,
//! waxed with honeycomb in either hand, unwaxed and scraped with an axe.

use std::net::SocketAddr;

use calcite_data::Direction;

use super::commands::{resave_chunks, run, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const BLOCKS_GROUP: &str = "friendsandfoes-blocks";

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
