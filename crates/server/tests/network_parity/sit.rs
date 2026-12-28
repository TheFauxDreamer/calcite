//! Sit against the modpack's Fabric server (see `fabric.rs`): what a player can sit on and when, standing up, breaking
//! the block, two players, coming back seated, and the setting. Every click says whether it seats the player, on both
//! servers. Leaving a seat by teleport or death is left out: Calcite clears that seat (`tests/mods/sit.rs`).

use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play;

use super::commands::{ASKER, run};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::{SORTED_VALUES, Session};
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::scenario::compare_scattered_scenarios;
use super::spawned::type_id;
use super::waits::STEP;

pub const GROUP: &str = "sit";
pub const CONDITIONS_GROUP: &str = "sit-conditions";
pub const STANDING_GROUP: &str = "sit-standing";
pub const BREAKING_GROUP: &str = "sit-breaking";
pub const PAIR_GROUP: &str = "sit-pair";
pub const REJOIN_GROUP: &str = "sit-rejoin";
pub const CONFIG_GROUP: &str = "sit-config";
pub const FAR_GROUP: &str = "sit-far";
pub const ODD_GROUP: &str = "sit-odd";

pub const CONFIG: &str = "config/sit-synced.toml";
pub const CONFIG_FILES: &[(&str, &str)] = &[(CONFIG, "block_reach_distance = 0\n")];
/// Past the most it may be, so it is corrected and written again.
pub const FAR_FILES: &[(&str, &str)] = &[(CONFIG, "#mine\nblock_reach_distance = 5000\n")];

/// A decimal is kept and cut off, and what the mod doesn't know goes.
pub const ODD_FILES: &[(&str, &str)] = &[(CONFIG, "other = 1\nblock_reach_distance = 3.9 #near\n\n[more]\nx = 2\n")];

const SEAT: &str = "sit:entity_sit";
/// How the transcript begins an acknowledged click and a move.
const ACKNOWLEDGED: &str = "05";
const MOVED: &str = "entity ";
/// How it begins the riders of an entity.
const PASSENGERS: &str = "6e";
const OFF_HAND: i32 = 1;
const SPOT: [i32; 3] = [2, -60, 0];
const HALF_UP: [f32; 3] = [0.5, 0.5, 0.5];

const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule advance_time false",
    "gamerule spawn_mobs false",
    "gamerule locator_bar false",
    "gamemode survival @a",
    "tick freeze",
];
const HOME: &str = "tp @s 0.5 -60 0.5 270 0";
/// The scripted player doesn't fall, and in survival is thrown out for flying.
const HOVER: &[&str] = &["gamemode creative @a"];
/// The player ends on the ground: left hanging in the air, its saved speed would depend on the tick.
const END: &[&str] = &[HOME, "fill -2 -60 -4 9 -55 4 air", "kill @e[type=!player]", "clear @a", "gamemode survival @a", "tick unfreeze"];
const LOOKS: &[&str] = &[
    "data get entity @s Pos",
    "execute on vehicle run data get entity @s Pos",
    "execute on vehicle run data get entity @s Rotation",
    "execute as @e[type=sit:entity_sit] on passengers run say seated",
];

/// The blocks and whether a player can sit on them.
const BLOCKS: &[(&[&str], bool)] = &[
    (&["setblock 2 -60 0 oak_slab[type=bottom]"], true),
    (&["setblock 2 -60 0 oak_slab[type=top]"], false),
    (&["setblock 2 -60 0 oak_slab[type=double]"], false),
    (&["setblock 2 -60 0 oak_slab[type=bottom,waterlogged=true]"], true),
    (&["setblock 2 -60 0 waxed_cut_copper_slab"], true),
    (&["setblock 2 -60 0 cut_copper_slab"], true),
    (&["setblock 2 -60 0 stone_stairs[half=bottom,facing=north]"], true),
    (&["setblock 2 -60 0 stone_stairs[half=bottom,shape=inner_left]"], true),
    (&["setblock 2 -60 0 stone_stairs[half=top]"], false),
    (&["setblock 2 -60 0 cut_copper_stairs"], true),
    (&["setblock 2 -60 0 red_bed[part=foot,facing=east]"], true),
    (&["setblock 2 -60 0 red_bed[part=head,facing=east]"], true),
    (&["setblock 2 -60 0 red_bed[part=foot,facing=east]", "setblock 3 -60 0 red_bed[part=head,facing=east]"], false),
    (&["setblock 3 -60 0 stone", "setblock 2 -60 0 red_bed[part=foot,facing=east]"], true),
    (&["setblock 3 -60 0 blue_bed[part=foot,facing=north]", "setblock 2 -60 0 red_bed[part=foot,facing=east]"], false),
    (&["setblock 2 -60 0 straw_bed[part=foot,facing=east]"], false),
    (&["setblock 2 -60 0 stone"], false),
    (&["setblock 2 -60 0 white_carpet"], false),
    (&["setblock 2 -60 0 snow[layers=4]"], false),
];

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), GROUP, &[(OPERATOR, blocks)])
}

pub fn compare_conditions(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), CONDITIONS_GROUP, &[(OPERATOR, conditions)])
}

pub fn compare_standing(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), STANDING_GROUP, &[(OPERATOR, standing)])
}

pub fn compare_breaking(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), BREAKING_GROUP, &[(OPERATOR, breaking), (OPERATOR, unanswered)])
}

pub fn compare_pair(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((fabric, None), (ours, None), PAIR_GROUP, together)
}

pub fn compare_rejoining(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), REJOIN_GROUP, &[(OPERATOR, leaves_seated), (OPERATOR, gets_up_later), (OPERATOR, leaves_seated), (OPERATOR, breaks_later), (OPERATOR, leaves_seated), (OPERATOR, sits_again)])
}

pub fn compare_on_the_block(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), CONFIG_GROUP, &[(OPERATOR, on_the_block)])
}

pub fn compare_far(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), FAR_GROUP, &[(OPERATOR, far)])
}

pub fn compare_odd(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), ODD_GROUP, &[(OPERATOR, odd)])
}

fn seats(session: &Session) -> usize {
    let kind = type_id(SEAT);
    session.transcript.spawned.iter().filter(|(_, spawned)| *spawned == kind).count()
}

fn start(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, FIELD);
    run(session, &[HOME]);
}

/// Clicks a block, and checks that it seats the player or doesn't.
fn click(session: &mut Session, label: &str, packet: Vec<u8>, sits: bool) {
    let before = seats(session);
    session.step(label, &[packet], STEP);
    let last = &session.transcript.packets[session.transcript.packets.len().saturating_sub(12)..];
    assert_eq!(seats(session) - before, usize::from(sits), "{label}: whether it seats the player, after {last:#?}");
    run(session, LOOKS);
}

fn top(hand: &Sequence, pos: [i32; 3]) -> Vec<u8> {
    hand.click(MAIN_HAND, pos, Direction::Up, HALF_UP)
}

fn stand_up(session: &mut Session) {
    session.step("sneaks", &[play::player_input(true)], STEP);
    session.step("stops sneaking", &[play::player_input(false)], STEP);
    run(session, &["data get entity @s Pos", "execute if entity @e[type=sit:entity_sit] run say a seat is left"]);
}

fn blocks(session: &mut Session) {
    start(session);
    let hand = Sequence::default();
    for (build, sits) in BLOCKS {
        run(session, build);
        click(session, &format!("clicks after {}", build.join(", ")), top(&hand, SPOT), *sits);
        if *sits {
            stand_up(session);
        }
        run(session, &[HOME, "fill 2 -60 0 3 -60 0 air"]);
    }
    run(session, END);
}

fn conditions(session: &mut Session) {
    start(session);
    let hand = Sequence::default();
    run(session, &["setblock 2 -60 0 oak_slab"]);
    for (label, side, cursor) in [("west", Direction::West, [0.0, 0.25, 0.5]), ("south", Direction::South, [0.5, 0.25, 1.0]), ("down", Direction::Down, [0.5, 0.0, 0.5])] {
        click(session, &format!("clicks the {label} side"), hand.click(MAIN_HAND, SPOT, side, cursor), false);
    }
    run(session, &["item replace entity @s weapon.mainhand with diamond"]);
    click(session, "clicks holding a diamond", top(&hand, SPOT), false);
    click(session, "clicks with the empty off hand", hand.click(OFF_HAND, SPOT, Direction::Up, HALF_UP), false);
    run(session, &["clear", "item replace entity @s weapon.offhand with diamond"]);
    click(session, "clicks with something in the off hand", top(&hand, SPOT), true);
    click(session, "clicks the block it sits on", top(&hand, SPOT), false);
    run(session, &["setblock 2 -60 1 oak_slab"]);
    click(session, "clicks another slab while seated", top(&hand, [2, -60, 1]), false);
    stand_up(session);
    run(session, &["clear", HOME]);
    session.step("sneaks beside it", &[play::player_input(true)], STEP);
    click(session, "clicks sneaking", top(&hand, SPOT), false);
    session.step("stops sneaking beside it", &[play::player_input(false)], STEP);
    for above in ["glass", "torch", "water"] {
        run(session, &[&format!("setblock 2 -59 0 {above}")]);
        click(session, &format!("clicks below {above}"), top(&hand, SPOT), false);
        run(session, &["setblock 2 -59 0 air"]);
    }
    run(session, &["fill 1 -60 -1 3 -60 1 air", "setblock 4 -60 0 oak_slab", "setblock 5 -60 0 oak_slab"]);
    click(session, "clicks five blocks away", top(&hand, [5, -60, 0]), false);
    click(session, "clicks four blocks away", top(&hand, [4, -60, 0]), true);
    stand_up(session);
    run(session, &["setblock 2 -60 0 oak_slab"]);
    for mode in ["creative", "adventure", "spectator"] {
        run(session, &[HOME, &format!("gamemode {mode}")]);
        let before = seats(session);
        session.step(&format!("clicks in {mode}"), &[top(&hand, SPOT)], STEP);
        let sat = seats(session) > before;
        run(session, LOOKS);
        assert!(sat || mode == "spectator", "sits in {mode}");
        if sat {
            stand_up(session);
        }
    }
    run(session, &["gamemode survival", HOME, "summon oak_boat 0.5 -60 1.5 {Tags:[\"boat\"]}", "ride @s mount @e[tag=boat,limit=1]"]);
    click(session, "clicks from a boat", top(&hand, SPOT), true);
    stand_up(session);
    run(session, END);
}

/// Where the player stands up, by where they were before.
fn standing(session: &mut Session) {
    start(session);
    run(session, HOVER);
    let hand = Sequence::default();
    for (label, build, from) in [
        ("the ground", "setblock 0 -60 0 air", "tp @s 0.25 -60 0.75 90 10"),
        ("the air", "setblock 0 -60 0 air", "tp @s 0.25 -58.5 0.75 90 10"),
        ("a bottom slab", "setblock 0 -60 0 stone_slab", "tp @s 0.5 -59.5 0.5 0 0"),
        ("a top slab", "setblock 0 -60 0 stone_slab[type=top]", "tp @s 0.5 -59 0.5 0 0"),
        ("upright stairs", "setblock 0 -60 0 stone_stairs", "tp @s 0.5 -59 0.5 0 0"),
        ("glass", "setblock 0 -60 0 glass", "tp @s 0.5 -59 0.5 0 0"),
        ("leaves", "setblock 0 -60 0 oak_leaves[persistent=true]", "tp @s 0.5 -59 0.5 0 0"),
        ("the slab itself", "setblock 0 -60 0 air", "tp @s 2.5 -59.5 0.5 0 0"),
    ] {
        run(session, &["setblock 2 -60 0 oak_slab", build, from]);
        click(session, &format!("sits down from {label}"), top(&hand, SPOT), true);
        stand_up(session);
        run(session, &[HOME]);
    }
    for (label, change) in [("the floor goes", "setblock 0 -61 0 air"), ("the floor is back", "setblock 0 -61 0 stone"), ("a wall is there", "fill 0 -60 0 0 -59 0 stone")] {
        run(session, &["setblock 0 -60 0 air", HOME]);
        click(session, &format!("sits down before {label}"), top(&hand, SPOT), true);
        run(session, &[change]);
        stand_up(session);
    }
    run(session, &["setblock 0 -61 0 grass_block"]);
    run(session, &["fill 0 -60 0 0 -59 0 air", HOME]);
    click(session, "sits down to be taken off", top(&hand, SPOT), true);
    run(session, &["ride @s dismount", "data get entity @s Pos", "execute if entity @e[type=sit:entity_sit] run say a seat is left"]);
    run(session, &[HOME]);
    click(session, "sits down again", top(&hand, SPOT), true);
    run(session, &["damage @e[type=sit:entity_sit,limit=1] 5", "execute as @e[type=sit:entity_sit] run data get entity @s Fire", "kill @e[type=sit:entity_sit]", "data get entity @s Pos"]);
    click(session, "sits down after the seat was killed", top(&hand, SPOT), true);
    stand_up(session);
    run(session, END);
}

fn breaking(session: &mut Session) {
    start(session);
    let hand = Sequence::default();
    for mode in ["creative", "survival"] {
        run(session, &[&format!("gamemode {mode}"), "setblock 2 -60 0 oak_slab", "attribute @s block_break_speed base set 1000", HOME]);
        click(session, &format!("sits down in {mode}"), top(&hand, SPOT), true);
        run(session, &["setblock 4 -60 0 oak_slab"]);
        for (label, pos, gets_up) in [("another slab", [4, -60, 0], false), ("its own slab", SPOT, true)] {
            let before = session.transcript.packets.len();
            session.step(&format!("breaks {label} in {mode}"), &[hand.start(pos)], STEP);
            let got_up = session.transcript.packets[before..].iter().any(|packet| packet.starts_with(PASSENGERS) && packet.ends_with("00"));
            assert_eq!(got_up, gets_up, "breaking {label} in {mode} takes the player off the seat");
            run(session, LOOKS);
        }
        run(session, &["execute if entity @e[type=sit:entity_sit] run say a seat is left", "attribute @s block_break_speed base reset", "kill @e[type=item]"]);
    }
    run(session, &["setblock 2 -60 0 oak_slab", HOME]);
    click(session, "sits down once more", top(&hand, SPOT), true);
    run(session, &["setblock 2 -60 0 air"]);
    run(session, LOOKS);
    stand_up(session);
    run(session, END);
}

/// A click while the teleport of sitting down has no answer yet tells of no build limit.
fn unanswered(session: &mut Session) {
    start(session);
    let hand = Sequence::default();
    run(session, &["setblock 2 -60 0 oak_slab", "setblock 2 -60 1 oak_slab"]);
    session.defer_teleports();
    let before = seats(session);
    session.step("sits down without answering", &[top(&hand, SPOT)], STEP);
    session.step("clicks another slab", &[top(&hand, [2, -60, 1])], STEP);
    assert_eq!(seats(session) - before, 1, "only the first click seats the player");
    session.confirm_teleport();
    session.transcript.confirm_teleports = true;
    run(session, LOOKS);
    stand_up(session);
    run(session, END);
}

fn together(party: &mut Party) {
    party.join(OPERATOR);
    party.join(ASKER);
    for name in [OPERATOR, ASKER] {
        party.confirm_teleports(name);
    }
    let order = |party: &mut Party, commands: &[&str]| {
        for command in commands {
            party.step(OPERATOR, &format!("/{command}"), &[play::chat_command(command)]);
        }
    };
    let looks = ["data get entity Operator Pos", "data get entity Asker Pos", "execute as @e[type=sit:entity_sit] on passengers run say seated"];
    order(party, FIELD);
    order(party, &["setblock 2 -60 0 oak_slab", "setblock 2 -60 1 oak_stairs", "tp Operator 0.5 -60 0.5 270 0", "tp Asker 0.5 -60 2.5 270 0"]);
    let hands = [Sequence::default(), Sequence::default()];
    let turn = |party: &mut Party, name: &str, label: &str, packet: Vec<u8>, sits: usize| {
        let before = seats(party.session(name));
        party.step(name, label, &[packet]);
        // Whether the other player moves before or after the click is acknowledged depends on the tick it came in.
        party.session(name).transcript.note(format!("{SORTED_VALUES}{ACKNOWLEDGED},{MOVED}"));
        assert_eq!(seats(party.session(name)) - before, sits, "{name} {label}");
        for look in looks {
            party.step(OPERATOR, &format!("/{look}"), &[play::chat_command(look)]);
        }
    };
    turn(party, OPERATOR, "sits down", top(&hands[0], SPOT), 1);
    // Spawn is protected from everyone but operators, and Sit keeps quiet about it.
    turn(party, ASKER, "may not touch the stairs", top(&hands[1], [2, -60, 1]), 0);
    order(party, &["op Asker"]);
    turn(party, ASKER, "wants the same slab", top(&hands[1], SPOT), 0);
    turn(party, ASKER, "sits beside", top(&hands[1], [2, -60, 1]), 1);
    turn(party, OPERATOR, "sneaks", play::player_input(true), 0);
    turn(party, OPERATOR, "stops sneaking", play::player_input(false), 0);
    order(party, &["tp Operator 0.5 -60 0.5 270 0"]);
    turn(party, OPERATOR, "wants the stairs", top(&hands[0], [2, -60, 1]), 0);
    order(party, &["gamemode creative Operator"]);
    turn(party, OPERATOR, "breaks the stairs", hands[0].start([2, -60, 1]), 0);
    turn(party, ASKER, "takes the free slab", top(&hands[1], SPOT), 1);
    party.leave(ASKER);
    order(party, &["execute if entity @e[type=sit:entity_sit] run say a seat is left"]);
    let packet = top(&hands[0], SPOT);
    let before = seats(party.session(OPERATOR));
    party.step(OPERATOR, "sits where the other left", &[packet]);
    assert_eq!(seats(party.session(OPERATOR)) - before, 1, "the seat of a player who left is free");
    order(party, &["ride Operator dismount"]);
    // Back on a seat of its own, on a block that has been sat on since.
    party.join(ASKER);
    party.confirm_teleports(ASKER);
    // Operators are told who got up from what, with the seat's random UUID.
    order(party, &["deop Asker"]);
    order(party, &looks);
    let packet = top(&hands[0], SPOT);
    let before = seats(party.session(OPERATOR));
    party.step(OPERATOR, "sits down where the other came back", &[packet]);
    assert_eq!(seats(party.session(OPERATOR)) - before, 1, "a seat that was logged out on doesn't take the block");
    order(party, &looks);
    order(party, &["ride Asker dismount"]);
    order(party, &looks);
    order(party, &["ride Operator dismount", "tp Asker 0.5 -60 2.5 270 0"]);
    party.leave(ASKER);
    order(party, END);
}

fn leaves_seated(session: &mut Session) {
    start(session);
    run(session, &["setblock 2 -60 0 oak_slab"]);
    click(session, "sits down before leaving", top(&Sequence::default(), SPOT), true);
}

const BACK: &[&str] = &["data get entity @s Pos", "execute on vehicle run data get entity @s Pos", "execute as @e[type=sit:entity_sit] on passengers run say seated"];

fn gets_up_later(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, BACK);
    stand_up(session);
    run(session, END);
}

fn breaks_later(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, BACK);
    run(session, &["gamemode creative"]);
    session.step("breaks the slab it came back on", &[Sequence::default().start(SPOT)], STEP);
    run(session, BACK);
    stand_up(session);
    run(session, END);
}

fn sits_again(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    click(session, "clicks the slab it came back on", top(&Sequence::default(), SPOT), true);
    stand_up(session);
    run(session, END);
}

fn on_the_block(session: &mut Session) {
    start(session);
    run(session, HOVER);
    let hand = Sequence::default();
    run(session, &["setblock 2 -60 0 oak_slab"]);
    click(session, "clicks from beside", top(&hand, SPOT), false);
    for (from, sits) in [("tp @s 1.9 -59.5 0.5", false), ("tp @s 2.1 -59.5 0.9", true), ("tp @s 2.5 -59 0.5", true), ("tp @s 2.5 -58 0.5", false), ("tp @s 2.5 -59.5 -0.1", false)] {
        run(session, &[from]);
        click(session, &format!("clicks after {from}"), top(&hand, SPOT), sits);
        if sits {
            stand_up(session);
        }
    }
    run(session, END);
}

fn far(session: &mut Session) {
    start(session);
    run(session, &["setblock 5 -60 0 oak_slab"]);
    click(session, "clicks five blocks away", top(&Sequence::default(), [5, -60, 0]), true);
    stand_up(session);
    run(session, END);
}

fn odd(session: &mut Session) {
    start(session);
    let hand = Sequence::default();
    run(session, &["setblock 4 -60 0 oak_slab", "setblock 3 -60 0 oak_slab"]);
    click(session, "clicks four blocks away", top(&hand, [4, -60, 0]), false);
    click(session, "clicks three blocks away", top(&hand, [3, -60, 0]), true);
    stand_up(session);
    run(session, END);
}
