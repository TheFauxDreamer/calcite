//! Better End's mobs against the modpack's Fabric server (see `fabric.rs`), with every mob's luck following its id.
//!
//! `betterend-mobs-slimes`: End slimes of several sizes and looks at a player, a golem and in water, splitting, and
//! spawned from eggs in the biomes that change them.
//!
//! `betterend-mobs-fliers`: dragonflies and silk moths flying about, over a pit and home to a nest and a hive; moths
//! tempted, bred and led; and a nest and a hive that let moths out.
//!
//! `betterend-mobs-walkers`: shadow walkers about and at a player.
//!
//! `betterend-mobs-fish`: end fish and cubozoa in water and out of it, scooped up and let go again, touched, and
//! spawned from eggs.
//!
//! `betterend-mobs-drops`: what each of them leaves, by hand, with Looting and Fire Aspect, and in fire.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play::{self, UseItemRequest};

use super::aether::use_on;
use super::commands::{command_in_phase, run, step_ticks_at_once, step_ticks_in_phase, synced_command};
use super::interaction::{Sequence, select};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::{Script, compare_scenarios};
use super::spawned::last_spawned;

pub const SLIMES_GROUP: &str = "betterend-mobs-slimes";
pub const FLIERS_GROUP: &str = "betterend-mobs-fliers";
pub const WALKERS_GROUP: &str = "betterend-mobs-walkers";
pub const FISH_GROUP: &str = "betterend-mobs-fish";
pub const DROPS_GROUP: &str = "betterend-mobs-drops";

const SETTLE: Duration = Duration::from_millis(500);
const SLOW: Duration = Duration::from_millis(1500);
const DYING: u64 = 25;
const PERFORM_RESPAWN: i32 = 0;
const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "gamerule spawn_mobs false",
    "time set 6000",
    "tp @s 8.5 -60 8.5 0 0",
    "clear @s",
    "tick freeze",
];
/// A player who dies takes the chunks around along.
const STURDY: &[&str] = &["attribute @s minecraft:max_health base set 200", "effect give @s minecraft:instant_health 1 10"];
const GONE: &[&str] = &["kill @e[type=!player]"];

pub fn compare(group: &str, fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let script: Script = match group {
        SLIMES_GROUP => slimes,
        FLIERS_GROUP => fliers,
        WALKERS_GROUP => walkers,
        FISH_GROUP => fish,
        _ => drops,
    };
    compare_scenarios((fabric, None), (ours, None), group, &[(OPERATOR, script)])
}

fn begin(session: &mut Session, scene: &[&str]) {
    session.transcript.confirm_teleports = true;
    session.transcript.hide_combat_end = true;
    run(session, FIELD);
    run(session, scene);
}

/// Summons mobs, lets time pass between looks at them, and takes them away.
fn scene(session: &mut Session, mobs: &[&str], looks: &[&str], rounds: &[u64]) {
    let summoned = summon(session, mobs);
    watch(session, summoned, looks, rounds);
    clear(session, summoned);
}

/// Not all at once: a map of attributes has no order that lasts.
fn kept(session: &mut Session, tag: &str, fields: &[&str]) {
    for field in fields {
        run(session, &[&format!("data get entity @e[tag={tag},limit=1] {field}")]);
    }
}

fn attributes(session: &mut Session, tag: &str, names: &[&str]) {
    for name in names {
        run(session, &[&format!("attribute @e[tag={tag},limit=1] minecraft:{name} get")]);
    }
}

fn summon(session: &mut Session, mobs: &[&str]) -> u64 {
    let first = session.transcript.time_syncs + 1;
    mobs.iter().map(|mob| synced_command(session, mob, SETTLE)).min().unwrap_or(first)
}

fn watch(session: &mut Session, summoned: u64, looks: &[&str], rounds: &[u64]) {
    for ticks in rounds {
        step_ticks_in_phase(session, summoned, *ticks);
        run(session, looks);
    }
}

/// Death leaves drops, which split, and those die too.
fn clear(session: &mut Session, summoned: u64) {
    for _ in 0..3 {
        run(session, &["gamerule mob_drops false"]);
        command_in_phase(session, summoned, "kill @e[type=!player,type=!item]", SETTLE);
        step_ticks_in_phase(session, summoned, DYING);
    }
    run(session, GONE);
    run(session, &["gamerule mob_drops true", "tp @s 8.5 -60 8.5 0 0", "effect clear @s", "effect give @s minecraft:instant_health 1 5"]);
}

/// Takes everything away without a word: how the dying are heard and shown goes by when a step lands.
fn vanish(session: &mut Session) {
    let start = session.transcript.packets.len();
    run(session, &["gamerule mob_drops false"]);
    for _ in 0..3 {
        run(session, GONE);
        step_ticks_at_once(session, DYING);
    }
    run(session, &["gamerule mob_drops true"]);
    session.transcript.packets.truncate(start);
}

/// Told of again and again otherwise, whenever the player is next looked at.
const TRAVELLED: &[&str] = &["advancement grant @s only betterend:all_the_biomes"];
const SLIMES: &[&str] = &[
    r#"summon betterend:end_slime 8.5 -60 15.5 {UUID:[I;9,7,1,1],Size:1,Variant:2,Tags:["one"]}"#,
    r#"summon betterend:end_slime 14.5 -60 9.5 {UUID:[I;9,7,1,2],Size:0,Variant:3,Tags:["two"]}"#,
    r#"summon betterend:end_slime 0.5 -60 14.5 {UUID:[I;9,7,1,3],Size:3,Tags:["three"]}"#,
];
const SLIME_LOOKS: &[&str] = &[
    "data get entity @e[tag=one,limit=1] Pos",
    "data get entity @e[tag=two,limit=1] Pos",
    "data get entity @e[tag=three,limit=1] Pos",
    "data get entity @e[tag=three,limit=1] Rotation",
    "data get entity @s Health",
];
const SLIME_SPLIT: &str = "damage @e[tag=three,limit=1] 100 minecraft:player_attack by @s";
const WET_SLIMES: &[&str] = &[
    r#"summon betterend:end_slime 7.5 -62 16.5 {UUID:[I;9,7,1,4],Size:1,Variant:1,Tags:["one"]}"#,
    r#"summon betterend:end_slime 13.5 -60 16.5 {UUID:[I;9,7,1,5],Size:0,Tags:["two"]}"#,
    r#"summon minecraft:iron_golem 15.5 -60 20.5 {UUID:[I;9,7,1,6],Tags:["three"]}"#,
];
/// The biomes an End slime takes its look from, and one that says nothing of it.
const SLIME_BIOMES: [&str; 5] = ["betterend:foggy_mushroomland", "betterend:megalake", "betterend:megalake_grove", "betterend:amber_land", "minecraft:plains"];

fn slimes(session: &mut Session) {
    begin(session, &["gamemode survival", "difficulty normal"]);
    run(session, STURDY);
    let summoned = summon(session, SLIMES);
    kept(session, "one", &["Health", "Size", "Variant", "wasOnGround"]);
    kept(session, "three", &["Health", "Size", "Variant"]);
    attributes(session, "three", &["max_health", "attack_damage", "movement_speed", "follow_range"]);
    watch(session, summoned, SLIME_LOOKS, &[60, 60, 30]);
    command_in_phase(session, summoned, SLIME_SPLIT, SETTLE);
    step_ticks_in_phase(session, summoned, DYING);
    run(session, &[
        "execute if entity @e[type=betterend:end_slime]",
        r#"tellraw @s {"nbt":"Size","entity":"@e[type=betterend:end_slime]"}"#,
        r#"tellraw @s {"nbt":"Variant","entity":"@e[type=betterend:end_slime]"}"#,
        r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
    ]);
    run(session, &["gamemode creative"]);
    step_ticks_in_phase(session, summoned, 40);
    clear(session, summoned);
    run(session, &["fill 4 -62 13 14 -61 19 minecraft:water"]);
    scene(session, WET_SLIMES, SLIME_LOOKS, &[60, 60]);
    run(session, &["fill 4 -62 13 14 -62 19 minecraft:dirt", "fill 4 -61 13 14 -61 19 minecraft:grass_block"]);
    run(session, TRAVELLED);
    for biome in SLIME_BIOMES {
        spawned(session, "betterend:end_slime", biome, "Variant");
    }
}

/// One by itself, which its biome changes, and one from an egg.
fn spawned(session: &mut Session, kind: &str, biome: &str, tag: &str) {
    let (_, name) = kind.split_once(':').expect("the kind has a namespace");
    run(session, &[&format!("fillbiome 0 -64 8 15 -57 23 {biome}")]);
    let scaled = matches!(name, "end_fish" | "cubozoa");
    if !scaled {
        run(session, &[&format!("summon {kind} 8.5 -60 13.5"), &format!(r#"tellraw @s {{"nbt":"{tag}","entity":"@e[type={kind}]"}}"#)]);
        vanish(session);
    }
    let data = if scaled { format!(r#"[minecraft:entity_data={{id:"{kind}",Scale:21}}]"#) } else { String::new() };
    run(session, &[&format!("item replace entity @s weapon.mainhand with betterend:spawn_egg_{name}{data}")]);
    session.step(&format!("uses a {name}'s egg in {biome}"), &[select(0), Sequence::default().place_on_top([8, -61, 10])], SLOW);
    run(session, &[&format!(r#"tellraw @s {{"nbt":"{tag}","entity":"@e[type={kind}]"}}"#), &format!("data get entity @e[type={kind},limit=1] Pos")]);
    vanish(session);
}

const FLIERS: &[&str] = &[
    r#"summon betterend:dragonfly 6.5 -56 14.5 {UUID:[I;9,7,2,1],Tags:["one"]}"#,
    r#"summon betterend:dragonfly 12.5 -60 11.5 {UUID:[I;9,7,2,2],Rotation:[90f,0f],Tags:["two"]}"#,
    r#"summon betterend:silk_moth 3.5 -58 12.5 {UUID:[I;9,7,2,3],Tags:["three"]}"#,
    r#"summon betterend:silk_moth 14.5 -59 17.5 {UUID:[I;9,7,2,4],Rotation:[180f,0f],Age:-24000,Tags:["four"]}"#,
];
const FLIER_LOOKS: &[&str] = &[
    "data get entity @e[tag=one,limit=1] Pos",
    "data get entity @e[tag=two,limit=1] Pos",
    "data get entity @e[tag=three,limit=1] Pos",
    "data get entity @e[tag=four,limit=1] Pos",
    "data get entity @e[tag=one,limit=1] Rotation",
];
const HOMES: &[&str] = &[
    "setblock 3 -59 14 betterend:silk_moth_nest[active=true,facing=south,fullness=1]",
    "setblock 13 -59 14 betterend:silk_moth_hive[facing=south,fullness=1]",
];
const HOMING: &[&str] = &[
    r#"summon betterend:silk_moth 3.5 -58.5 18.5 {UUID:[I;9,7,2,5],HivePos:[I;3,-59,14],HiveWorld:"minecraft:overworld",Tags:["one"]}"#,
    r#"summon betterend:silk_moth 13.5 -58.5 18.5 {UUID:[I;9,7,2,6],HivePos:[I;13,-59,14],HiveWorld:"minecraft:overworld",Tags:["two"]}"#,
    r#"summon betterend:silk_moth 8.5 -58.5 18.5 {UUID:[I;9,7,2,7],HivePos:[I;8,-59,14],HiveWorld:"minecraft:overworld",Tags:["three"]}"#,
    r#"summon betterend:silk_moth 8.5 -58.5 12.5 {UUID:[I;9,7,2,8],HivePos:[I;8,-59,14],HiveWorld:"minecraft:the_end",Tags:["four"]}"#,
];
const HOME_LOOKS: &[&str] = &[
    "execute if entity @e[type=betterend:silk_moth]",
    "data get entity @e[tag=three,limit=1] HivePos",
    "data get entity @e[tag=four,limit=1] HiveWorld",
    "execute if block 3 -59 14 betterend:silk_moth_nest[fullness=2]",
    "execute if block 13 -59 14 betterend:silk_moth_hive[fullness=2]",
    "execute if block 13 -59 14 betterend:silk_moth_hive[fullness=3]",
];
const PARENTS: &[&str] = &[
    r#"summon betterend:silk_moth 8.5 -59.5 11.5 {UUID:[I;9,7,2,11],Tags:["one"]}"#,
    r#"summon betterend:silk_moth 9.5 -59.5 11.0 {UUID:[I;9,7,2,12],Tags:["two"]}"#,
    r#"summon betterend:dragonfly 10.5 -59.5 10.5 {UUID:[I;9,7,2,13],NoAI:1b,Tags:["three"]}"#,
];
const SPEED: &str = "gamerule random_tick_speed 400";

fn fliers(session: &mut Session) {
    begin(session, &["gamemode creative"]);
    let summoned = summon(session, FLIERS);
    kept(session, "three", &["Health", "Age", "InLove", "HivePos", "NoGravity"]);
    for tag in ["one", "three"] {
        attributes(session, tag, &["max_health", "flying_speed", "movement_speed", "follow_range"]);
    }
    attributes(session, "three", &["tempt_range"]);
    watch(session, summoned, FLIER_LOOKS, &[60, 60, 80, 100]);
    command_in_phase(session, summoned, "damage @e[tag=one,limit=1] 1 minecraft:player_attack by @s", SETTLE);
    step_ticks_in_phase(session, summoned, 20);
    clear(session, summoned);
    // High above the ground, and where there is none.
    scene(
        session,
        &[
            r#"summon betterend:dragonfly 8.5 -45 14.5 {UUID:[I;9,7,2,21],Tags:["one"]}"#,
            r#"summon betterend:silk_moth 4.5 -45 14.5 {UUID:[I;9,7,2,22],Tags:["two"]}"#,
        ],
        &FLIER_LOOKS[..2],
        &[100, 100],
    );
    run(session, HOMES);
    scene(session, HOMING, HOME_LOOKS, &[80, 80, 80]);
    tamed(session);
    run(session, HOMES);
    hatching(session);
}

/// Moths by hand: tempted with a berry, fed until they breed, and on a lead, which a dragonfly isn't put on.
fn tamed(session: &mut Session) {
    run(session, &["gamemode survival", "item replace entity @s hotbar.0 with betterend:blossom_berry 8", "item replace entity @s hotbar.1 with minecraft:lead 3"]);
    session.step("holds a berry", &[select(0)], SETTLE);
    let summoned = summon(session, PARENTS);
    let kind = calcite_data::entity_type_id("betterend:silk_moth").expect("the modpack has the moth") as i32;
    let moths: Vec<i32> = session.transcript.spawned.iter().rev().filter(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).take(2).collect();
    let [second, first] = moths[..] else {
        return session.transcript.note(format!("two moths were to be summoned, not {moths:?}"));
    };
    let dragonfly = last_spawned(session, "betterend:dragonfly");
    step_ticks_in_phase(session, summoned, 40);
    use_on(session, "feeds a moth", 0, first);
    use_on(session, "feeds the other moth", 0, second);
    use_on(session, "feeds a dragonfly", 0, dragonfly);
    run(session, &["data get entity @e[tag=one,limit=1] InLove", "data get entity @s SelectedItem"]);
    watch(session, summoned, &["execute if entity @e[type=betterend:silk_moth]", "data get entity @e[tag=one,limit=1] Pos"], &[60, 60, 60]);
    use_on(session, "leads a dragonfly", 1, dragonfly);
    use_on(session, "leads a moth", 1, first);
    run(session, &["data get entity @e[tag=one,limit=1] leash", "data get entity @e[tag=three,limit=1] leash"]);
    watch(session, summoned, &["data get entity @e[tag=one,limit=1] Pos"], &[40]);
    clear(session, summoned);
    run(session, &["clear @s", "gamemode creative"]);
}

/// A nest and a hive whose time has come, and which are full of moths in the end. Freezing puts the levels' luck back.
fn hatching(session: &mut Session) {
    run(session, &["tick freeze", SPEED]);
    let summoned = session.transcript.time_syncs + 1;
    watch(session, summoned, &["execute if entity @e[type=betterend:silk_moth]", "data get entity @e[type=betterend:silk_moth,limit=1,sort=nearest] HivePos"], &[20, 60]);
    run(session, &["gamerule random_tick_speed 0"]);
    clear(session, summoned);
    run(session, &["setblock 3 -59 14 minecraft:air", "setblock 13 -59 14 minecraft:air"]);
}

const WALKERS: &[&str] = &[
    r#"summon betterend:shadow_walker 8.5 -60 18.5 {UUID:[I;9,7,3,1],Tags:["one"]}"#,
    r#"summon betterend:shadow_walker 2.5 -60 3.5 {UUID:[I;9,7,3,2],Tags:["two"]}"#,
];
const WALKER_LOOKS: &[&str] = &["data get entity @e[tag=one,limit=1] Pos", "data get entity @e[tag=two,limit=1] Pos", "data get entity @s Health", "data get entity @s active_effects"];

fn walkers(session: &mut Session) {
    begin(session, &["gamemode creative", "difficulty normal"]);
    let summoned = summon(session, WALKERS);
    attributes(session, "one", &["max_health", "attack_damage", "movement_speed", "follow_range", "armor", "spawn_reinforcements"]);
    watch(session, summoned, &WALKER_LOOKS[..2], &[100, 100, 100]);
    clear(session, summoned);
    run(session, &["gamemode survival"]);
    run(session, STURDY);
    let summoned = summon(session, WALKERS);
    watch(session, summoned, WALKER_LOOKS, &[60, 60, 80]);
    command_in_phase(session, summoned, "damage @e[tag=one,limit=1] 5 minecraft:player_attack by @s", SETTLE);
    watch(session, summoned, WALKER_LOOKS, &[40]);
    command_in_phase(session, summoned, "damage @e[tag=one,limit=1] 100 minecraft:player_attack by @s", SETTLE);
    step_ticks_in_phase(session, summoned, DYING);
    clear(session, summoned);
}

/// How big a fish is, and how an end fish looks, is drawn before its luck is known. A client is only told of what differs from
/// that, so all of these are ones that are never drawn.
const POND: &[&str] = &["gamemode creative", "fill 4 -62 13 14 -61 23 minecraft:water"];
const SHOAL: &[&str] = &[
    r#"summon betterend:end_fish 6.5 -62 15.5 {UUID:[I;9,7,4,1],Variant:7,Scale:16,Tags:["one"]}"#,
    r#"summon betterend:end_fish 8.5 -62 17.5 {UUID:[I;9,7,4,2],Variant:6,Scale:20,Tags:["two"]}"#,
    r#"summon betterend:cubozoa 11.5 -62 20.5 {UUID:[I;9,7,4,3],Variant:1,Scale:17,Tags:["three"]}"#,
    r#"summon betterend:cubozoa 12.5 -62 16.5 {UUID:[I;9,7,4,4],Variant:0,Scale:-8,Tags:["four"]}"#,
    r#"summon betterend:end_fish 2.5 -60 10.5 {UUID:[I;9,7,4,5],Variant:5,Scale:18,Tags:["dry"]}"#,
    r#"summon betterend:cubozoa 14.5 -60 8.5 {UUID:[I;9,7,4,6],Variant:5,Scale:18,Tags:["dry"]}"#,
];
const SHOAL_LOOKS: &[&str] = &[
    "data get entity @e[tag=one,limit=1] Pos",
    "data get entity @e[tag=two,limit=1] Pos",
    "data get entity @e[tag=three,limit=1] Pos",
    "data get entity @e[tag=four,limit=1] Pos",
];
const DOWNWARD: [f32; 2] = [0.0, 60.0];

fn fish(session: &mut Session) {
    begin(session, POND);
    let summoned = summon(session, SHOAL);
    for tag in ["one", "three"] {
        kept(session, tag, &["Health", "Variant", "Scale", "FromBucket", "Air"]);
        attributes(session, tag, &["max_health", "movement_speed", "follow_range", "scale"]);
    }
    watch(session, summoned, SHOAL_LOOKS, &[60, 60, 80]);
    clear(session, summoned);
    scooped(session);
    run(session, &["gamemode creative"]);
    run(session, TRAVELLED);
    for biome in ["betterend:sulphur_springs", "minecraft:plains"] {
        spawned(session, "betterend:cubozoa", biome, "Variant");
    }
    spawned(session, "betterend:end_fish", "betterend:sulphur_springs", "Variant");
    touched(session);
}

fn scooped(session: &mut Session) {
    run(session, &["gamemode survival", "tp @s 8.5 -60 11.5 0 60"]);
    for (kind, data) in [("betterend:end_fish", r#"Variant:7,Scale:19,CustomName:"Finn","#), ("betterend:cubozoa", "Variant:1,Scale:22,")] {
        run(session, &["item replace entity @s hotbar.0 with minecraft:water_bucket", &format!(r#"summon {kind} 8.5 -61.5 14.0 {{NoAI:1b,{data}UUID:[I;9,7,4,9]}}"#)]);
        let target = last_spawned(session, kind);
        use_on(session, &format!("scoops up {kind}"), 0, target);
        run(session, &["data get entity @s SelectedItem", &format!("execute if entity @e[type={kind}]")]);
        // Out of reach of what stings again and again.
        run(session, &["gamemode creative"]);
        let request = UseItemRequest { hand: 0, sequence: Sequence::default().next(), yaw: DOWNWARD[0], pitch: DOWNWARD[1] };
        // It is a new one, whose looks are drawn before its luck is known.
        let start = session.transcript.packets.len();
        session.step(&format!("lets go of {kind}"), &[play::use_item(&request)], SLOW);
        session.transcript.packets.truncate(start);
        for tag in ["FromBucket", "CustomName", "Pos"] {
            run(session, &[&format!("data get entity @e[type={kind},limit=1] {tag}")]);
        }
        vanish(session);
        run(session, &["gamemode survival"]);
    }
    run(session, &["clear @s", "tp @s 8.5 -60 8.5 0 0"]);
}

const SWARM: &str = r#"summon betterend:cubozoa 8.5 -60 13.0 {NoAI:1b,UUID:[I;9,7,4,10],Scale:18,Tags:["one"]}"#;
const BESIDE: &str = "tp @s 8.5 -60 12.6 0 0";
const AWAY: &str = "tp @s 8.5 -60 8.5 0 0";

/// A player beside a cubozoa, whose stings come again and again and are poisonous by luck; and one whom the first kills.
fn touched(session: &mut Session) {
    run(session, STURDY);
    run(session, &["forceload add 0 0 15 15", "scoreboard objectives add stings dummy", SWARM, "gamerule log_admin_commands false", "gamemode survival"]);
    let start = session.transcript.packets.len();
    run(session, &[BESIDE]);
    for _ in 0..60 {
        run(session, &[r#"execute if entity @s[nbt={active_effects:[{id:"minecraft:poison",amplifier:0b}]}] run scoreboard players set poisoned stings 1"#]);
    }
    run(session, &[AWAY]);
    session.step("gets over it", &[], SLOW);
    session.transcript.packets.truncate(start);
    run(session, &[
        "gamerule log_admin_commands true",
        "scoreboard players get poisoned stings",
        "execute unless entity @s[nbt={Health:200f}]",
        "gamemode creative",
        "attribute @s minecraft:max_health base reset",
        "effect give @s minecraft:instant_health 1 10",
        "damage @s 19.6 minecraft:out_of_world",
    ]);
    session.step("leaves creative away from the cubozoa", &[play::chat_command("gamemode survival")], SLOW);
    session.step("steps beside the cubozoa", &[play::chat_command(BESIDE)], SLOW);
    vanish(session);
    session.step("respawns after the sting", &[play::client_command(PERFORM_RESPAWN)], SLOW);
    run(session, &["gamemode creative", "forceload remove 0 0 15 15"]);
}

const VICTIMS: [(&str, &str); 7] = [
    ("end_slime", "Size:3,"),
    ("end_slime", "Size:0,"),
    ("silk_moth", ""),
    ("dragonfly", ""),
    ("shadow_walker", ""),
    ("end_fish", "Variant:5,Scale:18,"),
    ("cubozoa", "Scale:18,"),
];
const SWORDS: [&str; 4] = [
    "minecraft:air",
    r#"minecraft:diamond_sword[enchantments={"minecraft:looting":1}]"#,
    r#"minecraft:diamond_sword[enchantments={"minecraft:looting":3}]"#,
    r#"minecraft:diamond_sword[enchantments={"minecraft:fire_aspect":1}]"#,
];
/// By a player's hand, by nobody's, by fire's, and by nobody's once a player has hurt it.
const DEATHS: [&[&str]; 4] = [
    &["damage @e[tag=victim,limit=1] 200 minecraft:player_attack by @s"],
    &["damage @e[tag=victim,limit=1] 200 minecraft:generic"],
    &["damage @e[tag=victim,limit=1] 200 minecraft:in_fire"],
    &["damage @e[tag=victim,limit=1] 0.5 minecraft:player_attack by @s", "damage @e[tag=victim,limit=1] 200 minecraft:generic"],
];

fn drops(session: &mut Session) {
    begin(session, &["difficulty normal", "gamemode creative", "gamerule send_command_feedback false"]);
    for sword in SWORDS {
        run(session, &[&format!("item replace entity @s weapon.mainhand with {sword}")]);
        // Fabric draws what is left before the experience, and Calcite after it when it isn't the player's own blow that
        // kills. That only shows where there is luck in it, so it is left to the sword that leaves none.
        let deaths = if sword.contains(r#"looting":3"#) { &DEATHS[..] } else { &DEATHS[..3] };
        for death in deaths {
            for (index, (kind, data)) in VICTIMS.into_iter().enumerate() {
                run(session, &[&format!(r#"summon betterend:{kind} {}.5 -60 14.5 {{NoAI:1b,{data}Tags:["victim"]}}"#, index * 2)]);
                run(session, death);
                run(session, &["tag @e remove victim"]);
            }
            run(session, &[
                "gamerule send_command_feedback true",
                r#"tellraw @s {"nbt":"Item","entity":"@e[type=item]"}"#,
                r#"tellraw @s {"nbt":"Pos","entity":"@e[type=item]"}"#,
                r#"tellraw @s {"nbt":"Motion","entity":"@e[type=item]"}"#,
                r#"tellraw @s {"nbt":"Value","entity":"@e[type=experience_orb]"}"#,
                "gamerule send_command_feedback false",
                "kill @e[type=!player]",
            ]);
        }
    }
    run(session, &["gamerule send_command_feedback true", "clear @s"]);
}
