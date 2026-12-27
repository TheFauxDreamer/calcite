//! The Aether's hostile mobs against the modpack's Fabric server (see `fabric.rs`).
//!
//! `aether-monsters`: each one summoned, hurt, struck and killed; aechor plants milked of their poison, on ground they
//! don't grow on, and shooting; a cockatrice gliding down; mimics and fire minions at a pig; swets dissolving, ridden by
//! a friend and swallowing a player; sentries waking and blowing up; whirlwinds passing by, dyed and running out.
//!
//! `aether-valkyrie`: valkyries talked to with and without victory medals, provoked, at a pig, beside one that is out
//! of their reach, and slain.
//!
//! What a mob does with its wits hangs on luck, so those are out of the player's sight and only asked what luck can't
//! change.

use std::net::SocketAddr;

use calcite_protocol::play;

use super::aether::{EMPTY_SLOT, MOB_SETTLE, hex_of, jump_key, leave_nothing, summon, sweep, use_on};
use super::commands::{run, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence, select};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const MONSTERS_GROUP: &str = "aether-monsters";
pub const VALKYRIE_GROUP: &str = "aether-valkyrie";
const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "gamerule mob_drops false",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "tick freeze",
    "forceload add 384 -16 431 31",
];
const FOES: [&str; 8] = ["zephyr", "aechor_plant", "cockatrice", "mimic", "fire_minion", "sentry", "blue_swet", "golden_swet"];
const HIT: &str = "damage @e[tag=foe,limit=1] 1 minecraft:player_attack by @s";
const FOE_HEALTH: &str = "data get entity @e[tag=foe,limit=1] Health";

pub fn compare_monsters(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), MONSTERS_GROUP, &[(OPERATOR, monsters)])
}

fn monsters(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.attributes_last = true;
    run(session, FIELD);
    run(session, &["setblock 3 -61 4 aether:aether_grass_block"]);
    for foe in FOES {
        still(session, foe);
    }
    plants(session);
    gliding(session);
    biting(session);
    swets(session);
    sentries(session);
    winds(session);
    leave_nothing(session, &["kill @e[tag=foe]", "kill @e[tag=bait]"]);
    run(session, &["forceload remove 384 -16 431 31"]);
    storming(session);
}

/// A zephyr held in the player's sight shoots at them; when, and how often, is luck. Last, as each shot takes an id.
fn storming(session: &mut Session) {
    run(session, &[
        "scoreboard objectives add storms dummy",
        "gamerule log_admin_commands false",
        "gamemode survival",
        "tp @s 0.5 -60 0.5 0 0",
    ]);
    let start = session.transcript.packets.len();
    run(session, &[r#"summon minecraft:armor_stand 0.5 -57 14.5 {NoGravity:1b,Invisible:1b,Marker:1b,Tags:["foe"],Passengers:[{id:"aether:zephyr",Silent:1b,Tags:["foe"]}]}"#]);
    for _ in 0..40 {
        step_ticks_at_once(session, 5);
        run(session, &["execute if entity @e[type=aether:zephyr_snowball] run scoreboard players set shot storms 1"]);
    }
    leave_nothing(session, &["kill @e[tag=foe]", "kill @e[type=aether:zephyr_snowball]"]);
    session.transcript.packets.truncate(start);
    run(session, &["gamerule log_admin_commands true", "scoreboard players get shot storms", "tp @s 0.5 -60 0.5 0 0"]);
}

/// One that stands still, in the player's sight.
fn still(session: &mut Session, foe: &str) {
    let kind = format!("aether:{foe}");
    let summoned = summon(session, &kind, &[&format!(r#"summon {kind} 3.5 -60 4.5 {{NoAI:1b,OnGround:1b,Rotation:[40f,0f],UUID:[I;1,2,6,1],Tags:["foe"]}}"#)]);
    let [id] = summoned[..] else {
        return session.transcript.note(format!("one {foe} was to be summoned, not {summoned:?}"));
    };
    run(session, &["data get entity @e[tag=foe,limit=1] attributes", FOE_HEALTH]);
    step_ticks_at_once(session, 2);
    use_on(session, &format!("strokes the {foe}"), EMPTY_SLOT, id);
    session.step(&format!("strikes the {foe}"), &[play::attack(id), super::sight::punch()], MOB_SETTLE);
    run(session, &[FOE_HEALTH]);
    step_ticks_at_once(session, 12);
    run(session, &[HIT, "damage @e[tag=foe,limit=1] 1 minecraft:in_fire", FOE_HEALTH]);
    if foe == "fire_minion" {
        run(session, &[r#"summon minecraft:snowball 3.5 -59.0 2.5 {Tags:["bait"],Motion:[0.0d,0.0d,1.0d]}"#]);
        step_ticks_at_once(session, 12);
        run(session, &[FOE_HEALTH]);
    }
    run(session, &["damage @e[tag=foe,limit=1] 1000 minecraft:player_attack by @s"]);
    step_ticks_at_once(session, 25);
    run(session, &["execute if entity @e[tag=foe]"]);
}

const PLANTS: &[&str] = &[
    "give @s aether:skyroot_bucket 4",
    r#"summon aether:aechor_plant 3.5 -60 4.5 {NoAI:1b,Size:3,UUID:[I;1,2,6,2],Tags:["foe","milked"]}"#,
];
/// One on ground it doesn't grow on, and one that a pig has hurt.
const ROOTED: &[&str] = &[
    "setblock 400 -61 0 aether:aether_grass_block",
    "setblock 410 -61 0 minecraft:stone",
    r#"summon aether:aechor_plant 410.5 -60 0.5 {Tags:["foe","lost"]}"#,
    r#"summon aether:aechor_plant 400.5 -60 0.5 {Size:2,UUID:[I;1,2,6,8],Tags:["foe","archer"]}"#,
    r#"summon minecraft:pig 400.5 -60 4.5 {NoAI:1b,Silent:1b,Health:200f,attributes:[{id:"minecraft:max_health",base:200.0d}],Tags:["bait","mark"]}"#,
    "data get entity @e[tag=archer,limit=1]",
    "damage @e[tag=archer,limit=1] 1 minecraft:mob_attack by @e[tag=mark,limit=1]",
];

fn plants(session: &mut Session) {
    let milked = summon(session, "aether:aechor_plant", PLANTS);
    let [milked] = milked[..] else {
        return session.transcript.note(format!("one aechor plant was to be summoned, not {milked:?}"));
    };
    for label in ["takes its poison", "takes the rest", "finds no more"] {
        use_on(session, label, 0, milked);
        run(session, &["data get entity @s Inventory"]);
    }
    run(session, &["clear @s", "kill @e[tag=milked]"]);
    step_ticks_at_once(session, 25);
    run(session, ROOTED);
    step_ticks_at_once(session, 30);
    run(session, &["execute if entity @e[tag=lost]"]);
    step_ticks_at_once(session, 190);
    run(session, &["execute if entity @e[tag=mark,nbt={Health:200f}]", "data get entity @e[tag=archer,limit=1] Pos", "kill @e[tag=foe]", "kill @e[tag=bait]", "kill @e[type=aether:poison_needle]"]);
}

/// A cockatrice in a shaft too narrow to stray in.
const SHAFT: &[&str] = &[
    "fill 391 -61 -1 393 -26 1 minecraft:barrier outline",
    "fill 392 -60 0 392 -27 0 minecraft:air",
    r#"summon aether:cockatrice 392.5 -30 0.5 {Silent:1b,Tags:["foe","glider"]}"#,
    r#"summon aether:cockatrice 400.5 -60 0.5 {Silent:1b,NoAI:1b,OnGround:1b,Tags:["foe"]}"#,
];

fn gliding(session: &mut Session) {
    run(session, SHAFT);
    for _ in 0..4 {
        step_ticks_at_once(session, 20);
        run(session, &["data get entity @e[tag=glider,limit=1] Pos[1]", "data get entity @e[tag=glider,limit=1] Motion[1]"]);
    }
    step_ticks_at_once(session, 200);
    step_ticks_at_once(session, 100);
    run(session, &["data get entity @e[tag=glider,limit=1] Pos[1]", "data get entity @e[tag=glider,limit=1] Health", "kill @e[tag=foe]", "fill 391 -61 -1 393 -26 1 minecraft:air"]);
}

/// Each with a pig that has hurt it, in a pen.
fn biting(session: &mut Session) {
    for biter in ["mimic", "fire_minion", "cockatrice"] {
        run(session, &[
            "fill 399 -61 -1 405 -57 5 minecraft:barrier outline",
            "fill 400 -60 0 404 -58 4 minecraft:air",
            &format!(r#"summon aether:{biter} 401.5 -60 1.5 {{Silent:1b,Tags:["foe","biter"]}}"#),
            r#"summon minecraft:pig 403.5 -60 3.5 {NoAI:1b,Silent:1b,Tags:["bait","bitten"]}"#,
            "damage @e[tag=biter,limit=1] 1 minecraft:mob_attack by @e[tag=bitten,limit=1]",
        ]);
        for _ in 0..4 {
            step_ticks_at_once(session, 90);
            // Told in the feedback of a command that has none when the pig is gone: silence for both servers.
            run(session, &["execute as @e[tag=bitten,limit=1] run damage @e[tag=biter,limit=1] 0.5 minecraft:mob_attack by @s"]);
        }
        let start = session.transcript.packets.len();
        run(session, &["execute if entity @e[tag=bitten,nbt={Health:10f}]"]);
        let told = session.transcript.packets.split_off(start);
        session.transcript.packets.retain(|entry| !entry.contains(&hex_of("commands.damage.success")));
        session.transcript.packets.extend(told);
        run(session, &["kill @e[tag=foe]", "kill @e[tag=bait]", "kill @e[type=aether:poison_needle]", "fill 399 -61 -1 405 -57 5 minecraft:air"]);
    }
}

fn swets(session: &mut Session) {
    let hand = Sequence::default();
    // One in water dissolves.
    run(session, &[
        "fill 2 -60 3 4 -59 5 minecraft:glass",
        "setblock 3 -60 4 minecraft:water",
        r#"summon aether:blue_swet 3.5 -60 4.5 {NoAI:1b,Silent:1b,UUID:[I;1,2,6,3],Tags:["foe","wet"]}"#,
    ]);
    for _ in 0..3 {
        step_ticks_at_once(session, 5);
        run(session, &["data get entity @e[tag=wet,limit=1] WaterDamageScale", "data get entity @e[tag=wet,limit=1] Air", FOE_HEALTH]);
    }
    step_ticks_at_once(session, 40);
    run(session, &["execute if entity @e[tag=wet]", "fill 2 -60 3 4 -59 5 minecraft:air"]);
    // One that has swallowed a player leaps thrice and bursts.
    let start = session.transcript.packets.len();
    run(session, &[
        "fill 2 -61 2 9 -40 9 minecraft:barrier outline",
        r#"summon aether:blue_swet 5.5 -60 5.5 {Silent:1b,Tags:["foe","hungry"]}"#,
        "ride @s mount @e[tag=hungry,limit=1]",
    ]);
    step_ticks_at_once(session, 200);
    step_ticks_at_once(session, 200);
    session.transcript.packets.truncate(start);
    run(session, &["execute if entity @e[tag=hungry]", "execute on vehicle run data get entity @s Tags", "gamemode creative", "fill 2 -61 2 9 -40 9 minecraft:air", "fill 2 -61 2 9 -61 9 minecraft:grass_block", "tp @s 0.5 -60 0.5 0 0", "gamemode survival", "effect give @s minecraft:instant_health 1 10"]);
    // A player who wears a swet cape gets on.
    let swet = summon(session, "aether:golden_swet", &[r#"summon aether:golden_swet 2.5 -60 1.5 {NoAI:1b,Silent:1b,OnGround:1b,UUID:[I;1,2,6,4],Tags:["foe","steed"]}"#]);
    let [swet] = swet[..] else {
        return session.transcript.note(format!("one swet was to be summoned, not {swet:?}"));
    };
    use_on(session, "strokes a swet as a stranger", EMPTY_SLOT, swet);
    run(session, &["give @s aether:swet_cape"]);
    session.step("puts on a swet cape", &[select(0), hand.use_item(MAIN_HAND, [0.0, 0.0])], MOB_SETTLE);
    use_on(session, "rides a swet", EMPTY_SLOT, swet);
    run(session, &["data get entity @e[tag=steed,limit=1] Pos", "data get entity @s Pos"]);
    let start = session.transcript.packets.len();
    // It hops for as long as the key is down, so it is never quiet.
    session.step_for("holds the jump key", &[jump_key(session, true)], MOB_SETTLE);
    let mut held: Vec<String> = Vec::new();
    for entry in session.transcript.packets.split_off(start) {
        if !held.contains(&entry) {
            held.push(entry);
        }
    }
    session.transcript.packets.extend(held);
    session.step("lets go of the jump key", &[jump_key(session, false)], MOB_SETTLE);
    session.step("gets off", &[play::player_input(true)], MOB_SETTLE);
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    run(session, &["tp @s 0.5 -60 0.5 0 0", "kill @e[tag=steed]"]);
    step_ticks_at_once(session, 25);
}

/// One far off that sleeps, one that wakes, and one that blows up at the player who is too near.
fn sentries(session: &mut Session) {
    run(session, &[
        "gamerule block_drops false",
        r#"summon aether:sentry 400.5 -60 0.5 {NoAI:1b,Silent:1b,OnGround:1b,Tags:["foe","asleep"]}"#,
        r#"summon aether:sentry 5.5 -60 5.5 {NoAI:1b,Silent:1b,OnGround:1b,UUID:[I;1,2,6,5],Tags:["foe","awake"]}"#,
        "data get entity @e[tag=awake,limit=1]",
    ]);
    step_ticks_at_once(session, 10);
    step_ticks_at_once(session, 30);
    run(session, &["kill @e[tag=awake]"]);
    step_ticks_at_once(session, 25);
    run(session, &[r#"summon aether:sentry 0.5 -60 1.5 {NoAI:1b,Silent:1b,OnGround:1b,UUID:[I;1,2,6,6],Tags:["foe","near"]}"#]);
    step_ticks_at_once(session, 40);
    run(session, &["execute if entity @e[tag=near]", "execute if entity @e[tag=asleep]", "data get entity @s Health", "kill @e[tag=foe]", "fill -8 -63 -8 9 -62 9 minecraft:dirt", "fill -8 -61 -8 9 -61 9 minecraft:grass_block", "tp @s 0.5 -60 0.5 0 0", "gamerule block_drops true"]);
}

/// Which way each goes is told to it: a bearing of nought would have it draw one.
const WINDS: &[&str] = &[
    r#"summon aether:whirlwind 390.5 -60 0.5 {"Movement Angle":30f,"Movement Curve":1.5f,"Life Left":400,Color:77,Tags:["foe","passing"]}"#,
    r#"summon minecraft:pig 412.5 -60 10.5 {NoAI:1b,Silent:1b,Tags:["bait","drawn"]}"#,
    r#"summon aether:whirlwind 412.5 -60 12.0 {NoAI:1b,"Movement Angle":120f,"Life Left":400,Tags:["foe","drawing"]}"#,
    r#"summon aether:evil_whirlwind 420.5 -60 -8.5 {"Movement Angle":60f,"Movement Curve":-1.5f,"Life Left":25,Tags:["foe","ending"]}"#,
    r#"summon minecraft:item 412.5 -59 13.0 {Item:{id:"minecraft:stick",count:1},Tags:["bait","straw"]}"#,
];
const WINDS_SEEN: &[&str] = &[
    "data get entity @e[tag=passing,limit=1] Pos",
    "data get entity @e[tag=passing,limit=1] Motion",
    r#"data get entity @e[tag=passing,limit=1] "Life Left""#,
    "data get entity @e[tag=drawn,limit=1] Motion",
    "data get entity @e[tag=drawn,limit=1] Pos",
    "data get entity @e[tag=straw,limit=1] Pos",
    "execute if entity @e[tag=ending]",
];

fn winds(session: &mut Session) {
    let wind = summon(session, "aether:whirlwind", &["give @s minecraft:red_dye 2", r#"summon aether:whirlwind 3.5 -60 6.5 {NoAI:1b,"Life Left":2000,UUID:[I;1,2,6,7],Tags:["foe","dyed"]}"#]);
    let [wind] = wind[..] else {
        return session.transcript.note(format!("one whirlwind was to be summoned, not {wind:?}"));
    };
    use_on(session, "can't dye it", 0, wind);
    run(session, &["gamemode creative"]);
    use_on(session, "dyes it", 0, wind);
    session.step("strikes it", &[play::attack(wind), super::sight::punch()], MOB_SETTLE);
    run(session, &["data get entity @e[tag=dyed,limit=1] Color", "gamemode survival", "damage @e[tag=dyed,limit=1] 50 minecraft:generic", "clear @s", "kill @e[tag=dyed]"]);
    run(session, WINDS);
    for _ in 0..4 {
        step_ticks_at_once(session, 10);
        run(session, WINDS_SEEN);
    }
    // The player's fight with all these is over by the wall clock.
    session.transcript.packets.retain(|entry| !entry.starts_with("player_combat_end"));
}

const VALKYRIE: &str = "aether:valkyrie";
/// Whose words are its own luck, but not when it is shown medals.
const HALL: &[&str] = &[
    "give @s aether:victory_medal 10",
    "give @s minecraft:stick",
    r#"summon aether:valkyrie 2.5 -60 1.5 {NoAI:1b,OnGround:1b,UUID:[I;1,2,7,1],Tags:["foe","first"]}"#,
    r#"summon aether:valkyrie -1.5 -60 1.5 {NoAI:1b,OnGround:1b,UUID:[I;1,2,7,2],Tags:["foe","second"]}"#,
    r#"summon aether:valkyrie 0.5 -60 3.0 {NoAI:1b,OnGround:1b,UUID:[I;1,2,7,3],Tags:["foe","third"]}"#,
    r#"summon aether:valkyrie -1.5 -60 -1.5 {NoAI:1b,OnGround:1b,UUID:[I;1,2,7,4],Tags:["foe","fourth"]}"#,
    "data get entity @e[tag=first,limit=1] attributes",
];

pub fn compare_valkyrie(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), VALKYRIE_GROUP, &[(OPERATOR, valkyries)])
}

/// Which of its three lines a valkyrie has for the occasion is its luck.
fn forget_lines(session: &mut Session) {
    let occasions = ["dialog.attack.", "dialog.defeated.", "dialog.playerdeath.", "dialog."].map(hex_of);
    for entry in &mut session.transcript.packets {
        for occasion in &occasions {
            for line in ["31", "32", "33"] {
                *entry = entry.replace(&format!("{occasion}{line}"), &format!("{occasion}line"));
            }
        }
    }
}

fn valkyries(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.attributes_last = true;
    run(session, FIELD);
    let hall = summon(session, VALKYRIE, HALL);
    let [first, second, third, fourth] = hall[..] else {
        return session.transcript.note(format!("four valkyries were to be summoned, not {hall:?}"));
    };
    use_on(session, "shows ten medals", 0, first);
    use_on(session, "shows them again at once", 0, first);
    run(session, &["data get entity @e[tag=first,limit=1] Rotation", "item replace entity @s hotbar.0 with aether:victory_medal 5"]);
    use_on(session, "shows five medals", 0, second);
    run(session, &["item replace entity @s hotbar.0 with aether:victory_medal"]);
    use_on(session, "shows one medal", 0, third);
    use_on(session, "shows a stick", 1, fourth);
    session.step("provokes one", &[play::attack(third), super::sight::punch()], MOB_SETTLE);
    step_ticks_at_once(session, 2);
    run(session, &["damage @e[tag=second,limit=1] 1000 minecraft:player_attack by @s", "damage @e[tag=fourth,limit=1] 1000 minecraft:generic"]);
    step_ticks_at_once(session, 25);
    run(session, &["difficulty peaceful", "difficulty normal", "execute if entity @e[tag=foe]", "gamerule mob_drops true", "clear @s"]);
    leave_nothing(session, &["kill @e[tag=foe]"]);
    forget_lines(session);
    fighting(session);
    leaping(session);
    leave_nothing(session, &["kill @e[tag=foe]", "kill @e[tag=bait]"]);
    sweep(session);
    run(session, &["forceload remove 384 -16 431 31"]);
}

/// One with a pig that keeps hurting it, in a pen.
fn fighting(session: &mut Session) {
    run(session, &[
        "fill 399 -61 -1 407 -51 7 minecraft:barrier outline",
        r#"summon aether:valkyrie 401.5 -60 1.5 {Silent:1b,UUID:[I;1,2,7,5],Tags:["foe","fighter"]}"#,
        r#"summon minecraft:pig 405.5 -60 5.5 {NoAI:1b,Silent:1b,Health:400f,attributes:[{id:"minecraft:max_health",base:400.0d}],UUID:[I;1,2,7,6],Tags:["bait","mark"]}"#,
    ]);
    hurt_repeatedly(session, "fighter", "mark", 4);
    run(session, &["execute if entity @e[tag=mark,nbt={Health:400f}]", "execute if entity @e[tag=fighter]", "kill @e[tag=foe]", "kill @e[tag=bait]", "fill 399 -61 -1 407 -51 7 minecraft:air"]);
}

/// One whose foe is up where only a leap through nothing gets it.
fn leaping(session: &mut Session) {
    run(session, &[
        "fill 410 -46 10 420 -46 20 aether:locked_angelic_stone",
        r#"summon aether:valkyrie 422.5 -60 15.5 {Silent:1b,UUID:[I;1,2,7,7],Tags:["foe","leaper"]}"#,
        r#"summon minecraft:pig 415.5 -45 15.5 {NoAI:1b,Silent:1b,Health:400f,attributes:[{id:"minecraft:max_health",base:400.0d}],UUID:[I;1,2,7,8],Tags:["bait","perched"]}"#,
        "attribute @e[tag=leaper,limit=1] minecraft:follow_range base set 48",
    ]);
    hurt_repeatedly(session, "leaper", "perched", 14);
    run(session, &["execute if entity @e[tag=perched,nbt={Health:400f}]", "execute if entity @e[tag=leaper]", "kill @e[tag=foe]", "kill @e[tag=bait]", "fill 410 -46 10 420 -46 20 minecraft:air"]);
}

/// So that it never forgets who hurt it.
fn hurt_repeatedly(session: &mut Session, foe: &str, by: &str, times: usize) {
    for _ in 0..times {
        run(session, &[&format!("damage @e[tag={foe},limit=1] 1 minecraft:mob_attack by @e[tag={by},limit=1]")]);
        step_ticks_at_once(session, 50);
    }
}
