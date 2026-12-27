//! The Aether against the modpack's Fabric server (see `fabric.rs`).
//!
//! `aether-blocks`: the blocks with code of their own. Berry bushes picked and broken by hand and with Silk Touch
//! (bone meal on a stem works by chance, so it is left out); crystal fruit picked; a treasure chest tried without its key, unlocked, opened and mined; a
//! boss doorway built against; unstable obsidian and frosted ice melting; icestone freezing what is around it; the
//! altar, freezer and incubator filled by hand and by hoppers; and aerclouds a player and dropped things fall into.
//!
//! `aether-items`: the items with code of their own. Accessories put on by using them and swapped; ambrosium and gummy
//! swets eaten; life shards; the Book of Lore; blocks converted with ambrosium and swet balls; blocks floated with
//! gravitite tools; the portal frame item; and Skyroot buckets.
//!
//! `aether-world`: a portal lit with a bucket and by water in its frame; travel to the Aether and back; and a player,
//! a dropped item and a saddled pig that fall out of the Aether; and parachutes.
//!
//! `aether-structures`: each structure and piece placed whole in the flat Overworld, with its treasure and its mobs.
//!
//! `aether-start`: a server that starts its players in the Aether, where nothing falls out and no portal opens.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play::{self, ClickInput, ItemAction};

use super::clicks::{click, container_clicks};
use super::commands::{run, step_ticks_at_once, step_ticks_in_phase, synced_command};
use super::interaction::{MAIN_HAND, Sequence, single};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const BLOCKS_GROUP: &str = "aether-blocks";
pub const ITEMS_GROUP: &str = "aether-items";
pub const WORLD_GROUP: &str = "aether-world";
pub const STRUCTURES_GROUP: &str = "aether-structures";
pub const START_GROUP: &str = "aether-start";
pub const START_FILES: &[(&str, &str)] = &[(
    "config/aether-server.toml",
    "[Modpack]\n\"Spawns the player in the Aether\" = true\n\"Disables Aether Portal creation\" = true\n\"Disables falling into the Overworld\" = true\n",
)];

const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 60",
    "gamemode survival",
    "clear",
    "effect give @s haste infinite 255 true",
    "tick freeze",
    "fill -4 -61 1 4 -61 4 aether:aether_grass_block",
    "setblock 0 -60 2 aether:berry_bush",
    "setblock 1 -60 2 aether:berry_bush[double_drops=true]",
    "setblock 2 -60 2 aether:berry_bush_stem",
    "setblock -1 -60 2 aether:crystal_fruit_leaves[persistent=true]",
];
const EMPTY: &str = "item replace entity @s weapon.mainhand with air";
const SILK: &str = "item replace entity @s weapon.mainhand with shears[enchantments={silk_touch:1}]";
const PLANTS: &[&str] = &[
    "execute if block 0 -60 2 aether:berry_bush_stem",
    "execute if block 1 -60 2 aether:berry_bush_stem[double_drops=true]",
    "execute if block 2 -60 2 aether:berry_bush_stem",
    "execute if block 2 -60 2 aether:berry_bush",
    "execute if block -1 -60 2 aether:crystal_leaves",
];

const CHEST: [i32; 3] = [2, -60, 2];
const TOP: [f32; 3] = [0.5, 0.9, 0.5];
const CHESTS: &[&str] = &[
    "fill -4 -61 1 4 -61 6 stone",
    "fill -4 -60 1 4 -60 6 air",
    "gamemode survival",
    "kill @e[type=item]",
    r#"setblock 2 -60 2 aether:treasure_chest{Locked:1b,Kind:"aether:bronze",Items:[{Slot:0b,id:"minecraft:stick",count:3}]}"#,
    "item replace entity @s weapon.mainhand with aether:silver_dungeon_key",
];
const KEY: &str = "item replace entity @s weapon.mainhand with aether:bronze_dungeon_key 2";
const CHEST_DATA: &[&str] = &["data get block 2 -60 2", "data get entity @s SelectedItem"];

const DOORWAYS: &[&str] = &[
    "setblock 0 -60 2 aether:boss_doorway_carved_stone",
    "setblock 1 -60 3 aether:treasure_doorway_carved_stone",
    "item replace entity @s weapon.mainhand with dirt 4",
];
const MELTING: &[&str] = &[
    "fill -4 -60 1 4 -60 6 air",
    "fill -4 -61 1 4 -61 6 stone",
    "fill -3 -60 2 -1 -60 4 aether:unstable_obsidian",
    "fill 1 -60 2 3 -60 4 aether:frosted_ice",
];
const ALL_MELTED: &[&str] = &["fill -3 -60 2 3 -60 4 air replace aether:unstable_obsidian", "fill -3 -60 2 3 -60 4 air replace aether:frosted_ice"];
/// Around fills whose count of blocks depends on what melted where.
const QUIET: &[&str] = &["gamerule log_admin_commands false"];
const LOUD: &[&str] = &["gamerule log_admin_commands true"];
const MELTED: &[&str] = &["setblock -2 -60 3 air", "setblock 2 -60 3 air"];
const ICESTONE: &[&str] = &[
    "fill -4 -60 1 4 -60 6 air",
    "fill -4 -61 1 4 -61 6 stone",
    "setblock -3 -61 3 water",
    "setblock 3 -61 3 lava",
    "setblock -2 -60 3 aether:icestone",
    "setblock 2 -60 3 aether:icestone",
];
const FROZEN: &[&str] = &[
    "execute if block -3 -61 3 minecraft:ice",
    "execute if block -3 -61 3 aether:frosted_ice",
    "execute if block 3 -61 3 minecraft:obsidian",
    "execute if block 3 -61 3 aether:unstable_obsidian",
];

const ALTAR: [i32; 3] = [2, -60, 2];
const FREEZER: [i32; 3] = [0, -60, 2];
const INCUBATOR: [i32; 3] = [-2, -60, 2];
const MACHINES: &[&str] = &[
    "fill -4 -60 1 4 -60 6 air",
    "fill -4 -61 1 4 -61 6 stone",
    "setblock 2 -60 2 aether:altar",
    "setblock 0 -60 2 aether:freezer",
    "setblock -2 -60 2 aether:incubator",
    "clear",
    "item replace entity @s inventory.0 with aether:quicksoil 2",
    "item replace entity @s inventory.1 with aether:ambrosium_shard 3",
    "item replace entity @s inventory.2 with wooden_axe[damage=40]",
    "item replace entity @s inventory.3 with water_bucket",
    "item replace entity @s inventory.4 with aether:icestone 2",
    "item replace entity @s inventory.5 with aether:blue_moa_egg",
    "item replace entity @s inventory.6 with aether:ambrosium_torch 3",
    "item replace entity @s inventory.7 with coal 3",
];
const QUICKSOIL: i16 = 3;
const SHARDS: i16 = 4;
const AXE: i16 = 5;
const BUCKET: i16 = 6;
const ICESTONES: i16 = 7;
const EGG: i16 = 7;
const TORCHES: i16 = 8;
const MACHINE_DATA: &[&str] = &["data get block 2 -60 2", "data get block 0 -60 2", "data get block -2 -60 2"];
const COOKING_TICKS: u64 = 260;

const HOPPERS: &[&str] = &[
    "clear",
    "setblock 2 -60 6 aether:altar",
    r#"setblock 2 -59 6 hopper[facing=down]{Items:[{Slot:0b,id:"aether:quicksoil",count:2}]}"#,
    r#"setblock 3 -60 6 hopper[facing=west]{Items:[{Slot:0b,id:"aether:quicksoil",count:1},{Slot:1b,id:"aether:ambrosium_shard",count:2}]}"#,
    "setblock 2 -61 6 hopper[facing=down]",
    "setblock -2 -60 6 aether:incubator",
    r#"setblock -2 -59 6 hopper[facing=down]{Items:[{Slot:0b,id:"aether:ambrosium_torch",count:2},{Slot:1b,id:"aether:blue_moa_egg",count:1}]}"#,
    r#"setblock -2 -60 7 hopper[facing=north]{Items:[{Slot:0b,id:"aether:blue_moa_egg",count:1}]}"#,
    r#"setblock 0 -60 6 aether:treasure_chest{Locked:1b,Kind:"aether:gold",Items:[{Slot:0b,id:"minecraft:stick",count:3}]}"#,
    r#"setblock 0 -59 6 hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:apple",count:2}]}"#,
    "setblock 0 -61 6 hopper[facing=down]",
];
const HOPPER_DATA: &[&str] = &[
    "data get block 2 -60 6",
    "data get block 2 -59 6 Items",
    "data get block 3 -60 6 Items",
    "data get block 2 -61 6 Items",
    "data get block -2 -60 6",
    "data get block -2 -59 6 Items",
    "data get block -2 -60 7 Items",
    "data get block 0 -60 6 Items",
    "data get block 0 -59 6 Items",
    "data get block 0 -61 6 Items",
];

const CLOUDS: &[&str] = &[
    "fill -4 -60 1 4 -60 8 air",
    "fill -4 -61 1 4 -61 8 stone",
    "fill -3 -60 5 -1 -60 7 aether:cold_aercloud",
    "fill 1 -60 5 3 -60 7 aether:blue_aercloud",
    r#"summon item -1.5 -58 6.5 {Item:{id:"minecraft:stone"},PickupDelay:32767s}"#,
    r#"summon item 2.5 -58 6.5 {Item:{id:"minecraft:stone"},PickupDelay:32767s}"#,
];
const CLOUDED: &[&str] = &["execute as @e[type=item] run data get entity @s Pos", "execute as @e[type=item] run data get entity @s Motion", "execute as @e[type=item] run data get entity @s OnGround"];

pub fn compare_blocks(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), BLOCKS_GROUP, &[(OPERATOR, blocks)])
}

fn use_block(session: &mut Session, hand: &Sequence, label: &str, pos: [i32; 3]) {
    session.answered(label, &[hand.click(MAIN_HAND, pos, Direction::North, TOP)]);
}

fn close(session: &mut Session, label: &str) {
    let container = session.transcript.container;
    session.answered(label, &[play::container_close(container)]);
}

fn shift(session: &mut Session, label: &'static str, slot: i16) {
    container_clicks(session, &[click(label, slot, 0, ClickInput::QuickMove, &[], "")]);
}

fn blocks(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    plants(session, &hand);
    chests(session, &hand);
    melting(session, &hand);
    machines(session, &hand);
    run(session, CLOUDS);
    for _ in 0..4 {
        step_ticks_at_once(session, 10);
        run(session, CLOUDED);
    }
    run(session, &["kill @e[type=item]", "clear", "effect clear @s"]);
}

fn plants(session: &mut Session, hand: &Sequence) {
    run(session, FIELD);
    run(session, &[EMPTY]);
    use_block(session, hand, "picks a berry bush", [0, -60, 2]);
    use_block(session, hand, "picks a berry bush on enchanted ground", [1, -60, 2]);
    use_block(session, hand, "picks crystal fruit", [-1, -60, 2]);
    run(session, PLANTS);
    run(session, &["setblock 0 -60 2 aether:berry_bush", "setblock 1 -60 2 aether:berry_bush"]);
    session.answered("breaks a berry bush by hand", &[hand.start([0, -60, 2])]);
    run(session, &[SILK]);
    session.answered("breaks a berry bush with Silk Touch", &[hand.start([1, -60, 2])]);
    run(session, PLANTS);
}

fn chests(session: &mut Session, hand: &Sequence) {
    run(session, CHESTS);
    use_block(session, hand, "tries another dungeon's key", CHEST);
    session.answered("fails to mine a locked treasure chest", &[hand.start(CHEST), hand.abort(CHEST)]);
    run(session, &[KEY]);
    use_block(session, hand, "unlocks a treasure chest", CHEST);
    run(session, CHEST_DATA);
    run(session, &[EMPTY]);
    use_block(session, hand, "opens it", CHEST);
    shift(session, "takes the sticks out", 0);
    close(session, "closes it");
    run(session, CHEST_DATA);
    session.answered("starts to mine it and stops", &[hand.start(CHEST), hand.abort(CHEST)]);
    run(session, DOORWAYS);
    session.transcript.scattered_particles = true;
    session.answered("builds into a boss doorway", &[hand.click(MAIN_HAND, [0, -61, 2], Direction::Up, [0.5, 1.0, 0.5])]);
    session.answered("builds into a treasure doorway", &[hand.click(MAIN_HAND, [1, -61, 3], Direction::Up, [0.5, 1.0, 0.5])]);
    session.transcript.scattered_particles = false;
    run(session, &[EMPTY]);
    use_block(session, hand, "uses a doorway", [0, -60, 2]);
}

fn melting(session: &mut Session, _hand: &Sequence) {
    run(session, MELTING);
    step_ticks_at_once(session, 5);
    // What melts when is chance, but it all does in the end.
    session.transcript.hide_blocks = true;
    run(session, MELTED);
    step_ticks_at_once(session, 400);
    run(session, ALL_MELTED);
    run(session, QUIET);
    session.transcript.hide_system_chat = true;
    run(session, ICESTONE);
    session.transcript.hide_system_chat = false;
    step_ticks_at_once(session, 5);
    run(session, FROZEN);
    step_ticks_at_once(session, 400);
    run(session, FROZEN);
    session.transcript.hide_system_chat = true;
    run(session, &["fill -4 -60 1 4 -60 6 air", "fill -4 -61 1 4 -61 6 stone"]);
    session.transcript.hide_system_chat = false;
    session.transcript.hide_blocks = false;
    run(session, LOUD);
}

fn machines(session: &mut Session, hand: &Sequence) {
    run(session, MACHINES);
    use_block(session, hand, "opens an altar", ALTAR);
    shift(session, "puts quicksoil in the altar", QUICKSOIL);
    shift(session, "fuels the altar", SHARDS);
    step_ticks_at_once(session, COOKING_TICKS);
    shift(session, "takes the quicksoil glass", 2);
    shift(session, "takes the quicksoil back", 0);
    shift(session, "puts a worn axe in the altar", AXE);
    step_ticks_at_once(session, COOKING_TICKS);
    close(session, "closes the altar");
    use_block(session, hand, "opens a freezer", FREEZER);
    shift(session, "puts a water bucket in the freezer", BUCKET);
    shift(session, "fuels the freezer", ICESTONES);
    step_ticks_at_once(session, COOKING_TICKS);
    close(session, "closes the freezer");
    use_block(session, hand, "opens an incubator", INCUBATOR);
    shift(session, "puts an egg in the incubator", EGG);
    shift(session, "fuels the incubator", TORCHES);
    step_ticks_at_once(session, COOKING_TICKS);
    close(session, "closes the incubator");
    run(session, MACHINE_DATA);
    run(session, HOPPERS);
    step_ticks_at_once(session, 60);
    run(session, HOPPER_DATA);
}

const GROUND: [i32; 3] = [0, -61, 2];
const FACE: [f32; 3] = [0.5, 1.0, 0.5];
const AHEAD: [f32; 2] = [0.0, 0.0];
const DOWN: [f32; 2] = [0.0, 50.0];
const ITEM_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "tick freeze",
    "gamemode survival",
    "clear",
    "tp @s 0.5 -60 0.5 0 50",
];
const COMMANDS: &[&str] = &[
    "aether time set noon",
    "aether time set 100",
    "aether time add 1d",
    "aether time query daytime",
    "aether time query day",
    "aether eternal_day query",
    "aether eternal_day set false",
    "execute in aether:the_aether run aether time set night",
    "execute in aether:the_aether run aether time query daytime",
    "execute in aether:the_aether run aether time add 60000",
    "execute in aether:the_aether run aether time query day",
    "execute in aether:the_aether run aether eternal_day query",
    "execute in aether:the_aether run aether eternal_day set false",
    "execute in aether:the_aether run aether eternal_day query",
    "execute in aether:the_aether run aether eternal_day set true",
    "aether player life_shards set @s 4",
    "aether player life_shards set nobody_here 4",
    "aether player life_shards set @s 11",
    "aether sun_altar_whitelist list",
    "aether sun_altar_whitelist off",
    "aether sun_altar_whitelist on",
    "aether sun_altar_whitelist on",
    "aether sun_altar_whitelist add @s",
    "aether sun_altar_whitelist add @s",
    "aether sun_altar_whitelist list",
    "aether sun_altar_whitelist reload",
    "aether sun_altar_whitelist remove @s",
    "aether sun_altar_whitelist remove @s",
    "aether sun_altar_whitelist off",
    "aether time set -5",
];
const WORN: &[&str] = &["data get entity @s fabric:attachments", "data get entity @s SelectedItem"];
const HEALTH: &[&str] = &["data get entity @s Health", "data get entity @s SelectedItem"];

pub fn compare_items(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), ITEMS_GROUP, &[(OPERATOR, items)])
}

fn hold(session: &mut Session, item: &str) {
    run(session, &[&format!("item replace entity @s weapon.mainhand with {item}")]);
}

fn items(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, ITEM_FIELD);
    for item in ["aether:iron_ring", "aether:golden_ring", "aether:zanite_ring", "aether:zanite_gloves", "aether:iron_pendant", "aether:red_cape", "aether:golden_feather 2"] {
        hold(session, item);
        session.answered(&format!("puts on {item}"), &[hand.use_item(MAIN_HAND, AHEAD)]);
    }
    run(session, WORN);
    run(session, COMMANDS);
    step_ticks_at_once(session, 5);
    eating(session, &hand);
    hold(session, "aether:book_of_lore");
    session.answered("opens the Book of Lore", &[hand.use_item(MAIN_HAND, AHEAD)]);
    close(session, "closes the book");
    converting(session, &hand);
    buckets(session, &hand);
    run(session, &["kill @e[type=item]", "clear"]);
}

fn eating(session: &mut Session, hand: &Sequence) {
    hold(session, "aether:ambrosium_shard 3");
    session.answered("isn't hungry for ambrosium", &[hand.use_item(MAIN_HAND, AHEAD)]);
    run(session, &["damage @s 8"]);
    for item in ["aether:ambrosium_shard 3", "aether:blue_gummy_swet 2"] {
        hold(session, item);
        session.answered(&format!("eats {item}"), &[hand.use_item(MAIN_HAND, AHEAD)]);
        step_ticks_at_once(session, 40);
        run(session, HEALTH);
    }
    hold(session, "aether:life_shard 12");
    for _ in 0..11 {
        session.answered("uses a life shard", &[hand.use_item(MAIN_HAND, AHEAD)]);
    }
    run(session, HEALTH);
}

fn converting(session: &mut Session, hand: &Sequence) {
    for (block, item) in [
        ("aether:aether_grass_block", "aether:ambrosium_shard 2"),
        ("aether:swet_ball", "aether:swet_ball"),
        ("minecraft:dirt", "aether:swet_ball 2"),
        ("aether:aether_dirt", "aether:swet_ball 2"),
        ("aether:holystone", "aether:gravitite_pickaxe"),
        ("minecraft:anvil", "aether:gravitite_pickaxe"),
        ("minecraft:chest", "aether:gravitite_axe"),
        ("minecraft:oak_log", "aether:gravitite_axe"),
        ("aether:aether_dirt", "aether:gravitite_shovel"),
        ("aether:aether_dirt", "aether:gravitite_hoe"),
    ] {
        run(session, &["fill -4 -61 1 4 -61 8 stone", "fill -4 -60 1 4 -52 8 air", &format!("setblock 0 -61 2 {block}")]);
        hold(session, item);
        session.answered(&format!("uses {item} on {block}"), &[hand.click(MAIN_HAND, GROUND, Direction::Up, FACE)]);
        run(session, &["data get entity @s SelectedItem", &format!("execute if block 0 -61 2 {block}")]);
        run(session, &["kill @e[type=aether:floating_block]"]);
    }
    run(session, &["fill -4 -61 1 4 -61 8 stone", "fill -4 -60 1 4 -52 8 air"]);
    hold(session, "aether:aether_portal_frame 2");
    session.answered("builds a portal", &[hand.click(MAIN_HAND, [0, -61, 4], Direction::Up, FACE)]);
    session.answered("has no room for another", &[hand.click(MAIN_HAND, [0, -61, 4], Direction::Up, FACE)]);
    run(session, &["execute if blocks -2 -60 4 3 -55 4 -2 -60 4 all", "fill -4 -60 1 4 -52 8 air"]);
}

fn buckets(session: &mut Session, hand: &Sequence) {
    run(session, &["fill -4 -61 1 4 -61 8 stone", "setblock 0 -61 1 water"]);
    hold(session, "aether:skyroot_bucket 2");
    session.answered("fills a Skyroot bucket", &[hand.use_item(MAIN_HAND, DOWN)]);
    hold(session, "aether:skyroot_water_bucket");
    session.answered("empties it", &[hand.use_item(MAIN_HAND, DOWN)]);
    run(session, &["fill -4 -60 1 4 -60 8 air", "setblock 0 -61 1 lava"]);
    hold(session, "aether:skyroot_bucket");
    session.answered("can't take lava", &[hand.use_item(MAIN_HAND, DOWN)]);
    run(session, &["setblock 0 -61 1 powder_snow"]);
    session.answered("takes powder snow", &[hand.use_item(MAIN_HAND, DOWN)]);
    session.answered("puts it back", &[hand.click(MAIN_HAND, GROUND, Direction::Up, FACE)]);
    run(session, &["data get entity @s SelectedItem"]);
}

const FRAME: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule spawn_mobs false",
    "gamerule natural_health_regeneration false",
    "gamerule fall_damage false",
    "forceload add 0 0",
    "tick freeze",
    "gamemode survival",
    "clear",
    "tp @s 0.5 -60 0.5 0 0",
    "fill -1 -61 4 2 -57 4 glowstone",
    "fill 0 -60 4 1 -58 4 air",
];
const LIT: &[&str] = &["execute if block 0 -60 4 aether:aether_portal[axis=x]", "execute if block 1 -58 4 aether:aether_portal[axis=x]", "data get entity @s SelectedItem"];
const UNLIT: &[&str] = &["fill 0 -60 4 1 -58 4 air", "setblock 0 -59 4 water"];
const ARRIVED: &[&str] = &["data get entity @s Dimension", "data get entity @s Pos"];
const SETTLE: Duration = Duration::from_secs(3);
/// Far from any island's ground, just above the bottom of the Aether.
const LEDGE: &[&str] = &[
    "gamemode creative",
];
const TO_LEDGE: &str = "execute in aether:the_aether run tp @s 8.5 3 8.5 0 0";
const CLEARED: &[&str] = &["execute in aether:the_aether run fill 4 0 4 12 6 12 air"];
const DROPPED: &[&str] = &["execute in minecraft:overworld if entity @e[type=item,x=0,dx=16,y=-64,dy=400,z=0,dz=16]", "execute in minecraft:overworld run kill @e[type=item]"];
const PIGS: &[&str] = &[
    r#"execute in aether:the_aether run summon pig 6.5 1 6.5 {NoAI:1b,Silent:1b,NoGravity:1b,Tags:["plain"]}"#,
    r#"execute in aether:the_aether run summon pig 10.5 1 10.5 {NoAI:1b,Silent:1b,NoGravity:1b,Tags:["saddled"],Motion:[0.0d,0.0d,0.0d],equipment:{saddle:{id:"minecraft:saddle"}}}"#,
    "execute as @e[type=pig] at @s run tp @s ~ 0 ~",
];
const FALLEN_PIGS: &[&str] = &["data get entity @e[tag=saddled,limit=1] Pos", "data get entity @e[tag=plain,limit=1] Pos", "kill @e[type=pig]"];
const PARACHUTED: &str = r#"summon aether:cold_parachute 3.5 -52 3.5 {Motion:[0.2d,0.0d,0.1d],Passengers:[{id:"minecraft:pig",NoAI:1b,Silent:1b}]}"#;
const PARACHUTE: &[&str] = &["data get entity @e[type=aether:cold_parachute,limit=1] Pos", "data get entity @e[type=pig,limit=1] Pos"];
const FALL: &str = "execute in aether:the_aether run tp @s 8.5 -1 8.5 0 0";

pub fn compare_world(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WORLD_GROUP, &[(OPERATOR, world)])
}

fn world(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, FRAME);
    hold(session, "water_bucket");
    session.answered("lights a portal with water", &[hand.click(MAIN_HAND, [0, -61, 4], Direction::Up, FACE)]);
    run(session, LIT);
    run(session, UNLIT);
    run(session, LIT);
    run(session, &["gamemode creative"]);
    settle(session, "goes to the Aether", "tp @s 1.0 -60 4.5");
    run(session, ARRIVED);
    run(session, &["execute at @s run tp @s ~3 ~ ~3"]);
    session.step_for("waits beside the portal", &[], SETTLE);
    settle(session, "comes back", "execute at @s run tp @s ~-3 ~ ~-3");
    run(session, ARRIVED);
    run(session, &["tp @s 0.5 -60 0.5 0 0"]);
    falling(session);
}

/// Runs a command that takes the player elsewhere, until the chunks there have come.
fn settle(session: &mut Session, label: &str, command: &str) {
    // Only the chunks around where the player ends up are compared, none of them generated terrain.
    session.transcript.chunks.clear();
    session.until_chunks_settle(label, &[play::chat_command(command)], SETTLE);
}

fn falling(session: &mut Session) {
    run(session, LEDGE);
    settle(session, "stands at the bottom of the Aether", TO_LEDGE);
    run(session, CLEARED);
    hold(session, "stick 2");
    session.step_for("drops a stick out of the Aether", &[single(ItemAction::DropItem)], SETTLE);
    step_ticks_at_once(session, 40);
    run(session, DROPPED);
    run(session, PIGS);
    step_ticks_at_once(session, 5);
    run(session, FALLEN_PIGS);
    run(session, &["clear", "gamemode survival"]);
    settle(session, "falls out of the Aether", FALL);
    run(session, ARRIVED);
    session.step_for("isn't kicked for flying", &[], Duration::from_secs(6));
    run(session, &["tp @s 0.5 -59 0.5 0 0"]);
    hold(session, "aether:golden_parachute");
    session.answered("opens a parachute just above the ground", &[Sequence::default().use_item(MAIN_HAND, AHEAD)]);
    run(session, &["data get entity @s SelectedItem", "data get entity @s Pos", "tp @s 0.5 -60 0.5 0 0"]);
    let summoned = synced_command(session, PARACHUTED, SETTLE);
    for _ in 0..12 {
        step_ticks_in_phase(session, summoned, 4);
        run(session, PARACHUTE);
    }
    run(session, &["kill @e[type=pig]"]);
}

const STARTED: &[&str] = &[
    "data get entity @s Dimension",
    "data get entity @s Pos",
    "data get entity @s respawn",
    "data get entity @s fabric:attachments.aether:aether_player.can_spawn_in_aether",
];
const FLOATING: &[&str] = &["gamemode creative", "execute in aether:the_aether run tp @s 200.5 -3 200.5 0 0"];

pub fn compare_start(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), START_GROUP, &[(OPERATOR, started)])
}

fn started(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.until_chunks_settle("starts in the Aether", &[], SETTLE);
    session.transcript.chunks.clear();
    run(session, &["tick freeze"]);
    // What random ticks changed until then.
    session.transcript.packets.retain(|packet| !packet.starts_with("block_change"));
    run(session, STARTED);
    run(session, FLOATING);
    session.step_for("stays below the Aether", &[], SETTLE);
    run(session, ARRIVED);
    settle(session, "goes to the Overworld", "execute in minecraft:overworld run tp @s 0.5 -60 0.5 0 0");
    run(session, FRAME);
    hold(session, "water_bucket");
    session.answered("doesn't stop a portal lit by hand", &[Sequence::default().click(MAIN_HAND, [0, -61, 4], Direction::Up, FACE)]);
    run(session, LIT);
    run(session, UNLIT);
    run(session, LIT);
}

/// Each structure in a square of its own, far from the player.
const PLACED: [(&str, &str); 10] = [
    ("aether:bronze_dungeon", "512 512"),
    ("aether:silver_dungeon", "1024 512"),
    ("aether:gold_dungeon", "1536 512"),
    ("aether:large_aercloud", "2048 512"),
    ("aether:ruined_portal", "512 1024"),
    ("aether:ruined_portal_aether", "768 1024"),
    ("aether:ruined_portal_desert", "1024 1024"),
    ("aether:ruined_portal_jungle", "1280 1024"),
    ("aether:ruined_portal_mountain", "1536 1024"),
    ("aether:ruined_portal_swamp", "1792 1024"),
];
const SQUARE_SETTLES: Duration = Duration::from_secs(6);
/// Half a square's side: 16 chunks by 16 are the most one command may keep loaded.
const HALF: i32 = 128;
const DUNGEON_MOBS: [&str; 9] = [
    "aether:slider",
    "aether:valkyrie_queen",
    "aether:sun_spirit",
    "aether:valkyrie",
    "aether:sentry",
    "aether:mimic",
    "aether:fire_minion",
    "minecraft:item",
    "minecraft:marker",
];

pub fn compare_structures(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), STRUCTURES_GROUP, &[(OPERATOR, structures)])
}

fn structures(session: &mut Session) {
    run(session, &["gamerule random_tick_speed 0", "gamerule spawn_mobs false", "tick freeze"]);
    for (structure, square) in PLACED {
        let (x, z) = square.split_once(' ').expect("a square has two sides");
        let [x, z]: [i32; 2] = [x, z].map(|side| side.parse().expect("a square is at whole blocks"));
        run(session, &[&format!("forceload add {} {} {} {}", x - HALF, z - HALF, x + HALF - 1, z + HALF - 1)]);
        session.step("lets the square's chunks settle", &[], SQUARE_SETTLES);
        run(session, &[&format!("place structure {structure} {x} -60 {z}")]);
        for kind in DUNGEON_MOBS {
            let placed = format!("@e[type={kind},x={},dx={},z={},dz={},y=-64,dy=400", x - HALF, 2 * HALF, z - HALF, 2 * HALF);
            run(session, &[&format!("execute if entity {placed}]"), &format!("data get entity {placed},sort=nearest,limit=1] Pos")]);
        }
    }
    run(session, &["locate structure #aether:dungeons", "execute in aether:the_aether run locate structure #aether:dungeons"]);
    session.step("lets the light settle", &[], SQUARE_SETTLES);
}
