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
//! `aether-dungeons`: the dungeon of each kind nearest the middle of a naturally generated Aether, block by block, with
//! the contents of its chests and what its boss knows of it.
//!
//! `aether-winged`: phygs and flying cows summoned, fed, bred, milked, saddled, ridden by a player and by a mob, and
//! sinking.
//!
//! `aether-sheepuff`: sheepuffs dyed, shorn by hand and by a dispenser, bred, grazing, puffed up and killed.
//!
//! `aether-moa`: moas raised, fed, healed, saddled, sat down, told to follow, ridden by a player and by a mob, sinking,
//! and spawned from their eggs.
//!
//! `aether-aerwhale`: aerwhales summoned, hurt, killed, and ridden by a player a command seats on one.
//!
//! `aether-weapons`: crystals, the zephyr's snowball, the hammer, the knife and darts sent at pigs, at a player and at
//! a wall; the items that shoot them, by hand and from dispensers; and the Cloud Staff's minions.
//!
//! `aether-start`: a server that starts its players in the Aether, where nothing falls out and no portal opens.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_data::packets::play::serverbound;
use calcite_protocol::play::{self, ClickInput, ItemAction};
use calcite_protocol::{write_utf, write_varint};

use super::clicks::{click, container_clicks};
use super::commands::{run, step_ticks_at_once, step_ticks_in_phase, synced_command};
use super::interaction::{MAIN_HAND, Sequence, select, single, turn};
use super::join::Session;
use super::pair::Pair;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const BLOCKS_GROUP: &str = "aether-blocks";
pub const ITEMS_GROUP: &str = "aether-items";
pub const WORLD_GROUP: &str = "aether-world";
pub const STRUCTURES_GROUP: &str = "aether-structures";
pub const DUNGEONS_GROUP: &str = "aether-dungeons";
pub const WINGED_GROUP: &str = "aether-winged";
pub const SHEEPUFF_GROUP: &str = "aether-sheepuff";
pub const AERBUNNY_GROUP: &str = "aether-aerbunny";
pub const MOA_GROUP: &str = "aether-moa";
pub const AERWHALE_GROUP: &str = "aether-aerwhale";
pub const WEAPONS_GROUP: &str = "aether-weapons";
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
const TEN_GLASSES: &str = r#"data merge block 2 -60 2 {RecipesUsed:{"aether:quicksoil_glass_enchanting":10}}"#;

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
    // One glass is worth a tenth of a point, which is luck; ten are worth one.
    run(session, &[TEN_GLASSES]);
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
const TO_LEDGE: &str = "execute in aether:the_aether run tp @s 8.5 -125 8.5 0 0";
const CLEARED: &[&str] = &["execute in aether:the_aether run fill 4 -128 4 12 -122 12 air"];
const DROPPED: &[&str] = &["execute in minecraft:overworld if entity @e[type=item,x=0,dx=16,y=-64,dy=400,z=0,dz=16]", "execute in minecraft:overworld run kill @e[type=item]"];
const PIGS: &[&str] = &[
    r#"execute in aether:the_aether run summon pig 6.5 -127 6.5 {NoAI:1b,Silent:1b,NoGravity:1b,Tags:["plain"]}"#,
    r#"execute in aether:the_aether run summon pig 10.5 -127 10.5 {NoAI:1b,Silent:1b,NoGravity:1b,Tags:["saddled"],Motion:[0.0d,0.0d,0.0d],equipment:{saddle:{id:"minecraft:saddle"}}}"#,
    "execute as @e[type=pig] at @s run tp @s ~ -128 ~",
];
const FALLEN_PIGS: &[&str] = &["data get entity @e[tag=saddled,limit=1] Pos", "data get entity @e[tag=plain,limit=1] Pos", "kill @e[type=pig]"];
const PARACHUTED: &str = r#"summon aether:cold_parachute 3.5 -52 3.5 {Motion:[0.2d,0.0d,0.1d],Passengers:[{id:"minecraft:pig",NoAI:1b,Silent:1b}]}"#;
const PARACHUTE: &[&str] = &["data get entity @e[type=aether:cold_parachute,limit=1] Pos", "data get entity @e[type=pig,limit=1] Pos"];
const FALL: &str = "execute in aether:the_aether run tp @s 8.5 -129 8.5 0 0";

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
const FLOATING: &[&str] = &["gamemode creative", "execute in aether:the_aether run tp @s 200.5 -131 200.5 0 0"];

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
    ("aether:large_aercloud", "512 512"),
    ("aether:ruined_portal", "512 1024"),
    ("aether:ruined_portal_aether", "768 1024"),
    ("aether:ruined_portal_desert", "1024 1024"),
    ("aether:ruined_portal_jungle", "1280 1024"),
    ("aether:ruined_portal_mountain", "1536 1024"),
    ("aether:ruined_portal_swamp", "1792 1024"),
];
const CLOUD: &str = "aether:large_aercloud";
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

/// `/place structure` draws from the level's own random, which decides the silver dungeon's chests and mimics and what
/// grows on the gold dungeon's islands. The dungeons of `aether-dungeons` come from the world's seed.
pub fn placed_by_luck(dimension: &str, x: i32, z: i32) -> bool {
    dimension == "dimensions/minecraft/overworld" && (56..72).contains(&x) | (88..104).contains(&x) && (24..40).contains(&z)
}

/// The dungeons nearest the Aether's middle, with the boss of each and what it keeps of its dungeon.
const GENERATED: [(&str, [i32; 2], &str, &[&str]); 3] = [
    ("aether:bronze_dungeon", [-96, -96], "aether:slider", &["Pos", "Dungeon"]),
    ("aether:silver_dungeon", [-464, -464], "aether:valkyrie_queen", &["Pos", "Dungeon", "DungeonBoundsMinX", "DungeonBoundsMinY", "DungeonBoundsMinZ", "DungeonBoundsMaxX", "DungeonBoundsMaxY", "DungeonBoundsMaxZ"]),
    ("aether:gold_dungeon", [176, 48], "aether:sun_spirit", &["Pos", "Dungeon"]),
];
const AROUND: i32 = 96;

/// Generates the dungeons before anyone joins, in a world whose ticks are frozen (`locate::set_up`).
pub fn set_up_dungeons(pair: &mut Pair) {
    for (_, [x, z], _, _) in GENERATED {
        let [west, north, east, south] = [x - AROUND, z - AROUND, x + AROUND - 1, z + AROUND - 1];
        pair.run_console_answered(&[&format!("execute in aether:the_aether run forceload add {west} {north} {east} {south}")]);
        for (x, z) in [(west, north), (east, north), (west, south), (east, south), (x, z)] {
            pair.run_console_until(&format!("execute in aether:the_aether if loaded {x} 64 {z}"), "Test passed");
        }
    }
}

pub fn compare_dungeons(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), DUNGEONS_GROUP, &[(OPERATOR, dungeons)])
}

fn dungeons(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for (dungeon, [x, z], boss, kept) in GENERATED {
        let there = |command: String| format!("execute in aether:the_aether positioned {x} 64 {z} run {command}");
        run(session, &[&there(format!("locate structure {dungeon}"))]);
        for part in kept {
            run(session, &[&there(format!("data get entity @e[type={boss},sort=nearest,limit=1] {part}"))]);
        }
    }
    session.step("lets the dungeons' chunks settle", &[], SQUARE_SETTLES);
}

fn structures(session: &mut Session) {
    run(session, &["gamerule random_tick_speed 0", "gamerule spawn_mobs false", "tick freeze"]);
    for (structure, square) in PLACED {
        let (x, z) = square.split_once(' ').expect("a square has two sides");
        let [x, z]: [i32; 2] = [x, z].map(|side| side.parse().expect("a square is at whole blocks"));
        // The flat Overworld is too low for the clouds.
        let there = |command: String| if structure == CLOUD { format!("execute in minecraft:the_end run {command}") } else { command };
        run(session, &[&there(format!("forceload add {} {} {} {}", x - HALF, z - HALF, x + HALF - 1, z + HALF - 1))]);
        session.step("lets the square's chunks settle", &[], SQUARE_SETTLES);
        run(session, &[&there(format!("place structure {structure} {x} {} {z}", if structure == CLOUD { 60 } else { -60 }))]);
        for kind in DUNGEON_MOBS {
            let placed = format!("@e[type={kind},x={},dx={},z={},dz={},y=-64,dy=400", x - HALF, 2 * HALF, z - HALF, 2 * HALF);
            run(session, &[&format!("execute if entity {placed}]"), &format!("data get entity {placed},sort=nearest,limit=1] Pos")]);
        }
    }
    run(session, &["locate structure #aether:dungeons", "execute in aether:the_aether run locate structure #aether:dungeons"]);
    session.step("lets the light settle", &[], SQUARE_SETTLES);
}

const MOB_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s aether:blue_berry 16",
    "give @s minecraft:bucket 2",
    "give @s minecraft:saddle 2",
    "tick freeze",
];
const BERRIES: i16 = 0;
const BUCKETS: i16 = 1;
const SADDLES: i16 = 2;
pub(super) const EMPTY_SLOT: i16 = 8;
const JUMP_KEY: &str = "setJumping";
const SYNCED_BOOLEAN: i32 = 3;

/// A serverbound custom payload, as the Aether's client sends it.
pub(super) fn payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, serverbound::CUSTOM_PAYLOAD);
    write_utf(&mut packet, channel, 32767).expect("short channel");
    packet.extend_from_slice(data);
    packet
}

/// `AetherPlayerSyncPacket` for a jump key pressed or let go.
pub(super) fn jump_key(session: &Session, held: bool) -> Vec<u8> {
    let mut data = session.transcript.own_id.to_be_bytes().to_vec();
    write_utf(&mut data, JUMP_KEY, 32767).expect("short key");
    data.extend_from_slice(&SYNCED_BOOLEAN.to_be_bytes());
    data.extend_from_slice(&[1, u8::from(held)]);
    payload("aether:sync_aether_player_attachment", &data)
}

/// Runs the commands, and gives the ids of the mobs of the kind they summon, in order.
pub(super) fn summon(session: &mut Session, kind: &str, commands: &[&str]) -> Vec<i32> {
    let kind = calcite_data::entity_type_id(kind).expect("the modpack has the mob") as i32;
    let before = session.transcript.spawned.len();
    run(session, commands);
    session.transcript.spawned[before..].iter().filter(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).collect()
}

pub(super) fn use_on(session: &mut Session, label: &str, slot: i16, target: i32) {
    session.step(label, &[select(slot), super::boats::use_on(target, false)], MOB_SETTLE);
}

pub(super) const MOB_SETTLE: Duration = Duration::from_millis(1500);
const STEP_HEIGHT: &str = "attribute @e[tag=fed,limit=1] minecraft:step_height get";
const WINGED_GONE: &[&str] = &["kill @e[tag=winged]", "kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"];

pub fn compare_winged(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WINGED_GROUP, &[(OPERATOR, winged)])
}

fn winged(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    run(session, MOB_FIELD);
    for kind in ["aether:phyg", "aether:flying_cow"] {
        tended(session, kind);
        loose(session, kind);
    }
}

/// Mobs without their wits, for what is done to them by hand.
fn tended(session: &mut Session, kind: &str) {
    let herd = summon(session, kind, &[
        &format!(r#"summon {kind} 2.5 -60 1.5 {{NoAI:1b,Silent:1b,Rotation:[90f,0f],UUID:[I;1,2,3,4],Tags:["winged","fed"]}}"#),
        &format!(r#"summon {kind} -1.5 -60 1.5 {{NoAI:1b,Silent:1b,Age:-24000,Tags:["winged","calf"]}}"#),
        &format!(r#"summon {kind} 0.5 -60 3.0 {{NoAI:1b,Silent:1b,Saddled:1b,Health:3f,CustomName:"Old",Tags:["winged","old"]}}"#),
    ]);
    let [fed, calf, old] = herd[..] else {
        return session.transcript.note(format!("three {kind} were to be summoned, not {herd:?}"));
    };
    run(session, &[
        "data get entity @e[tag=fed,limit=1] attributes",
        "data get entity @e[tag=fed,limit=1] Health",
        "data get entity @e[tag=old,limit=1] equipment",
        "data get entity @e[tag=old,limit=1] drop_chances",
        STEP_HEIGHT,
    ]);
    use_on(session, "rides without a saddle", EMPTY_SLOT, fed);
    use_on(session, "feeds the calf", BERRIES, calf);
    use_on(session, "feeds the adult", BERRIES, fed);
    run(session, &["data get entity @e[tag=calf,limit=1] Age", "data get entity @e[tag=fed,limit=1] InLove"]);
    use_on(session, "milks the calf", BUCKETS, calf);
    use_on(session, "milks the adult", BUCKETS, fed);
    use_on(session, "saddles the calf", SADDLES, calf);
    use_on(session, "saddles the adult", SADDLES, fed);
    run(session, &["data get entity @e[tag=fed,limit=1] equipment", "data get entity @s Inventory"]);
    use_on(session, "rides the adult", EMPTY_SLOT, fed);
    session.step("tells it to climb", &[payload("aether:sync_step_height", &fed.to_be_bytes())], MOB_SETTLE);
    run(session, &[STEP_HEIGHT]);
    session.step("turns it", &turn([40.0, 20.0], true), MOB_SETTLE);
    let start = session.transcript.packets.len();
    // Its flags are set again on every tick the key is down.
    session.step("holds the jump key", &[jump_key(session, true)], MOB_SETTLE);
    let mut held = session.transcript.packets.split_off(start);
    held.dedup();
    session.transcript.packets.extend(held);
    session.step("lets go of the jump key", &[jump_key(session, false)], MOB_SETTLE);
    let rise = play::MoveVehicle { position: [2.5, -59.0, 1.5], rotation: [40.0, 0.0], on_ground: false };
    session.step("rises with it", &[play::move_vehicle(&rise)], MOB_SETTLE);
    // Refused on every tick that the player sneaks.
    session.transcript.begin_dropping_repeats();
    session.step("can't get off in the air", &[play::player_input(true)], MOB_SETTLE);
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    session.transcript.drop_repeats = None;
    let landing = play::MoveVehicle { position: [2.5, -60.0, 1.5], rotation: [40.0, 0.0], on_ground: true };
    session.step("lands with it", &[play::move_vehicle(&landing)], MOB_SETTLE);
    session.step("gets off", &[play::player_input(true)], MOB_SETTLE);
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    run(session, &["tp @s 0.5 -60 0.5 0 0", "data get entity @e[tag=fed,limit=1] Pos"]);
    use_on(session, "rides the old one", EMPTY_SLOT, old);
    run(session, &["damage @e[tag=old,limit=1] 100 minecraft:generic"]);
    step_ticks_at_once(session, 25);
    run(session, &["tp @s 0.5 -60 0.5 0 0"]);
    run(session, WINGED_GONE);
    run(session, &["clear @s minecraft:milk_bucket", "clear @s minecraft:saddle", "clear @s minecraft:bucket", "item replace entity @s hotbar.1 with minecraft:bucket 2", "item replace entity @s hotbar.2 with minecraft:saddle 2"]);
    step_ticks_at_once(session, 25);
}

/// Mobs with their wits, out of the player's sight: which tick a tracker sends in depends on when a step lands.
fn loose(session: &mut Session, kind: &str) {
    run(session, &[
        "forceload add 384 -16 431 31",
        &format!(r#"summon {kind} 392.5 -30 0.5 {{Silent:1b,Tags:["winged","sinker"]}}"#),
        &format!(r#"summon {kind} 400.5 -60 0.5 {{Silent:1b,InLove:600,Tags:["winged","lover"]}}"#),
        &format!(r#"summon {kind} 402.5 -60 0.5 {{Silent:1b,InLove:600,Tags:["winged","lover"]}}"#),
        &format!(r#"summon {kind} 420.5 -60 0.5 {{Silent:1b,UUID:[I;1,2,3,5],Tags:["winged","ridden"],equipment:{{saddle:{{id:"minecraft:saddle"}}}}}}"#),
        r#"summon minecraft:husk 420.5 -60 2.5 {NoAI:1b,Silent:1b,Rotation:[120f,20f],PersistenceRequired:1b,Tags:["winged","jockey"]}"#,
        "ride @e[tag=jockey,limit=1] mount @e[tag=ridden,limit=1]",
    ]);
    for _ in 0..6 {
        step_ticks_at_once(session, 20);
        run(session, &[
            "data get entity @e[tag=sinker,limit=1] Pos",
            "data get entity @e[tag=sinker,limit=1] Motion",
            "data get entity @e[tag=sinker,limit=1] fall_distance",
            "data get entity @e[tag=ridden,limit=1] Pos",
            "data get entity @e[tag=ridden,limit=1] Rotation",
        ]);
    }
    step_ticks_at_once(session, 200);
    run(session, &[
        &format!("execute if entity @e[type={kind},nbt={{Age:0}}]"),
        &format!("execute if entity @e[type={kind}]"),
        "data get entity @e[tag=sinker,limit=1] Pos",
        "data get entity @e[tag=sinker,limit=1] Health",
        "data get entity @e[tag=ridden,limit=1] Pos",
        "attribute @e[tag=ridden,limit=1] minecraft:step_height get",
    ]);
    leave_nothing(session, &[&format!("kill @e[type={kind}]"), "kill @e[tag=jockey]"]);
    run(session, &["forceload remove 384 -16 431 31"]);
}

/// Kills mobs that have wandered: how many things they leave to merge or to pick up depends on where they went.
pub(super) fn leave_nothing(session: &mut Session, kills: &[&str]) {
    run(session, &["gamerule mob_drops false"]);
    run(session, kills);
    step_ticks_at_once(session, 25);
    run(session, &["gamerule mob_drops true"]);
    sweep(session);
}

/// Clears away what lies about, however much that is, and leaves no word of it.
pub(super) fn sweep(session: &mut Session) {
    let start = session.transcript.packets.len();
    run(session, &["gamerule log_admin_commands false", "gamerule send_command_feedback false"]);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
    run(session, &["gamerule send_command_feedback true", "gamerule log_admin_commands true"]);
    session.transcript.packets.truncate(start);
}

const SHEEPUFF: &str = "aether:sheepuff";
const SHEEPUFF_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s minecraft:shears",
    "give @s minecraft:red_dye 4",
    "give @s aether:blue_berry 4",
    "tick freeze",
];
const SHEEPUFF_SHEARS: i16 = 0;
const RED_DYES: i16 = 1;
const SHEEPUFF_BERRIES: i16 = 2;
const PEN: &[&str] = &[
    r#"summon aether:sheepuff 2.5 -60 1.5 {NoAI:1b,Silent:1b,Color:3b,Tags:["puffy","flat"]}"#,
    r#"summon aether:sheepuff -1.5 -60 1.5 {NoAI:1b,Silent:1b,Color:5b,Puffed:1b,Tags:["puffy","round"]}"#,
    r#"summon aether:sheepuff 0.5 -60 3.0 {NoAI:1b,Silent:1b,Age:-24000,Color:77b,Tags:["puffy","lamb"]}"#,
];
/// Finalized, so its colour is drawn; and one a dispenser shears.
const DRAWN: &[&str] = &[
    "summon aether:sheepuff 400.5 -60 8.5",
    r#"execute as @e[type=aether:sheepuff,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Color:0b,Tags:["puffy","drawn"]}"#,
    r#"summon aether:sheepuff 396.5 -60 8.5 {NoAI:1b,Silent:1b,Color:14b,Puffed:1b,Tags:["puffy","clipped"]}"#,
    r#"setblock 396 -60 7 minecraft:dispenser[facing=south]{Items:[{Slot:0b,id:"minecraft:shears"}]}"#,
    "setblock 396 -59 7 minecraft:redstone_block",
];
const CLIPPED: &[&str] = &[
    "data get entity @e[tag=clipped,limit=1] Puffed",
    "data get entity @e[tag=clipped,limit=1] Sheared",
    "data get block 396 -60 7 Items",
    r#"execute if entity @e[type=item,limit=1,nbt={Item:{id:"minecraft:red_wool"}}]"#,
];
/// Two lambs that graze, each kept on its one block: Aether grass under short grass, enough to puff up, and short grass
/// alone. One that falls puffed, and one that doesn't. A pair in love. All penned, so that none wanders off the loaded
/// land.
const FLOCK: &[&str] = &[
    "fill 391 -61 -1 393 -26 1 minecraft:barrier outline",
    "fill 391 -61 7 393 -46 9 minecraft:barrier outline",
    "fill 418 -61 8 425 -58 13 minecraft:barrier outline",
    "fill 402 -60 2 404 -58 4 minecraft:barrier outline",
    "setblock 403 -61 3 aether:aether_grass_block[double_drops=true]",
    "setblock 403 -60 3 minecraft:short_grass",
    "fill 409 -60 1 411 -58 3 minecraft:barrier outline",
    "setblock 410 -60 2 minecraft:short_grass",
    r#"summon aether:sheepuff 403.5 -60 3.5 {Silent:1b,Age:-24000,Tags:["puffy","grazer"]}"#,
    r#"summon aether:sheepuff 410.5 -60 2.5 {Silent:1b,Age:-24000,Sheared:1b,Tags:["puffy","mower"]}"#,
    r#"summon aether:sheepuff 392.5 -30 0.5 {Silent:1b,Puffed:1b,Tags:["puffy","floater"]}"#,
    r#"summon aether:sheepuff 392.5 -50 8.5 {Silent:1b,Tags:["puffy","faller"]}"#,
    r#"summon aether:sheepuff 420.5 -60 10.5 {Silent:1b,InLove:600,Color:0b,Tags:["puffy","lover"]}"#,
    r#"summon aether:sheepuff 422.5 -60 10.5 {Silent:1b,InLove:600,Color:14b,Tags:["puffy","lover"]}"#,
];
const FLOCK_SEEN: &[&str] = &[
    "data get entity @e[tag=grazer,limit=1] Age",
    "data get entity @e[tag=grazer,limit=1] Puffed",
    "data get entity @e[tag=mower,limit=1] Sheared",
    "data get entity @e[tag=mower,limit=1] Age",
    "data get entity @e[tag=floater,limit=1] Pos[1]",
    "data get entity @e[tag=floater,limit=1] Health",
    "data get entity @e[tag=faller,limit=1] Health",
    "execute if entity @e[type=aether:sheepuff,nbt={Color:6b}]",
    "execute if block 403 -61 3 aether:aether_dirt[double_drops=true]",
    "execute if block 403 -60 3 minecraft:air",
    "execute if block 410 -60 2 minecraft:air",
];

pub fn compare_sheepuff(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), SHEEPUFF_GROUP, &[(OPERATOR, sheepuffs)])
}

/// How much wool comes off is the sheepuff's luck: one of each packet about it is kept, and the wool goes.
fn shear(session: &mut Session, label: &str, sheepuff: i32) {
    let start = session.transcript.packets.len();
    use_on(session, label, SHEEPUFF_SHEARS, sheepuff);
    let mut kept = Vec::new();
    for packet in session.transcript.packets.split_off(start) {
        if !kept.contains(&packet) {
            kept.push(packet);
        }
    }
    session.transcript.packets.extend(kept);
    sweep(session);
}

fn sheepuffs(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, SHEEPUFF_FIELD);
    let pen = summon(session, SHEEPUFF, PEN);
    let [flat, round, lamb] = pen[..] else {
        return session.transcript.note(format!("three sheepuffs were to be summoned, not {pen:?}"));
    };
    use_on(session, "dyes the flat one", RED_DYES, flat);
    use_on(session, "dyes it the same again", RED_DYES, flat);
    use_on(session, "dyes the puffed one", RED_DYES, round);
    use_on(session, "dyes the lamb", RED_DYES, lamb);
    use_on(session, "feeds the lamb", SHEEPUFF_BERRIES, lamb);
    use_on(session, "feeds the flat one", SHEEPUFF_BERRIES, flat);
    use_on(session, "shears the lamb", SHEEPUFF_SHEARS, lamb);
    shear(session, "shears the puffed one", round);
    shear(session, "shears it again", round);
    shear(session, "shears it a third time", round);
    shear(session, "shears the flat one", flat);
    run(session, &["data get entity @s Inventory", "data get entity @e[tag=lamb,limit=1] Color", "kill @e[tag=lamb]", "data merge entity @e[tag=round,limit=1] {Sheared:0b}"]);
    for kill in ["kill @e[tag=flat]", "kill @e[tag=round]"] {
        let start = session.transcript.packets.len();
        run(session, &[kill]);
        // What is told of first, it or its drops, hangs on their ids, and those on how much wool there was.
        session.transcript.packets[start..].sort();
    }
    sweep(session);
    step_ticks_at_once(session, 25);
    sweep(session);
    run(session, &["forceload add 384 -16 431 31"]);
    run(session, DRAWN);
    step_ticks_at_once(session, 6);
    run(session, CLIPPED);
    run(session, FLOCK);
    for _ in 0..5 {
        step_ticks_at_once(session, 200);
    }
    run(session, FLOCK_SEEN);
    leave_nothing(session, &["kill @e[type=aether:sheepuff]"]);
    run(session, &["forceload remove 384 -16 431 31"]);
}

const BUNNY_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule spawn_mobs false",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s aether:blue_berry 16",
    "tick freeze",
];
const BUNNIES: &[&str] = &[
    r#"summon aether:aerbunny 2.5 -60 1.5 {NoAI:1b,Silent:1b,Rotation:[90f,0f],UUID:[I;1,2,3,6],Tags:["bunny","tame"]}"#,
    r#"summon aether:aerbunny -1.5 -60 1.5 {NoAI:1b,Silent:1b,Age:-24000,Tags:["bunny","kit"]}"#,
    r#"summon aether:aerbunny 0.5 -60 3.0 {NoAI:1b,Silent:1b,AfraidTime:7,Tags:["bunny","other"]}"#,
];
const CARRIED: &[&str] = &[
    "data get entity @e[tag=tame,limit=1] Pos",
    "data get entity @e[tag=tame,limit=1] Rotation",
    "data get entity @e[tag=tame,limit=1] Motion",
    "execute on passengers run data get entity @s UUID",
];
/// A pair in love in a pen, one that sinks, and one that a player hits.
const WARREN: &[&str] = &[
    "forceload add 384 -16 431 31",
    "fill 400 -60 0 404 -55 4 minecraft:barrier outline",
    "fill 401 -60 1 403 -56 3 minecraft:air",
    r#"summon aether:aerbunny 401.5 -60 1.5 {Silent:1b,InLove:600,Tags:["bunny","lover"]}"#,
    r#"summon aether:aerbunny 403.5 -60 3.5 {Silent:1b,InLove:600,Tags:["bunny","lover"]}"#,
    r#"summon aether:aerbunny 392.5 -20 0.5 {Silent:1b,Tags:["bunny","sinker"]}"#,
    r#"summon aether:aerbunny 420.5 -60 0.5 {Silent:1b,Tags:["bunny","hit"]}"#,
    "damage @e[tag=hit,limit=1] 1 minecraft:player_attack by @s",
    "data get entity @e[tag=hit,limit=1] Health",
    "execute if entity @e[tag=hit,nbt={AfraidTime:0}]",
];
const RETURNED: &[&str] = &["execute on passengers run data get entity @s Pos", "execute on passengers run data get entity @s Tags", "execute on passengers run data get entity @s UUID"];

pub fn compare_aerbunny(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), AERBUNNY_GROUP, &[(OPERATOR, aerbunnies), (OPERATOR, aerbunny_returns)])
}

fn aerbunnies(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    run(session, BUNNY_FIELD);
    warren(session);
    let bunnies = summon(session, "aether:aerbunny", BUNNIES);
    let [tame, kit, other] = bunnies[..] else {
        return session.transcript.note(format!("three aerbunnies were to be summoned, not {bunnies:?}"));
    };
    run(session, &["data get entity @e[tag=tame,limit=1] attributes", "data get entity @e[tag=other,limit=1] AfraidTime"]);
    use_on(session, "strokes the kit", EMPTY_SLOT, kit);
    use_on(session, "feeds the kit", BERRIES, kit);
    use_on(session, "feeds the tame one", BERRIES, tame);
    use_on(session, "lifts it", EMPTY_SLOT, tame);
    run(session, CARRIED);
    use_on(session, "lifts another too", EMPTY_SLOT, other);
    session.step("turns with it", &turn([40.0, 20.0], true), MOB_SETTLE);
    session.step("puffs it", &[payload("aether:aerbunny_puff", &tame.to_be_bytes())], MOB_SETTLE);
    session.step("sneaks with it", &[play::player_input(true)], MOB_SETTLE);
    run(session, CARRIED);
    session.step("stands up with it", &[play::player_input(false)], MOB_SETTLE);
    use_on(session, "sets it down", EMPTY_SLOT, tame);
    run(session, CARRIED);
    session.step("sneaks", &[play::player_input(true)], MOB_SETTLE);
    session.step("feeds the kit while sneaking", &[select(BERRIES), super::boats::use_on(kit, true)], MOB_SETTLE);
    session.step("feeds and lifts the other", &[select(BERRIES), super::boats::use_on(other, true)], MOB_SETTLE);
    session.step("stands up again", &[play::player_input(false)], MOB_SETTLE);
    // Its air would run out while the answers are waited for.
    run(session, &["data get entity @s Inventory", "effect give @s minecraft:water_breathing infinite 0 true", "setblock 0 -60 0 minecraft:water", "setblock 0 -59 0 minecraft:water"]);
    session.step("goes under water", &[], MOB_SETTLE);
    run(session, &["execute on passengers run data get entity @s UUID", "setblock 0 -59 0 minecraft:air", "setblock 0 -60 0 minecraft:air"]);
    run(session, &["kill @e[tag=other]", "tp @e[tag=tame,limit=1] 2.5 -60 1.5", "tp @s 0.5 -60 0.5 0 0"]);
    rest(session);
    // Where it would hop while it is carried is luck.
    use_on(session, "lifts it to haunt", EMPTY_SLOT, tame);
    run(session, &["data merge entity @e[tag=tame,limit=1] {NoAI:1b}", "gamemode spectator"]);
    session.step("haunts", &[], MOB_SETTLE);
    run(session, &["execute on passengers run data get entity @s UUID", "gamemode survival", "tp @e[tag=tame,limit=1] 2.5 -60 1.5", "tp @s 0.5 -60 0.5 0 0"]);
    rest(session);
    use_on(session, "lifts it to travel", EMPTY_SLOT, tame);
    // The kit stays loaded meanwhile, or it is another entity by the time they are back.
    run(session, &["data merge entity @e[tag=tame,limit=1] {NoAI:1b}", "forceload add -16 -16 15 15"]);
    for place in ["minecraft:the_end run tp @s 512.5 100 512.5 0 0", "minecraft:overworld run tp @s 0.5 -60 0.5 0 0"] {
        run(session, &["gamemode creative"]);
        // Whoever answers before the chunk is there and then stays still never sees the kit in it.
        session.transcript.confirm_on_chunk = place.starts_with("minecraft:overworld").then_some((-1, 0));
        session.step("travels with it", &[play::chat_command(&format!("execute in {place}"))], SETTLE);
        run(session, RETURNED);
    }
    run(session, &["gamemode survival", "kill @e[tag=kit]", "kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
}

/// The tame one stays where it is until it gets on something again.
fn rest(session: &mut Session) {
    run(session, &["data merge entity @e[tag=tame,limit=1] {NoAI:1b}"]);
    step_ticks_at_once(session, 65);
    run(session, &["data merge entity @e[tag=tame,limit=1] {NoAI:0b}"]);
}

fn warren(session: &mut Session) {
    run(session, WARREN);
    for _ in 0..3 {
        step_ticks_at_once(session, 20);
        run(session, &["data get entity @e[tag=sinker,limit=1] Pos[1]", "data get entity @e[tag=sinker,limit=1] Motion[1]"]);
    }
    for _ in 0..3 {
        step_ticks_at_once(session, 200);
    }
    run(session, &[
        "execute if entity @e[type=aether:aerbunny,tag=!bunny]",
        "data get entity @e[tag=sinker,limit=1] Health",
        "execute if entity @e[tag=hit,nbt={AfraidTime:0}]",
    ]);
    leave_nothing(session, &["kill @e[type=aether:aerbunny]"]);
    run(session, &["forceload remove 384 -16 431 31"]);
}

fn aerbunny_returns(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.step("settles with it", &[], MOB_SETTLE);
    run(session, RETURNED);
    run(session, &["kill @e[type=aether:aerbunny]"]);
    step_ticks_at_once(session, 25);
}

const MOA: &str = "aether:moa";
const MOA_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s aether:aechor_petal 16",
    "give @s aether:nature_staff",
    "give @s minecraft:saddle 2",
    "give @s aether:white_moa_egg 8",
    "tick freeze",
];
const PETALS: i16 = 0;
const STAFF: i16 = 1;
const MOA_SADDLES: i16 = 2;
const EGGS: i16 = 3;
/// On the ground, for even a silent one's wings are heard while it is off it.
const NEST: &[&str] = &[
    r#"summon aether:moa 2.5 -60 1.5 {NoAI:1b,Silent:1b,OnGround:1b,Rotation:[90f,0f],UUID:[I;1,2,3,7],MoaUUID:[I;5,6,7,8],MoaType:"aether:white",PlayerGrown:1b,RemainingJumps:2,Tags:["moa","grown"]}"#,
    r#"summon aether:moa -1.5 -60 1.5 {NoAI:1b,Silent:1b,OnGround:1b,MoaUUID:[I;5,6,7,9],MoaType:"aether:black",IsBaby:1b,Hungry:1b,PlayerGrown:1b,Tags:["moa","chick"]}"#,
    r#"summon aether:moa 0.5 -60 3.0 {NoAI:1b,Silent:1b,OnGround:1b,MoaUUID:[I;5,6,7,10],MoaType:"aether:blue",Health:5f,Tags:["moa","wild"]}"#,
];
const RAISED: &[&str] = &[
    "data get entity @e[tag=chick,limit=1] Age",
    "data get entity @e[tag=chick,limit=1] AmountFed",
    "data get entity @e[tag=chick,limit=1] Hungry",
];
const GROWN: &[&str] = &[
    "data get entity @e[tag=grown,limit=1] Pos",
    "data get entity @e[tag=grown,limit=1] Rotation",
    "data get entity @e[tag=grown,limit=1] Sitting",
    "data get entity @e[tag=grown,limit=1] Following",
    "data get entity @e[tag=grown,limit=1] Rider",
    "data get entity @e[tag=grown,limit=1] LastRider",
    "data get entity @e[tag=grown,limit=1] RemainingJumps",
];
const HATCHLING: &[&str] = &[
    "execute if entity @e[tag=!moa,type=aether:moa]",
    "data get entity @e[tag=!moa,type=aether:moa,limit=1] MoaType",
    "data get entity @e[tag=!moa,type=aether:moa,limit=1] PlayerGrown",
    "data get entity @e[tag=!moa,type=aether:moa,limit=1] Hungry",
    "data get entity @e[tag=!moa,type=aether:moa,limit=1] Age",
    "data get entity @e[tag=!moa,type=aether:moa,limit=1] Pos",
    "data get entity @s SelectedItem",
];
/// One that sinks, one that a husk steers, and one that sits. The husk's seat is a barrier's height off the ground.
const LOOSE_MOAS: &[&str] = &[
    "forceload add 384 -16 431 31",
    r#"summon aether:moa 392.5 -30 0.5 {Silent:1b,MoaType:"aether:black",Tags:["moa","sinker"]}"#,
    r#"summon aether:moa 410.5 -60 10.5 {Silent:1b,MoaType:"aether:blue",PlayerGrown:1b,Sitting:1b,Rotation:[30f,0f],Tags:["moa","sitter"]}"#,
    r#"summon aether:moa 420.5 -60 0.5 {Silent:1b,MoaType:"aether:white",PlayerGrown:1b,UUID:[I;1,2,3,8],Tags:["moa","ridden"],equipment:{saddle:{id:"minecraft:saddle"}}}"#,
    r#"summon minecraft:husk 420.5 -60 2.5 {NoAI:1b,Silent:1b,Rotation:[120f,20f],PersistenceRequired:1b,Tags:["moa","jockey"]}"#,
    "ride @e[tag=jockey,limit=1] mount @e[tag=ridden,limit=1]",
];
const LOOSE_SEEN: &[&str] = &[
    "data get entity @e[tag=sinker,limit=1] Pos[1]",
    "data get entity @e[tag=sinker,limit=1] Motion[1]",
    "data get entity @e[tag=sinker,limit=1] fall_distance",
    "data get entity @e[tag=sitter,limit=1] Pos",
    "data get entity @e[tag=ridden,limit=1] Pos",
    "data get entity @e[tag=ridden,limit=1] Rotation",
    "data get entity @e[tag=jockey,limit=1] Pos",
    "data get entity @e[tag=ridden,limit=1] RemainingJumps",
    "attribute @e[tag=ridden,limit=1] aether:moa_max_jumps base get",
];

pub fn compare_moa(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), MOA_GROUP, &[(OPERATOR, moas)])
}

fn moas(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    run(session, MOA_FIELD);
    let nest = summon(session, MOA, NEST);
    let [grown, chick, wild] = nest[..] else {
        return session.transcript.note(format!("three moas were to be summoned, not {nest:?}"));
    };
    raised(session, chick);
    use_on(session, "feeds the wild one", PETALS, wild);
    use_on(session, "shows the wild one the staff", STAFF, wild);
    use_on(session, "saddles the wild one", MOA_SADDLES, wild);
    use_on(session, "feeds one in good health", PETALS, grown);
    run(session, &["damage @e[tag=grown,limit=1] 5 minecraft:generic"]);
    use_on(session, "heals it", PETALS, grown);
    run(session, &["data get entity @e[tag=grown,limit=1] Health", "data get entity @e[tag=grown,limit=1] attributes"]);
    use_on(session, "rides without a saddle", EMPTY_SLOT, grown);
    use_on(session, "saddles it", MOA_SADDLES, grown);
    flown(session, grown);
    session.step("sneaks", &[play::player_input(true)], MOB_SETTLE);
    for label in ["tells it to follow", "tells it to stay"] {
        session.step(label, &[select(STAFF), super::boats::use_on(grown, true)], MOB_SETTLE);
        run(session, GROWN);
    }
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    run(session, &["data get entity @s Inventory", "kill @e[tag=moa]"]);
    sweep(session);
    step_ticks_at_once(session, 25);
    sweep(session);
    hatched(session);
    run(session, LOOSE_MOAS);
    for _ in 0..6 {
        step_ticks_at_once(session, 20);
        run(session, LOOSE_SEEN);
    }
    step_ticks_at_once(session, 200);
    run(session, &["data get entity @e[tag=sinker,limit=1] Pos[1]", "data get entity @e[tag=sinker,limit=1] Health", "data get entity @e[tag=sitter,limit=1] Pos"]);
    leave_nothing(session, &["kill @e[type=aether:moa]", "kill @e[tag=jockey]"]);
    run(session, &["forceload remove 384 -16 431 31"]);
    led(session);
}

/// Three meals make a chick grown, and each waits until it is hungry again.
fn raised(session: &mut Session, chick: i32) {
    use_on(session, "saddles the chick", MOA_SADDLES, chick);
    for meal in ["a first meal", "a second meal", "a third meal"] {
        use_on(session, &format!("gives it {meal}"), PETALS, chick);
        run(session, RAISED);
        use_on(session, "feeds it once more", PETALS, chick);
        run(session, &["data merge entity @e[tag=chick,limit=1] {Hungry:1b}"]);
    }
    run(session, RAISED);
}

fn flown(session: &mut Session, grown: i32) {
    use_on(session, "rides it", EMPTY_SLOT, grown);
    session.step("tells it to climb", &[payload("aether:sync_step_height", &grown.to_be_bytes())], MOB_SETTLE);
    session.step("turns it", &turn([40.0, 20.0], true), MOB_SETTLE);
    let rise = play::MoveVehicle { position: [2.5, -59.0, 1.5], rotation: [40.0, 0.0], on_ground: false };
    // Its wings beat while it is in the air, and getting off is refused on every tick that the player sneaks.
    session.transcript.begin_dropping_repeats();
    let start = session.transcript.packets.len();
    session.step("rises with it", &[play::move_vehicle(&rise)], MOB_SETTLE);
    run(session, GROWN);
    session.step("can't get off in the air", &[play::player_input(true)], MOB_SETTLE);
    run(session, &["ride @s dismount", "data get entity @s Pos"]);
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    let landing = play::MoveVehicle { position: [2.5, -60.0, 1.5], rotation: [40.0, 0.0], on_ground: true };
    session.step("lands with it", &[play::move_vehicle(&landing)], MOB_SETTLE);
    session.transcript.drop_repeats = None;
    flaps_last(session, start);
    session.step("gets off", &[play::player_input(true)], MOB_SETTLE);
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    run(session, &["tp @e[tag=grown,limit=1] 2.5 -60 1.5 90 0", "tp @s 0.5 -60 0.5 0 0"]);
    use_on(session, "sits it down", STAFF, grown);
    use_on(session, "rides it sitting", EMPTY_SLOT, grown);
    session.step("turns it sitting", &turn([70.0, 10.0], true), MOB_SETTLE);
    run(session, &["data get entity @s Pos"]);
    run(session, GROWN);
    session.step("gets off it sitting", &[play::player_input(true)], MOB_SETTLE);
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    run(session, &["tp @s 0.5 -60 0.5 0 0"]);
    use_on(session, "stands it up", STAFF, grown);
}

/// Keeps one of the wing beats heard since `start`: which steps they fall in is a matter of time.
fn flaps_last(session: &mut Session, start: usize) {
    let (flaps, mut told): (Vec<String>, Vec<String>) = session.transcript.packets.split_off(start).into_iter().partition(|entry| entry.starts_with("sound_entity "));
    told.extend(flaps.first().map(|flap| format!("wing beats {}", &flap[..flap.len().saturating_sub("3f800000 seed masked".len())])));
    session.transcript.packets.extend(told);
}

/// What an egg makes: on the ground, in a spawner and in water. A hatchling's own UUID is random, so it is asked about
/// instead of shown.
fn hatched(session: &mut Session) {
    let hand = Sequence::default();
    session.step("takes the eggs", &[select(EGGS)], MOB_SETTLE);
    session.answered("can't hatch one", &[hand.click(MAIN_HAND, GROUND, Direction::Up, FACE)]);
    run(session, &["gamemode creative"]);
    for (label, prepare, packet) in [
        ("hatches one", "setblock 0 -60 2 minecraft:air", hand.click(MAIN_HAND, GROUND, Direction::Up, FACE)),
        ("hatches one in water", "setblock 0 -61 1 minecraft:water", hand.use_item(MAIN_HAND, DOWN)),
    ] {
        run(session, &[prepare]);
        let start = session.transcript.packets.len();
        session.step(label, &[packet], MOB_SETTLE);
        session.transcript.packets.truncate(start);
        run(session, HATCHLING);
        run(session, &["kill @e[type=aether:moa]", "setblock 0 -61 1 minecraft:grass_block"]);
        sweep(session);
        step_ticks_at_once(session, 25);
        sweep(session);
    }
    run(session, &["setblock 0 -60 2 minecraft:spawner"]);
    session.answered("puts one in a spawner", &[hand.click(MAIN_HAND, [0, -60, 2], Direction::North, TOP)]);
    run(session, &["data get block 0 -60 2 SpawnData", "setblock 0 -60 2 minecraft:air", "data get entity @s SelectedItem", "gamemode survival"]);
}

/// One that follows its player: which way it takes is its own, but it gets there.
fn led(session: &mut Session) {
    let start = session.transcript.packets.len();
    run(session, &[
        r#"summon aether:moa 8.5 -60 0.5 {Silent:1b,MoaType:"aether:blue",PlayerGrown:1b,Tags:["moa","led"]}"#,
        "data modify entity @e[tag=led,limit=1] Following set from entity @s UUID",
    ]);
    step_ticks_at_once(session, 200);
    session.transcript.packets.truncate(start);
    run(session, &["execute at @s if entity @e[tag=led,distance=..5]"]);
    let start = session.transcript.packets.len();
    leave_nothing(session, &["kill @e[type=aether:moa]"]);
    session.transcript.packets.truncate(start);
}

/// A box of glass for the ridden whale: a ridden one flies on while the world is frozen, so only where it comes to rest
/// is the same on both servers.
const WHALE_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "fill -7 -47 23 8 -33 38 minecraft:glass hollow",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "tick freeze",
];
const WHALES: &[&str] = &[
    r#"summon aether:aerwhale 6.5 -58 8.5 {NoAI:1b,NoGravity:1b,OnGround:1b,Rotation:[40f,10f],UUID:[I;1,2,3,9],Tags:["whale","still"]}"#,
    r#"summon aether:aerwhale 0.5 -40 30.5 {Silent:1b,PersistenceRequired:1b,Tags:["whale","ridden"]}"#,
    "data get entity @e[tag=still,limit=1] Rotation",
    "data get entity @e[tag=still,limit=1] attributes",
];
const WHALE_SEEN: &[&str] = &[
    "data get entity @e[tag=ridden,limit=1] Pos",
    "data get entity @e[tag=ridden,limit=1] Motion",
    "data get entity @e[tag=ridden,limit=1] Rotation",
];

pub fn compare_aerwhale(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), AERWHALE_GROUP, &[(OPERATOR, aerwhales)])
}

fn aerwhales(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("aether:aerwhale").expect("the modpack has aerwhales") as i32);
    session.transcript.drifting_kinds.push(calcite_data::entity_type_id("aether:aerwhale").expect("the modpack has aerwhales") as i32);
    run(session, WHALE_FIELD);
    let whales = summon(session, "aether:aerwhale", WHALES);
    let [still, ridden] = whales[..] else {
        return session.transcript.note(format!("two aerwhales were to be summoned, not {whales:?}"));
    };
    use_on(session, "strokes one", EMPTY_SLOT, still);
    run(session, &["ride @s mount @e[tag=ridden,limit=1]"]);
    session.step("turns it", &turn([40.0, 20.0], true), MOB_SETTLE);
    for ticks in [100, 20] {
        step_ticks_at_once(session, ticks);
        run(session, WHALE_SEEN);
    }
    session.step("climbs", &turn([-100.0, -45.0], true), MOB_SETTLE);
    step_ticks_at_once(session, 150);
    run(session, WHALE_SEEN);
    session.step("holds the jump key", &[jump_key(session, true)], MOB_SETTLE);
    step_ticks_at_once(session, 60);
    run(session, WHALE_SEEN);
    session.step("lets go of the jump key", &[jump_key(session, false)], MOB_SETTLE);
    use_on(session, "strokes the one it rides", EMPTY_SLOT, ridden);
    run(session, &["ride @s dismount", "tp @s 0.5 -60 0.5 0 0", "kill @e[tag=ridden]", "fill -7 -47 23 8 -33 38 minecraft:air"]);
    step_ticks_at_once(session, 3);
    run(session, &["data get entity @e[tag=still,limit=1] Rotation", "damage @e[tag=still,limit=1] 1 minecraft:generic", "damage @e[tag=still,limit=1] 50 minecraft:generic"]);
    step_ticks_at_once(session, 25);
    sweep(session);
}

const RANGE: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "gamerule fire_spread_radius_around_player 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "fill -8 -61 -8 12 -61 12 minecraft:stone",
    "fill -8 -60 9 12 -56 9 minecraft:stone",
    "tick freeze",
    r#"summon minecraft:pig 3.5 -60 5.5 {NoAI:1b,Silent:1b,UUID:[I;1,2,4,1],Tags:["mark","pig"],attributes:[{id:"minecraft:max_health",base:200.0d}],Health:200f}"#,
    r#"summon minecraft:blaze 6.5 -60 5.5 {NoAI:1b,Silent:1b,OnGround:1b,UUID:[I;1,2,4,2],Tags:["mark","blaze"],attributes:[{id:"minecraft:max_health",base:200.0d}],Health:200f}"#,
];
/// Each shot, whose it is, and how long it flies.
const SHOTS: &[(&str, bool, u64)] = &[
    (r#"summon aether:cloud_crystal 3.5 -59.5 2.5 {UUID:[I;1,2,5,1],Tags:["shot"],Motion:[0.0d,0.0d,1.0d]}"#, false, 8),
    (r#"summon aether:cloud_crystal 6.5 -59.5 2.5 {UUID:[I;1,2,5,2],Tags:["shot"],Motion:[0.0d,0.0d,1.0d]}"#, true, 8),
    (r#"summon aether:cloud_crystal -3.5 -59.5 2.5 {UUID:[I;1,2,5,3],Tags:["shot"],Motion:[0.0d,0.0d,1.0d]}"#, false, 12),
    (r#"summon aether:fire_crystal 3.5 -59.5 2.5 {UUID:[I;1,2,5,4],Tags:["shot"],Motion:[0.0d,0.0d,1.0d]}"#, false, 3),
    (r#"summon aether:fire_crystal 3.5 -59.5 2.5 {UUID:[I;1,2,5,5],Tags:["shot"],Motion:[0.0d,0.0d,1.0d],ZSpeed:1.0d}"#, true, 8),
    (r#"summon aether:fire_crystal -3.5 -59.5 2.5 {UUID:[I;1,2,5,6],Tags:["shot"],Motion:[0.1d,0.0d,1.0d],XSpeed:0.1d,ZSpeed:1.0d}"#, true, 12),
    (r#"summon aether:ice_crystal 3.5 -59.5 2.5 {UUID:[I;1,2,5,7],Tags:["shot"],Motion:[0.0d,0.0d,1.0d],ZSpeed:1.0d}"#, false, 8),
    (r#"summon aether:ice_crystal -3.5 -59.5 2.5 {UUID:[I;1,2,5,8],Tags:["shot"],Motion:[0.1d,0.0d,1.0d],XSpeed:0.1d,ZSpeed:1.0d}"#, false, 12),
    (r#"summon aether:ice_crystal -3.5 -59.5 2.5 {UUID:[I;1,2,5,9],Tags:["shot"],Motion:[0.1d,0.0d,1.0d],XSpeed:0.1d,ZSpeed:1.0d,Attacked:1b}"#, false, 12),
    (r#"summon aether:thunder_crystal 3.5 -58.5 2.5 {UUID:[I;1,2,5,10],Tags:["shot"]}"#, true, 3),
    (r#"summon aether:zephyr_snowball 3.5 -59.5 2.5 {UUID:[I;1,2,5,11],Tags:["shot"],Motion:[0.0d,0.0d,1.0d]}"#, false, 8),
    (r#"summon aether:zephyr_snowball -3.5 -59.5 2.5 {UUID:[I;1,2,5,12],Tags:["shot"],Motion:[0.0d,0.1d,0.6d],acceleration_power:0.1d}"#, false, 14),
    (r#"summon aether:zephyr_snowball 0.5 -59.0 3.5 {UUID:[I;1,2,5,13],Tags:["shot"],Motion:[0.0d,0.0d,-1.0d]}"#, false, 5),
    (r#"summon aether:hammer_projectile 3.5 -59.5 2.5 {UUID:[I;1,2,5,14],Tags:["shot"],Motion:[0.0d,0.0d,1.0d]}"#, false, 8),
    (r#"summon aether:hammer_projectile 5.0 -58.5 5.5 {UUID:[I;1,2,5,15],Tags:["shot"],Motion:[0.05d,-0.5d,0.0d]}"#, true, 10),
    (r#"summon aether:golden_dart 3.5 -59.5 2.5 {UUID:[I;1,2,5,16],Tags:["shot"],Motion:[0.0d,0.0d,2.0d],NoGravity:1b,damage:0.5d}"#, true, 8),
    (r#"summon aether:poison_dart 3.5 -59.5 2.5 {UUID:[I;1,2,5,17],Tags:["shot"],Motion:[0.0d,0.0d,2.0d],NoGravity:1b,damage:0.25d}"#, false, 1),
    (r#"summon aether:enchanted_dart 3.5 -59.5 2.5 {UUID:[I;1,2,5,18],Tags:["shot"],Motion:[0.0d,0.0d,2.0d],NoGravity:1b,damage:1.5d}"#, false, 8),
    (r#"summon aether:poison_needle 3.5 -59.5 2.5 {UUID:[I;1,2,5,19],Tags:["shot"],Motion:[0.0d,0.0d,2.0d],damage:0.25d}"#, false, 1),
    (r#"summon aether:golden_dart -3.5 -59.5 2.5 {UUID:[I;1,2,5,20],Tags:["shot"],Motion:[0.0d,0.0d,2.0d],NoGravity:1b,pickup:1b}"#, false, 8),
    (r#"summon aether:enchanted_dart 0.5 -59.0 3.5 {UUID:[I;1,2,5,21],Tags:["shot"],Motion:[0.0d,0.0d,-1.0d],NoGravity:1b}"#, false, 5),
];
const SHOT_SEEN: &[&str] = &[
    "data get entity @e[tag=pig,limit=1] Health",
    "data get entity @e[tag=pig,limit=1] Fire",
    "data get entity @e[tag=pig,limit=1] active_effects",
    "data get entity @e[tag=pig,limit=1] Motion",
    "data get entity @e[tag=blaze,limit=1] Health",
    "data get entity @e[tag=shot,limit=1]",
    "data get entity @s Health",
    "kill @e[tag=shot]",
    "effect clear @e[tag=mark]",
    r#"data merge entity @e[tag=pig,limit=1] {Fire:0s,Health:200f,Motion:[0.0d,0.0d,0.0d]}"#,
    "tp @e[tag=pig] 3.5 -60 5.5",
    "tp @e[tag=blaze] 6.5 -60 5.5",
    "tp @s 0.5 -60 0.5 0 0",
];
const ARMS: &[&str] = &[
    "clear @s",
    "give @s aether:lightning_knife 2",
    "give @s aether:hammer_of_kingbdogz",
    r#"give @s aether:hammer_of_kingbdogz[custom_name="Hammer of Jeb"]"#,
    "give @s aether:golden_dart_shooter",
    "give @s aether:poison_dart_shooter[enchantments={infinity:1}]",
    "give @s aether:cloud_staff",
    "give @s aether:enchanted_dart_shooter",
    "give @s aether:golden_dart 2",
    "give @s aether:poison_dart 2",
];
const KNIVES: i16 = 0;
const HAMMER: i16 = 1;
const JEBS_HAMMER: i16 = 2;
const GOLDEN_SHOOTER: i16 = 3;
const POISON_SHOOTER: i16 = 4;
const CLOUD_STAFF: i16 = 5;
const ENCHANTED_SHOOTER: i16 = 6;
/// How each thing thrown by hand flies is the thrower's luck.
const FLUNG: [&str; 6] = ["aether:lightning_knife", "aether:hammer_projectile", "aether:golden_dart", "aether:poison_dart", "aether:enchanted_dart", "aether:cloud_crystal"];
const UPWARD: [f32; 2] = [0.0, -80.0];
/// The minions go by `Math.sin`, which HotSpot rounds its own way at right angles.
const ASIDE: [f32; 2] = [30.0, 0.0];
const MINIONS_SEEN: &[&str] = &[
    "execute as @e[type=aether:cloud_minion] run data get entity @s Pos",
    "execute as @e[type=aether:cloud_minion] run data get entity @s Rotation",
    "execute as @e[type=aether:cloud_minion] run data get entity @s Motion",
];

pub fn compare_weapons(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WEAPONS_GROUP, &[(OPERATOR, weapons)])
}

fn weapons(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    session.transcript.mask_mob_heads = true;
    session.transcript.scattered_particles = true;
    session.transcript.hidden_mover_kinds.push(shot_kind("aether:hammer_projectile"));
    run(session, RANGE);
    for (shot, owned, ticks) in SHOTS {
        run(session, &[shot]);
        if *owned {
            run(session, &["data modify entity @e[tag=shot,limit=1] Owner set from entity @s UUID"]);
        }
        step_ticks_at_once(session, *ticks);
        run(session, SHOT_SEEN);
    }
    struck_crystal(session);
    session.transcript.hidden_mover_kinds.extend(FLUNG.map(shot_kind));
    behind_shield(session);
    session.transcript.scattered_kinds.extend(FLUNG.map(shot_kind));
    armed(session);
    minions(session);
    dispensed(session);
    run(session, &["kill @e[tag=mark]"]);
    step_ticks_at_once(session, 25);
    sweep(session);
    forget_cooled(session);
}

fn shot_kind(name: &str) -> i32 {
    calcite_data::entity_type_id(name).expect("the modpack has the projectile") as i32
}

/// Leaves out what a player's own ticks, which go by the clock, set back to nothing: a stuck dart that falls out, and
/// having struck someone.
fn forget_cooled(session: &mut Session) {
    let keys = ["setAttackedWithInvisibility", "setGoldenDartCount", "setPoisonDartCount", "setEnchantedDartCount"].map(hex_of);
    session.transcript.packets.retain(|entry| !(entry.ends_with("0100") || entry.ends_with("0100000000")) || !keys.iter().any(|key| entry.contains(key.as_str())));
}

pub(super) fn hex_of(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// An ice crystal a player strikes flies off, and breaks at the next wall.
fn struck_crystal(session: &mut Session) {
    let crystals = summon(session, "aether:ice_crystal", &[r#"summon aether:ice_crystal 0.5 -59.0 2.5 {UUID:[I;1,2,5,40],Tags:["shot"]}"#]);
    let [crystal] = crystals[..] else {
        return session.transcript.note(format!("an ice crystal was to be summoned, not {crystals:?}"));
    };
    session.step("strikes the crystal", &[play::attack(crystal), super::sight::punch()], MOB_SETTLE);
    run(session, &["data get entity @e[tag=shot,limit=1]"]);
    step_ticks_at_once(session, 2);
    run(session, &["data get entity @e[tag=shot,limit=1] Pos", "kill @e[tag=shot]"]);
}

fn behind_shield(session: &mut Session) {
    let hand = Sequence::default();
    run(session, &["item replace entity @s weapon.mainhand with minecraft:shield"]);
    session.step("raises a shield", &[select(0), hand.use_item(MAIN_HAND, [0.0, 0.0])], MOB_SETTLE);
    for shot in ["zephyr_snowball", "golden_dart"] {
        run(session, &[&format!(r#"summon aether:{shot} 0.5 -59.0 3.5 {{Tags:["shot"],Motion:[0.0d,0.0d,-1.0d],NoGravity:1b}}"#)]);
        step_ticks_at_once(session, 5);
        run(session, &["data get entity @s SelectedItem", "data get entity @s Motion", "kill @e[tag=shot]"]);
    }
    session.step("lowers it", &[single(ItemAction::ReleaseUseItem)], MOB_SETTLE);
    run(session, &["clear @s", "item replace entity @s armor.feet with aether:sentry_boots", r#"summon aether:zephyr_snowball 0.5 -59.0 3.5 {Tags:["shot"],Motion:[0.0d,0.0d,-1.0d]}"#]);
    step_ticks_at_once(session, 5);
    run(session, &["data get entity @s Motion", "kill @e[tag=shot]", "item replace entity @s armor.feet with minecraft:air", "tp @s 0.5 -60 0.5 0 0"]);
}

fn armed(session: &mut Session) {
    let hand = Sequence::default();
    run(session, ARMS);
    for (label, slot) in [
        ("throws a knife", KNIVES),
        ("throws the hammer", HAMMER),
        ("throws it again too soon", HAMMER),
        ("throws Jeb's hammer too soon", JEBS_HAMMER),
        ("shoots a golden dart", GOLDEN_SHOOTER),
        ("shoots a poison dart", POISON_SHOOTER),
        ("shoots without a dart", ENCHANTED_SHOOTER),
    ] {
        session.step(label, &[select(slot), hand.use_item(MAIN_HAND, UPWARD)], SETTLE);
    }
    run(session, &[
        "data get entity @s Inventory",
        "data get entity @e[type=aether:lightning_knife,limit=1] Item",
        "data get entity @e[type=aether:golden_dart,limit=1] weapon",
        "data get entity @e[type=aether:golden_dart,limit=1] pickup",
        "data get entity @e[type=aether:golden_dart,limit=1] NoGravity",
        "data get entity @e[type=aether:golden_dart,limit=1] damage",
        "data get entity @e[type=aether:poison_dart,limit=1] pickup",
        "gamemode creative",
    ]);
    session.step("throws Jeb's hammer", &[select(JEBS_HAMMER), hand.use_item(MAIN_HAND, UPWARD)], SETTLE);
    session.step("shoots what it hasn't", &[select(ENCHANTED_SHOOTER), hand.use_item(MAIN_HAND, UPWARD)], SETTLE);
    run(session, &["data get entity @e[type=aether:enchanted_dart,limit=1] item", "gamemode survival"]);
    for kind in FLUNG {
        run(session, &[&format!("kill @e[type={kind}]")]);
    }
}

fn minions(session: &mut Session) {
    let hand = Sequence::default();
    session.step("calls the minions", &[select(CLOUD_STAFF), hand.use_item(MAIN_HAND, ASIDE)], MOB_SETTLE);
    session.step("calls them again", &[hand.use_item(MAIN_HAND, ASIDE)], MOB_SETTLE);
    run(session, MINIONS_SEEN);
    run(session, &["damage @e[type=aether:cloud_minion,limit=1] 5 minecraft:generic", "kill @e[type=aether:cloud_minion]", "execute if entity @e[type=aether:cloud_minion]"]);
    for ticks in [1, 1, 10] {
        step_ticks_at_once(session, ticks);
        run(session, MINIONS_SEEN);
    }
    let mut data = session.transcript.own_id.to_be_bytes().to_vec();
    write_utf(&mut data, "setHitting", 32767).expect("short key");
    data.extend_from_slice(&SYNCED_BOOLEAN.to_be_bytes());
    data.extend_from_slice(&[1, 1]);
    session.step("strikes with the staff", &[payload("aether:sync_aether_player_attachment", &data), super::sight::punch()], MOB_SETTLE);
    session.step("strikes again too soon", &[super::sight::punch()], MOB_SETTLE);
    step_ticks_at_once(session, 1);
    run(session, &["execute if entity @e[type=aether:cloud_crystal]", "data get entity @e[type=aether:cloud_crystal,limit=1] Owner", "kill @e[type=aether:cloud_crystal]", "tp @s 0.5 -60 5.5 120 0"]);
    for ticks in [1, 5, 20] {
        step_ticks_at_once(session, ticks);
        run(session, MINIONS_SEEN);
    }
    run(session, &["tp @s 0.5 -60 0.5 30 0"]);
    session.step("sneaks", &[play::player_input(true)], MOB_SETTLE);
    session.step("sends the minions away", &[hand.use_item(MAIN_HAND, ASIDE)], MOB_SETTLE);
    session.step("stands up", &[play::player_input(false)], MOB_SETTLE);
    step_ticks_at_once(session, 2);
    run(session, &["execute if entity @e[type=aether:cloud_minion]", "data get entity @s SelectedItem", "summon aether:cloud_minion 0.5 -58 3.5"]);
    step_ticks_at_once(session, 1);
    run(session, &["execute if entity @e[type=aether:cloud_minion]", "clear @s"]);
}

fn dispensed(session: &mut Session) {
    for item in ["lightning_knife", "hammer_of_kingbdogz", "golden_dart"] {
        run(session, &[
            &format!(r#"setblock -6 -60 -6 minecraft:dispenser[facing=up]{{Items:[{{Slot:0b,id:"aether:{item}"}}]}}"#),
            "setblock -6 -60 -7 minecraft:redstone_block",
        ]);
        step_ticks_at_once(session, 5);
        run(session, &["data get block -6 -60 -6 Items", "data get entity @e[type=aether:golden_dart,limit=1] NoGravity", "setblock -6 -60 -7 minecraft:air", "setblock -6 -60 -6 minecraft:air"]);
        for kind in FLUNG {
            run(session, &[&format!("kill @e[type={kind}]")]);
        }
    }
    run(session, &[r#"summon aether:lightning_knife -6.5 -58.5 -6.5 {Motion:[0.0d,-1.0d,0.0d]}"#]);
    step_ticks_at_once(session, 40);
    run(session, &["fill -8 -60 -8 -4 -58 -4 minecraft:air"]);
}
