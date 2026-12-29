//! Simple Backpacks against the modpack's Fabric server (see `fabric.rs`): every click on each size, tries at taking or
//! doubling the open backpack, what may go in, crafting and dyeing, chest loot, burning, dying, and the mod's settings.
//! The Fabric jar is a private build for 26.4.1 with the simpler recipes `modded/backpacks` describes.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play::{self, ClickInput, ItemAction};

use super::clicks::{Click, click, clicks, container_clicks};
use super::commands::{revoke_advancements, run};
use super::interaction::{MAIN_HAND, Sequence, select, single};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::{Script, compare_scattered_scenarios, compare_scenarios};
use super::waits::STEP;
use ClickInput::{Clone as Middle, Pickup, PickupAll, QuickCraft, QuickMove, Swap, Throw};

pub const GROUP: &str = "backpacks";
pub const SIZES_GROUP: &str = "backpacks-sizes";
pub const ITEMS_GROUP: &str = "backpacks-items";
pub const RECIPES_GROUP: &str = "backpacks-recipes";
pub const KEEP_GROUP: &str = "backpacks-keep";
pub const SPILL_GROUP: &str = "backpacks-spill";
pub const CONFIG_GROUP: &str = "backpacks-config";

pub const CONFIG: &str = "config/simplebackpacks.json";
pub const KEEP_FILES: &[(&str, &str)] = &[(CONFIG, r#"{"death": {"keepBackpackOnDeath": true, "spillContentsOnDeath": true}}"#)];
pub const SPILL_FILES: &[(&str, &str)] = &[(CONFIG, "{\n  // lenient\n  \"death\": {\"spillContentsOnDeath\": \"true\"}, \"rules\": null\n}")];
pub const CONFIG_FILES: &[(&str, &str)] = &[(
    CONFIG,
    r#"{"recipes": {"backpackMedium": false, "dyeing": false}, "rules": {"allowShulkerBoxes": true, "allowBundles": true, "allowNestedBackpacks": true, "allowStorageItems": true}, "loot": {"desertPyramid": {"small": 3, "big": 2}, "jungleTemple": {"empty": 1, "medium": -4, "small": 1}}}"#,
)];

const OUTSIDE: i16 = -999;
const OFFHAND_BUTTON: i8 = 40;
const OFF_HAND: i32 = 1;
const PERFORM_RESPAWN: i32 = 0;
const FORWARD: [f32; 2] = [-90.0, 0.0];
const SETTLE: Duration = Duration::from_millis(1500);
const BURNING: Duration = Duration::from_millis(2500);
const BODY_GONE: Duration = Duration::from_secs(3);
const TABLE: [i32; 3] = [2, -60, 0];
const SIDE: [f32; 3] = [0.0, 0.5, 0.5];

const FIELD: &[&str] = &["gamerule random_tick_speed 0", "tp @s 0.5 -60 0.5 -90 0", "clear"];
const LOOKS: &[&str] = &["data get entity @s Inventory", "data get entity @s equipment"];
const END: &[&str] = &["clear", "kill @e[type=item]"];

const SMALL: &str = r#"item replace entity @s hotbar.0 with simplebackpacks:backpack_small[container=[{slot:0,item:{id:"minecraft:diamond",count:20}},{slot:4,item:{id:"minecraft:iron_sword",components:{"minecraft:damage":7}}}]]"#;
const FILLED: &[&str] = &[
    "item replace entity @s hotbar.1 with stone 60",
    "item replace entity @s hotbar.2 with diamond 50",
    "item replace entity @s inventory.0 with diamond 5",
    "item replace entity @s inventory.1 with stone 30",
    "item replace entity @s inventory.2 with ender_pearl 16",
];

struct Slots {
    /// The first slot of the player's main inventory in the menu.
    main: i16,
    hotbar: i16,
}

fn slots(rows: i16) -> Slots {
    Slots { main: rows * 9, hotbar: rows * 9 + 27 }
}

fn open(session: &mut Session, hand: &Sequence, which: i32) {
    session.step("opens the backpack", &[hand.use_item(which, FORWARD)], STEP);
}

fn close(session: &mut Session) {
    let container = session.transcript.container;
    session.step("closes the backpack", &[play::container_close(container)], STEP);
}

fn start(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, FIELD);
}

/// Every kind of click between the backpack and the inventory.
fn handling(rows: i16) -> Vec<Click> {
    let Slots { main, hotbar } = slots(rows);
    let last = main - 1;
    vec![
        click("take the diamonds", 0, 0, Pickup, &[], ""),
        click("put them in the last slot", last, 0, Pickup, &[], ""),
        click("take half back", last, 1, Pickup, &[], ""),
        click("put one down", 1, 1, Pickup, &[], ""),
        click("add the rest to the last slot", last, 0, Pickup, &[], ""),
        click("shift stone in", hotbar + 1, 0, QuickMove, &[], ""),
        click("shift more stone in", main + 1, 0, QuickMove, &[], ""),
        click("shift pearls in", main + 2, 0, QuickMove, &[], ""),
        click("shift the sword out", 4, 0, QuickMove, &[], ""),
        click("shift diamonds out", last, 0, QuickMove, &[], ""),
        click("swap a slot with the hotbar", 0, 2, Swap, &[], ""),
        click("swap an empty slot with the hotbar", 6, 2, Swap, &[], ""),
        click("swap with the empty off hand", 6, OFFHAND_BUTTON, Swap, &[], ""),
        click("swap it back", 6, OFFHAND_BUTTON, Swap, &[], ""),
        click("pick up what is in the second slot", 1, 0, Pickup, &[], ""),
        click("gather its kind", 7, 0, PickupAll, &[], ""),
        click("start a drag", OUTSIDE, 0, QuickCraft, &[], ""),
        click("drag over a backpack slot", 7, 1, QuickCraft, &[], ""),
        click("drag over another", 5, 1, QuickCraft, &[], ""),
        click("drag over the open backpack", hotbar, 1, QuickCraft, &[], ""),
        click("drag over the inventory", main + 9, 1, QuickCraft, &[], ""),
        click("end the drag", OUTSIDE, 2, QuickCraft, &[], ""),
        click("put down what is left", main + 10, 0, Pickup, &[], ""),
        click("past the last slot", hotbar + 9, 0, Pickup, &[], ""),
    ]
}

/// Tries at moving the open backpack, which is locked in the first hotbar slot.
fn taking(rows: i16) -> Vec<Click> {
    let Slots { main, hotbar } = slots(rows);
    vec![
        click("pick up the open backpack", hotbar, 0, Pickup, &[], ""),
        click("pick up half of it", hotbar, 1, Pickup, &[], ""),
        click("shift it", hotbar, 0, QuickMove, &[], ""),
        click("throw it", hotbar, 0, Throw, &[], ""),
        click("throw all of it", hotbar, 1, Throw, &[], ""),
        click("clone it", hotbar, 2, Middle, &[], ""),
        click("swap it with another hotbar slot", hotbar, 3, Swap, &[], ""),
        click("swap it with itself", hotbar, 0, Swap, &[], ""),
        click("swap it with the off hand", hotbar, OFFHAND_BUTTON, Swap, &[], ""),
        click("swap it into its own full slot", 0, 0, Swap, &[], ""),
        click("swap it into its own empty slot", 8, 0, Swap, &[], ""),
        click("pick up stone", main + 3, 0, Pickup, &[], ""),
        click("stone onto the open backpack", hotbar, 0, Pickup, &[], ""),
        click("gather from the open backpack", hotbar, 0, PickupAll, &[], ""),
        click("stone back", main + 3, 0, Pickup, &[], ""),
    ]
}

fn small(session: &mut Session) {
    sized(session, SMALL, 1);
}

fn medium(session: &mut Session) {
    sized(session, &SMALL.replace("_small", "_medium"), 3);
}

fn big(session: &mut Session) {
    sized(session, &SMALL.replace("_small", "_big").replace("[container=", r#"[custom_name={text:"Loot",color:"gold"},dyed_color=255,container="#), 6);
}

fn sized(session: &mut Session, backpack: &str, rows: i16) {
    let hand = Sequence::default();
    start(session);
    run(session, FILLED);
    run(session, &[backpack]);
    open(session, &hand, MAIN_HAND);
    container_clicks(session, &handling(rows));
    // One at a time, as items lying together join up at their own pace.
    for button in [0, 1] {
        container_clicks(session, &[click("throw some", 7, button, Throw, &[], "")]);
        run(session, &["kill @e[type=item]"]);
    }
    run(session, LOOKS);
    run(session, &["item replace entity @s inventory.3 with stone 12"]);
    container_clicks(session, &taking(rows));
    run(session, LOOKS);
    close(session);
    // Opened again it shows what was left in it.
    open(session, &hand, MAIN_HAND);
    close(session);
    run(session, END);
}

/// Each way the backpack can leave the hand while it is open, with a click after it.
fn leaving(session: &mut Session) {
    let hand = Sequence::default();
    start(session);
    let Slots { main, .. } = slots(1);
    let take = || [click("take the diamonds afterwards", 0, 0, Pickup, &[], ""), click("put them away", 27, 0, Pickup, &[], "")];
    let number_key = [click("move it out of the hand with its number key", main + 5, 0, Swap, &[], "")];
    let ways: [(&str, Vec<Vec<u8>>); 4] = [
        ("selects another slot", vec![select(3)]),
        ("swaps hands", vec![single(ItemAction::SwapItemWithOffhand)]),
        ("drops it", vec![single(ItemAction::DropItem)]),
        ("selects another slot and comes back", vec![select(3), select(0)]),
    ];
    for (label, packets) in ways {
        run(session, &["clear", SMALL]);
        session.step("selects the backpack", &[select(0)], STEP);
        open(session, &hand, MAIN_HAND);
        session.step(label, &packets, STEP);
        container_clicks(session, &take());
        run(session, LOOKS);
        close(session);
        run(session, &["kill @e[type=item]"]);
    }
    run(session, &["clear", SMALL]);
    session.step("selects the backpack", &[select(0)], STEP);
    open(session, &hand, MAIN_HAND);
    container_clicks(session, &number_key);
    container_clicks(session, &take());
    run(session, LOOKS);
    for command in ["clear", "item replace entity @s hotbar.0 with simplebackpacks:backpack_small", "item replace entity @s hotbar.0 with dirt"] {
        run(session, &["clear", SMALL]);
        open(session, &hand, MAIN_HAND);
        run(session, &[command]);
        container_clicks(session, &take());
        run(session, LOOKS);
        close(session);
    }
    run(session, END);
}

/// Opened from the off hand, whose slot the menu does not show, and the number keys that would take it from there.
fn off_hand(session: &mut Session) {
    let hand = Sequence::default();
    start(session);
    run(session, &[&SMALL.replace("hotbar.0", "weapon.offhand"), "item replace entity @s hotbar.4 with stone 12"]);
    open(session, &hand, OFF_HAND);
    let Slots { main, hotbar } = slots(1);
    container_clicks(
        session,
        &[
            click("shift stone in", hotbar + 4, 0, QuickMove, &[], ""),
            click("shift diamonds out", 0, 0, QuickMove, &[], ""),
            click("swap a stored stack with the off hand", 4, OFFHAND_BUTTON, Swap, &[], ""),
            click("swap an empty slot with the off hand", 7, OFFHAND_BUTTON, Swap, &[], ""),
            click("take the backpack from the off hand", main + 2, OFFHAND_BUTTON, Swap, &[], ""),
            click("take from it afterwards", 1, 0, Pickup, &[], ""),
        ],
    );
    run(session, LOOKS);
    run(session, END);
}

const STORAGE: &[&str] = &[
    r#"item replace entity @s inventory.0 with shulker_box[container=[{slot:0,item:{id:"minecraft:dirt"}}]]"#,
    "item replace entity @s inventory.1 with bundle",
    "item replace entity @s inventory.2 with simplebackpacks:backpack_medium",
    r#"item replace entity @s inventory.3 with chest[container=[{slot:0,item:{id:"minecraft:dirt"}}]]"#,
    r#"item replace entity @s inventory.4 with stick[bundle_contents=[]]"#,
    "item replace entity @s inventory.5 with stick[container=[]]",
    "item replace entity @s inventory.6 with red_shulker_box",
    "item replace entity @s inventory.7 with simplebackpacks:iron_frame_small 3",
    "item replace entity @s hotbar.1 with blue_bundle",
    "item replace entity @s hotbar.2 with simplebackpacks:backpack_small",
];

/// What the storage rules let in, by shift, by hand and by number key.
fn storage(session: &mut Session) {
    let hand = Sequence::default();
    start(session);
    run(session, &["item replace entity @s hotbar.0 with simplebackpacks:backpack_medium"]);
    run(session, STORAGE);
    open(session, &hand, MAIN_HAND);
    let Slots { main, hotbar } = slots(3);
    let mut tries: Vec<Click> = (0..8).map(|slot| click("shift it in", main + slot, 0, QuickMove, &[], "")).collect();
    for slot in 0..8 {
        tries.push(click("pick it up", main + slot, 0, Pickup, &[], ""));
        tries.push(click("put it in", 18 + slot, 0, Pickup, &[], ""));
        tries.push(click("put it back", main + slot, 0, Pickup, &[], ""));
    }
    tries.extend([click("number key a bundle in", 26, 1, Swap, &[], ""), click("number key a backpack in", 25, 2, Swap, &[], "")]);
    tries.push(click("shift from the hotbar", hotbar + 2, 0, QuickMove, &[], ""));
    container_clicks(session, &tries);
    run(session, LOOKS);
    close(session);
    // A stored item the rules refuse can only be taken out whole.
    run(session, &[r#"item replace entity @s hotbar.0 with simplebackpacks:backpack_small[container=[{slot:0,item:{id:"minecraft:shulker_box"}},{slot:1,item:{id:"minecraft:bundle"}},{slot:2,item:{id:"simplebackpacks:backpack_big"}}]]"#]);
    open(session, &hand, MAIN_HAND);
    container_clicks(
        session,
        &[
            click("take the shulker box", 0, 0, Pickup, &[], ""),
            click("put it back in", 0, 0, Pickup, &[], ""),
            click("drop it", OUTSIDE, 0, Pickup, &[], ""),
            click("shift the bundle out", 1, 0, QuickMove, &[], ""),
            click("shift the backpack out", 2, 0, QuickMove, &[], ""),
        ],
    );
    run(session, LOOKS);
    run(session, END);
}

/// Items past the last slot go to the player when it opens; stacked backpacks do not open.
fn overflowing(session: &mut Session) {
    let hand = Sequence::default();
    start(session);
    let over = r#"item replace entity @s hotbar.0 with simplebackpacks:backpack_small[container=[{slot:8,item:{id:"minecraft:stone",count:3}},{slot:9,item:{id:"minecraft:dirt",count:4}},{slot:20,item:{id:"minecraft:apple",count:60}}]]"#;
    run(session, &["item replace entity @s inventory.4 with apple 10", over]);
    open(session, &hand, MAIN_HAND);
    run(session, LOOKS);
    close(session);
    run(session, &["item replace entity @s hotbar.0 with simplebackpacks:backpack_small[max_stack_size=16] 2"]);
    open(session, &hand, MAIN_HAND);
    run(session, LOOKS);
    run(session, END);
}

const RING: [i16; 8] = [1, 2, 3, 4, 6, 7, 8, 9];

/// Eight leather around what is in the third inventory slot, taken by shift.
fn ring() -> Vec<Click> {
    let mut steps = vec![click("pick up leather", 10, 0, Pickup, &[], "")];
    steps.extend(RING.map(|slot| click("leather around it", slot, 1, Pickup, &[], "")));
    steps.extend([
        click("leather back", 10, 0, Pickup, &[], ""),
        click("pick up the middle", 12, 0, Pickup, &[], ""),
        click("put it in the middle", 5, 0, Pickup, &[], ""),
        click("shift the result out", 0, 0, QuickMove, &[], ""),
        click("shift what is left out", 5, 0, QuickMove, &[], ""),
    ]);
    steps.extend(RING.map(|slot| click("shift the leather out", slot, 0, QuickMove, &[], "")));
    steps
}

/// The recipes: leather around a chest, then around each smaller backpack, which keeps what is in it, and dyes.
fn crafting(session: &mut Session) {
    let hand = Sequence::default();
    start(session);
    run(session, &["setblock 2 -60 0 crafting_table"]);
    let contents = r#"[custom_name="Mine",dyed_color=3847130,container=[{slot:2,item:{id:"minecraft:diamond",count:20}}]]"#;
    let middles = [
        "chest".to_owned(),
        format!("simplebackpacks:backpack_small{contents}"),
        format!("simplebackpacks:backpack_medium{contents}"),
        format!("simplebackpacks:backpack_big{contents}"),
    ];
    for middle in middles {
        run(session, &["clear", "item replace entity @s inventory.0 with leather 40", &format!("item replace entity @s inventory.2 with {middle}")]);
        session.step("opens the table", &[hand.click(MAIN_HAND, TABLE, Direction::West, SIDE)], STEP);
        container_clicks(session, &ring());
        run(session, LOOKS);
        close(session);
    }
    for size in ["small", "medium", "big"] {
        let backpack = format!("item replace entity @s inventory.0 with simplebackpacks:backpack_{size}{contents}");
        run(session, &["clear", &backpack, "item replace entity @s inventory.1 with red_dye 2"]);
        clicks(
            session,
            &[
                click("pick up the backpack", 9, 0, Pickup, &[], ""),
                click("backpack in the grid", 1, 0, Pickup, &[], ""),
                click("pick up the dye", 10, 0, Pickup, &[], ""),
                click("dye in the grid", 2, 1, Pickup, &[], ""),
                click("dye back", 10, 0, Pickup, &[], ""),
                click("shift the dyed backpack out", 0, 0, QuickMove, &[], ""),
                click("shift the backpack out", 1, 0, QuickMove, &[], ""),
                click("shift the dye out", 2, 0, QuickMove, &[], ""),
            ],
        );
        run(session, LOOKS);
    }
    let recipes = ["backpack_small", "backpack_medium", "backpack_big", "backpack_small_dye", "backpack_medium_dye", "backpack_big_dye"];
    for recipe in recipes {
        run(session, &[&format!("recipe give @s simplebackpacks:{recipe}"), &format!("advancement grant @s only simplebackpacks:recipes/simplebackpacks/{recipe}")]);
    }
    run(session, &["advancement grant @s only simplebackpacks:dye_backpack", "recipe take @s *"]);
    revoke_advancements(session);
    run(session, &["setblock 2 -60 0 air"]);
    run(session, END);
}

/// Both chests with the extra pool, and one without.
fn loot(session: &mut Session) {
    start(session);
    for table in ["desert_pyramid", "jungle_temple", "simple_dungeon"] {
        for _ in 0..12 {
            run(session, &[&format!("loot give @s loot minecraft:chests/{table}"), "data get entity @s Inventory", "clear"]);
        }
        run(session, &["kill @e[type=item]"]);
    }
    run(session, END);
}

const LAVA: &[&str] = &[
    "setblock 4 -61 4 lava",
    r#"summon item 4.5 -60.4 4.5 {Item:{id:"simplebackpacks:backpack_medium",components:{"minecraft:container":[{slot:3,item:{id:"minecraft:netherite_ingot",count:4}},{slot:9,item:{id:"minecraft:netherite_scrap"}}]}}}"#,
    r#"summon item 4.5 -60.4 4.5 {Item:{id:"simplebackpacks:backpack_small"}}"#,
];

fn burning(session: &mut Session) {
    start(session);
    run(session, LAVA);
    session.step("the backpacks burn", &[], BURNING);
    run(session, &["execute if entity @e[type=item]", "setblock 4 -61 4 grass_block"]);
    run(session, END);
}

const DYING: &[&str] = &[
    // Out of sight of where the player comes back, as the drops land anywhere, and in a chunk that stays loaded so they
    // can be counted. No more diamonds than always spill in one piece.
    "forceload add 400 0",
    "tp @s 408.5 -60 8.5 -90 0",
    r#"item replace entity @s hotbar.0 with simplebackpacks:backpack_small[container=[{slot:0,item:{id:"minecraft:diamond",count:9}},{slot:4,item:{id:"minecraft:iron_sword",components:{"minecraft:damage":7}}}]]"#,
    r#"item replace entity @s inventory.5 with simplebackpacks:backpack_big[custom_name="Big",container=[{slot:30,item:{id:"minecraft:gold_ingot",count:3}}]]"#,
    r#"item replace entity @s weapon.offhand with simplebackpacks:backpack_medium[container=[{slot:0,item:{id:"minecraft:emerald"}}]]"#,
    "item replace entity @s inventory.0 with stone 5",
];
/// What lies about, by item, wherever it landed.
const LYING: &[&str] = &[
    r#"execute if entity @e[type=item,nbt={Item:{id:"simplebackpacks:backpack_small"}}]"#,
    r#"execute if entity @e[type=item,nbt={Item:{id:"simplebackpacks:backpack_medium"}}]"#,
    r#"execute if entity @e[type=item,nbt={Item:{id:"simplebackpacks:backpack_big"}}]"#,
    r#"execute if entity @e[type=item,nbt={Item:{id:"minecraft:diamond"}}]"#,
    r#"execute if entity @e[type=item,nbt={Item:{id:"minecraft:gold_ingot"}}]"#,
    r#"execute if entity @e[type=item,nbt={Item:{id:"minecraft:emerald"}}]"#,
    r#"execute if entity @e[type=item,nbt={Item:{id:"minecraft:stone"}}]"#,
];

fn die(session: &mut Session, label: &str) {
    session.step(label, &[play::chat_command("kill @s")], BODY_GONE);
    session.defer_teleports();
    session.step("respawns", &[play::client_command(PERFORM_RESPAWN)], SETTLE);
    session.confirm_teleport();
    session.step("has arrived", &[], SETTLE);
    session.transcript.confirm_teleports = true;
    run(session, LOOKS);
    run(session, LYING);
    run(session, &["kill @e[type=item]", "forceload remove 400 0"]);
}

/// Dying with the backpack closed, with it open and changed, and with keepInventory on.
fn dying(session: &mut Session) {
    let hand = Sequence::default();
    start(session);
    run(session, DYING);
    die(session, "dies");
    run(session, FIELD);
    run(session, DYING);
    session.step("selects the backpack", &[select(0)], STEP);
    open(session, &hand, MAIN_HAND);
    container_clicks(session, &[click("shift diamonds out", 0, 0, QuickMove, &[], ""), click("hold the sword", 4, 0, Pickup, &[], "")]);
    die(session, "dies with it open");
    run(session, &["gamerule keep_inventory true"]);
    run(session, FIELD);
    run(session, DYING);
    die(session, "dies keeping everything");
    run(session, &["gamerule keep_inventory false"]);
    run(session, END);
}

/// Nested backpacks allowed: one in another. A number key can also put the open one in itself, which loses it as in the
/// original; the copy the client sees for that one tick is not the same, so it is not compared.
fn nesting(session: &mut Session) {
    let hand = Sequence::default();
    start(session);
    run(session, &[SMALL, "item replace entity @s inventory.0 with simplebackpacks:backpack_big"]);
    open(session, &hand, MAIN_HAND);
    container_clicks(session, &[click("shift the big backpack in", 9, 0, QuickMove, &[], "")]);
    run(session, LOOKS);
    close(session);
    open(session, &hand, MAIN_HAND);
    container_clicks(session, &[click("shift it back out", 1, 0, QuickMove, &[], "")]);
    run(session, LOOKS);
    run(session, END);
}

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let scenes: &[(&str, Script)] = &[(OPERATOR, small), (OPERATOR, leaving), (OPERATOR, off_hand)];
    compare_scenarios((fabric, None), (ours, None), GROUP, scenes)
}

pub fn compare_sizes(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), SIZES_GROUP, &[(OPERATOR, medium), (OPERATOR, big)])
}

pub fn compare_recipes(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), RECIPES_GROUP, &[(OPERATOR, crafting), (OPERATOR, loot)])
}

pub fn compare_items(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let scenes: &[(&str, Script)] = &[(OPERATOR, storage), (OPERATOR, overflowing), (OPERATOR, burning), (OPERATOR, dying)];
    compare_scenarios((fabric, None), (ours, None), ITEMS_GROUP, scenes)
}

pub fn compare_deaths(fabric: SocketAddr, ours: SocketAddr, group: &str) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), group, &[(OPERATOR, dying)])
}

pub fn compare_settings(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let scenes: &[(&str, Script)] = &[(OPERATOR, storage), (OPERATOR, nesting), (OPERATOR, crafting), (OPERATOR, loot)];
    compare_scenarios((fabric, None), (ours, None), CONFIG_GROUP, scenes)
}
