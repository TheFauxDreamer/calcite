//! Better End's rituals, stations and gear against the modpack's Fabric server (see `fabric.rs`).
//!
//! `betterend-infusion`: infusions finished, disturbed and stopped halfway.
//!
//! `betterend-portal`: an eternal portal lit, what it builds in the End, a player and an animal through it and back, a
//! broken frame, a crystal taken away, and `/be`.
//!
//! `betterend-stations`: the End stone smelter by hand and by hoppers, hammering and renaming on anvils of every level,
//! brewing, and tables far away.
//!
//! `betterend-gear`: crystalite armour, elytra, hammers that push and break in cubes, blindness, endermen, the
//! guidebook, and waking at an obelisk.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::{Direction, registry};
use calcite_protocol::play::{self, ClickInput, InteractRequest};

use super::clicks::{click, container_clicks};
use super::commands::{run, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence, turn};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::{Script, compare_scenarios};

pub const INFUSION_GROUP: &str = "betterend-infusion";
pub const PORTAL_GROUP: &str = "betterend-portal";
pub const STATIONS_GROUP: &str = "betterend-stations";
pub const GEAR_GROUP: &str = "betterend-gear";

const EDGE: [f32; 3] = [0.5, 0.9, 0.5];
const PERFORM_RESPAWN: i32 = 0;
const TRAVEL: Duration = Duration::from_secs(4);
const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "gamerule spawn_mobs false",
    "tp @s 0.5 -60 0.5 0 60",
    "gamemode survival",
    "clear",
    "tick freeze",
];

pub fn compare(group: &str, fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let script: Script = match group {
        INFUSION_GROUP => infusion,
        PORTAL_GROUP => portal,
        STATIONS_GROUP => stations,
        _ => gear,
    };
    compare_scenarios((fabric, None), (ours, None), group, &[(OPERATOR, script)])
}

fn begin(session: &mut Session) -> Sequence {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, FIELD);
    Sequence::default()
}

fn hold(session: &mut Session, item: &str) {
    run(session, &[&format!("item replace entity @s weapon.mainhand with {item}")]);
}

fn use_block(session: &mut Session, hand: &Sequence, label: &str, pos: [i32; 3]) {
    session.answered(label, &[hand.click(MAIN_HAND, pos, Direction::North, EDGE)]);
}

/// Runs something whose packets depend on chance or on when a tick lands, and forgets them.
fn unseen(session: &mut Session, act: impl FnOnce(&mut Session)) {
    let start = session.transcript.packets.len();
    act(session);
    session.transcript.packets.truncate(start);
}

const MIDDLE: [i32; 3] = [0, -60, 6];
/// North, north-east and on round the infusion pedestal.
const RING: [[i32; 2]; 8] = [[0, -3], [2, -2], [3, 0], [2, 2], [0, 3], [-2, 2], [-3, 0], [-2, -2]];
const CRYSTAL: [&str; 8] = [
    "betterend:crystal_shards",
    "betterend:ender_shard",
    "betterend:crystal_shards",
    "betterend:ender_shard",
    "betterend:crystal_shards",
    "betterend:ender_shard",
    "betterend:crystal_shards",
    "betterend:ender_shard",
];

fn lay_ring(session: &mut Session, items: [&str; 8]) {
    let [x, y, z] = MIDDLE;
    for ([dx, dz], item) in RING.into_iter().zip(items).skip(1) {
        run(session, &[&format!("item replace block {} {y} {} container.0 with {item}", x + dx, z + dz)]);
    }
}

fn infusion(session: &mut Session) {
    let hand = begin(session);
    let [x, y, z] = MIDDLE;
    let first = [x + RING[0][0], y, z + RING[0][1]];
    let look: &[&str] = &["data get block 0 -60 6", "data get block 0 -60 3", "data get block 2 -60 4"];
    run(session, &[&format!("setblock {x} {y} {z} betterend:infusion_pedestal")]);
    for [dx, dz] in RING {
        run(session, &[&format!("setblock {} {y} {} betterend:andesite_pedestal", x + dx, z + dz)]);
    }
    lay_ring(session, CRYSTAL);
    run(session, &["item replace block 0 -60 6 container.0 with end_crystal"]);
    run(session, look);
    hold(session, "betterend:crystal_shards 9");
    use_block(session, &hand, "lays the last shard down", first);
    run(session, look);
    step_ticks_at_once(session, 3);
    run(session, look);
    step_ticks_at_once(session, 246);
    run(session, look);
    step_ticks_at_once(session, 3);
    run(session, look);
    run(session, &["execute if entity @s[advancements={betterend:infusion_finished=true}]"]);
    // Again, disturbed: a catalyst taken off, a pedestal broken and put back.
    lay_ring(session, CRYSTAL);
    run(session, &["item replace block 0 -60 6 container.0 with end_crystal"]);
    use_block(session, &hand, "lays another shard down", first);
    step_ticks_at_once(session, 40);
    run(session, look);
    hold(session, "air");
    use_block(session, &hand, "takes it off", first);
    step_ticks_at_once(session, 2);
    run(session, look);
    hold(session, "betterend:crystal_shards 9");
    use_block(session, &hand, "lays it down again", first);
    step_ticks_at_once(session, 10);
    run(session, look);
    run(session, &["effect give @s haste infinite 255 true"]);
    hold(session, "diamond_pickaxe");
    session.answered("breaks the pedestal", &[hand.start(first)]);
    run(session, &["execute as @e[type=item] run data get entity @s Item.id"]);
    step_ticks_at_once(session, 5);
    run(session, look);
    run(session, &["kill @e[type=item]", "setblock 0 -60 3 betterend:andesite_pedestal"]);
    step_ticks_at_once(session, 2);
    run(session, look);
    hold(session, "betterend:crystal_shards 9");
    use_block(session, &hand, "lays it on the new pedestal", first);
    step_ticks_at_once(session, 4);
    run(session, look);
    // A different recipe on the same pedestals.
    lay_ring(session, ["", "lapis_lazuli", "golden_sword", "lapis_lazuli", "iron_sword", "lapis_lazuli", "golden_sword", "lapis_lazuli"]);
    run(session, &["item replace block 0 -60 3 container.0 with betterend:enchanted_petal", "item replace block 0 -60 6 container.0 with book"]);
    step_ticks_at_once(session, 301);
    run(session, look);
    step_ticks_at_once(session, 2);
    run(session, look);
    hold(session, "air");
    use_block(session, &hand, "takes what it made", MIDDLE);
    run(session, &["data get entity @s SelectedItem"]);
}

/// The middle of the lit portal's lowest row.
const GATE: [i32; 3] = [0, -60, 10];
/// The six pedestals around it, the last within reach of the player at `[0.5, -60, 3.5]`.
const PEDESTALS: [[i32; 2]; 6] = [[0, 16], [5, 14], [-5, 14], [-5, 6], [5, 6], [0, 4]];
/// Half of the frame, from the block below the gate up.
const FRAME: [[i32; 2]; 9] = [[0, 0], [1, 0], [2, 1], [3, 2], [3, 3], [3, 4], [2, 5], [1, 6], [0, 6]];
const HOME: &str = "execute in minecraft:overworld run tp @s 0.5 -60 3.5 0 30";
const GATE_LOOKS: &[&str] = &[
    "execute if block 0 -60 10 betterend:end_portal_block",
    "execute if block 0 -61 10 betterend:flavolite_runed_eternal[active=true]",
    "execute if block 0 -61 10 betterend:flavolite_runed_eternal[active=false]",
    "execute if block 0 -55 10 betterend:flavolite_runed_eternal[active=true]",
    "data get block 0 -60 4",
    "data get block 5 -60 14",
];

fn portal(session: &mut Session) {
    let hand = begin(session);
    run(session, &["gamemode creative", "time set 6000", HOME]);
    for [aside, up] in FRAME {
        run(session, &[
            &format!("setblock {aside} {} 10 betterend:flavolite_runed_eternal", GATE[1] - 1 + up),
            &format!("setblock {} {} 10 betterend:flavolite_runed_eternal", -aside, GATE[1] - 1 + up),
        ]);
    }
    for [x, z] in PEDESTALS {
        run(session, &[&format!("setblock {x} -60 {z} betterend:eternal_pedestal")]);
    }
    run(session, &["execute in minecraft:the_end run forceload add -32 -32 47 47"]);
    unseen(session, |session| session.step_for("waits for the End", &[], TRAVEL));
    for [x, z] in PEDESTALS {
        hold(session, "betterend:eternal_crystal 9");
        run(session, &[&format!("tp @s {}.5 -60 {}.5 0 60", x, z - 1)]);
        use_block(session, &hand, "lays a crystal down", [x, -60, z]);
        run(session, &[&format!("data get block {x} -60 {z}")]);
    }
    run(session, &[HOME]);
    run(session, GATE_LOOKS);
    run(session, &["be locate_portal", "execute if block 0 -60 3 light_blue_concrete", "execute if block 0 -60 3 red_concrete", "setblock 0 -60 3 air", "be locate_portal_frame", "execute if block 0 -60 3 red_concrete", "setblock 0 -60 3 air"]);
    let there: &[&str] = &["data get entity @s Dimension", "data get entity @s Pos", "data get entity @s Rotation"];
    // What it built at the other end, told by a copy of it.
    let copy = "execute at @s run clone from minecraft:the_end ~-9 ~-4 ~-9 ~9 ~8 ~9 to minecraft:overworld 40 -60 40";
    unseen(session, |session| {
        run(session, &["tp @s 0.5 -60 10.5 0 0"]);
        session.step_for("walks through the gate", &[], TRAVEL);
    });
    run(session, there);
    unseen(session, |session| run(session, &[copy]));
    unseen(session, |session| {
        run(session, &["execute at @s run tp @s ~ ~ ~4"]);
        session.step_for("waits out the cooldown", &[], Duration::from_secs(1));
        run(session, &["be locate_portal"]);
    });
    unseen(session, |session| {
        run(session, &["execute in minecraft:overworld run tp @s 40.5 -40 40.5 0 60"]);
        session.step_for("goes home", &[], TRAVEL);
    });
    for y in -60..-48 {
        for block in ["betterend:flavolite_runed_eternal[active=true]", "betterend:end_portal_block[axis=x]", "betterend:end_portal_block[axis=z]", "betterend:flavolite_tiles", "air"] {
            run(session, &[&format!("execute store result score @s n run fill 40 {y} 40 58 {y} 58 stone replace {block}")]);
        }
    }
    run(session, &["fill 40 -60 40 58 -48 58 air", HOME]);
    // An animal, there and back.
    run(session, &["summon pig 0.5 -60 10.5 {UUID:[I;9,7,7,1],NoAI:1b,Tags:[\"guest\"]}"]);
    step_ticks_at_once(session, 5);
    run(session, &["execute as @e[tag=guest] run data get entity @s Dimension", "execute as @e[tag=guest] run data get entity @s Pos", "execute as @e[tag=guest] run data get entity @s Rotation", "execute as @e[tag=guest] run data get entity @s PortalCooldown"]);
    step_ticks_at_once(session, 320);
    run(session, &["execute as @e[tag=guest] at @s run tp @s ~ ~ ~"]);
    step_ticks_at_once(session, 5);
    run(session, &["execute as @e[tag=guest] run data get entity @s Pos", "kill @e[tag=guest]"]);
    run(session, GATE_LOOKS);
    hold(session, "air");
    use_block(session, &hand, "takes a crystal away", [0, -60, 4]);
    run(session, GATE_LOOKS);
    hold(session, "betterend:eternal_crystal 9");
    use_block(session, &hand, "lays it down again", [0, -60, 4]);
    run(session, GATE_LOOKS);
    run(session, &["setblock 3 -58 10 air destroy"]);
    step_ticks_at_once(session, 3);
    run(session, GATE_LOOKS);
    run(session, &["setblock 3 -58 10 betterend:flavolite_runed_eternal"]);
    hold(session, "air");
    use_block(session, &hand, "takes it once more", [0, -60, 4]);
    hold(session, "betterend:eternal_crystal 9");
    use_block(session, &hand, "lights the mended gate", [0, -60, 4]);
    run(session, GATE_LOOKS);
    run(session, &["execute if entity @s[advancements={betterend:portal_on=true}]", "execute if entity @s[advancements={betterend:portal_travel=true}]"]);
    // The name it gives a biome has an address in it, and chunks arrive as they please.
    for _ in 0..3 {
        unseen(session, |session| {
            run(session, &["execute in minecraft:the_end run tp @s 20.5 90 20.5", "execute at @s run be tpnext"]);
            session.step_for("arrives", &[], TRAVEL);
        });
        run(session, there);
    }
    unseen(session, |session| {
        run(session, &["execute in minecraft:overworld run tp @s 0.5 -60 0.5 0 0"]);
        session.step_for("goes home for good", &[], TRAVEL);
    });
}

fn stations(session: &mut Session) {
    let hand = begin(session);
    smelter(session, &hand);
    hammering(session, &hand);
    brewing(session);
    tables(session, &hand);
}

fn close(session: &mut Session, label: &str) {
    let container = session.transcript.container;
    session.answered(label, &[play::container_close(container)]);
}

fn smelter(session: &mut Session, hand: &Sequence) {
    const LOOK: &[&str] = &["data get block 0 -60 2"];
    run(session, &[
        "setblock 0 -60 2 betterend:end_stone_smelter",
        "data get block 0 -60 2",
        "item replace entity @s inventory.0 with betterend:thallasium_ingot 3",
        "item replace entity @s inventory.1 with betterend:ender_dust 5",
        "item replace entity @s inventory.2 with coal 2",
        "item replace entity @s inventory.3 with raw_iron 2",
        "item replace entity @s inventory.4 with iron_helmet",
        "item replace entity @s inventory.5 with iron_boots",
        "item replace entity @s inventory.6 with lava_bucket",
        "item replace entity @s inventory.7 with stick 4",
    ]);
    use_block(session, hand, "opens the smelter", [0, -60, 2]);
    for (label, slot) in [("shifts thallasium in", 4), ("shifts dust in", 5), ("shifts coal in", 6), ("shifts a stick, which goes nowhere here", 11)] {
        container_clicks(session, &[click(label, slot, 0, ClickInput::QuickMove, &[], "")]);
    }
    run(session, LOOK);
    step_ticks_at_once(session, 5);
    run(session, LOOK);
    step_ticks_at_once(session, 400);
    run(session, LOOK);
    container_clicks(session, &[click("takes what it made", 3, 0, ClickInput::QuickMove, &[], "")]);
    run(session, &["data get entity @s Inventory", "data get entity @s XpTotal"]);
    run(session, &["item replace block 0 -60 2 container.0 with air", "item replace block 0 -60 2 container.1 with air"]);
    for (label, slot) in [("shifts a helmet in", 8), ("shifts boots in", 9)] {
        container_clicks(session, &[click(label, slot, 0, ClickInput::QuickMove, &[], "")]);
    }
    step_ticks_at_once(session, 500);
    run(session, LOOK);
    close(session, "closes the smelter");
    // Blasting alone, by hoppers, and what falls out of it.
    run(session, &[
        "setblock 4 -60 4 betterend:end_stone_smelter[facing=west]",
        r#"setblock 4 -59 4 hopper[facing=down]{Items:[{Slot:0b,id:"minecraft:raw_iron",count:2},{Slot:1b,id:"betterend:ender_dust",count:1}]}"#,
        r#"setblock 5 -60 4 hopper[facing=west]{Items:[{Slot:0b,id:"minecraft:raw_gold",count:1},{Slot:1b,id:"minecraft:lava_bucket",count:1}]}"#,
        "setblock 4 -61 4 hopper",
        "setblock 3 -60 4 comparator[facing=east]",
    ]);
    let looks: &[&str] = &["data get block 4 -60 4", "data get block 4 -59 4 Items", "data get block 5 -60 4 Items", "data get block 4 -61 4 Items", "data get block 3 -60 4"];
    step_ticks_at_once(session, 60);
    run(session, looks);
    step_ticks_at_once(session, 400);
    run(session, looks);
    run(session, &[
        r#"setblock 2 -60 4 betterend:end_stone_smelter{Items:[{Slot:0b,id:"minecraft:raw_gold",count:8},{Slot:3b,id:"minecraft:gold_ingot",count:3}]}"#,
        "data get block 2 -60 4",
        "setblock 2 -60 4 air",
        "kill @e[type=item]",
        "fill -4 -60 1 6 -57 6 air",
        "setblock 4 -61 4 grass_block",
        "clear",
        "kill @e[type=!player]",
    ]);
}

fn hammering(session: &mut Session, hand: &Sequence) {
    run(session, &["experience add @s 40 levels"]);
    for (anvil, tool, thing) in [
        ("minecraft:anvil", "betterend:iron_hammer", "betterend:thallasium_ingot 4"),
        ("minecraft:anvil", "betterend:iron_hammer", "ender_pearl 4"),
        ("betterend:thallasium_anvil", "betterend:iron_hammer", "ender_pearl 4"),
        ("betterend:thallasium_anvil", "betterend:iron_hammer", "betterend:thallasium_ingot 4"),
        ("betterend:terminite_anvil", "betterend:diamond_hammer", "betterend:terminite_ingot 4"),
        ("betterend:terminite_anvil", "betterend:iron_hammer[damage=248]", "ender_pearl 4"),
        ("betterend:aeternium_anvil", "betterend:aeternium_hammer", "betterend:aeternium_ingot 4"),
        ("betterend:aeternium_anvil", "iron_sword[damage=100]", "iron_ingot 4"),
    ] {
        run(session, &[
            "clear",
            &format!("setblock 0 -60 2 {anvil}"),
            &format!("item replace entity @s inventory.0 with {thing}"),
            &format!("item replace entity @s inventory.1 with {tool}"),
        ]);
        use_block(session, hand, &format!("opens {anvil}"), [0, -60, 2]);
        let first = if tool.starts_with("iron_sword") { [4, 3] } else { [3, 4] };
        container_clicks(session, &[click("shifts the first in", first[0], 0, ClickInput::QuickMove, &[], "")]);
        container_clicks(session, &[click("shifts the second in", first[1], 0, ClickInput::QuickMove, &[], "")]);
        let container = session.transcript.container;
        for button in [1, 1, 0, 0, 0, 1, 7] {
            session.answered(&format!("turns to another thing with {button}"), &[play::container_button_click(container, button)]);
        }
        session.answered("tries to name it", &[play::rename_item("Wand")]);
        container_clicks(session, &[click("takes one", 2, 0, ClickInput::Pickup, &[], "")]);
        container_clicks(session, &[click("puts it away", 20, 0, ClickInput::Pickup, &[], "")]);
        container_clicks(session, &[click("takes one with a shift", 2, 0, ClickInput::QuickMove, &[], "")]);
        close(session, "closes the anvil");
        run(session, &["data get entity @s Inventory", "data get entity @s XpLevel", &format!("execute if block 0 -60 2 {anvil}")]);
    }
    run(session, &["clear", "setblock 0 -60 2 betterend:thallasium_anvil[destruction=1]", "experience add @s 100 levels"]);
    let sticks: Vec<String> = (0..20).map(|slot| format!("item replace entity @s inventory.{slot} with stick")).collect();
    run(session, &sticks.iter().map(String::as_str).collect::<Vec<_>>());
    use_block(session, hand, "opens a worn anvil", [0, -60, 2]);
    for slot in 3..23 {
        container_clicks(session, &[click("shifts a stick in", slot, 0, ClickInput::QuickMove, &[], "")]);
        session.answered("names it Wand", &[play::rename_item("Wand")]);
        container_clicks(session, &[click("takes the wand, which wears the anvil by chance", 2, 0, ClickInput::QuickMove, &[], "")]);
    }
    close(session, "closes what is left of it");
    run(session, &["clear", "experience set @s 0 levels", "experience set @s 0 points", "setblock 0 -60 2 air", "kill @e[type=item]"]);
}

fn brewing(session: &mut Session) {
    let brews = [("betterend:ender_dust", "minecraft:awkward"), ("betterend:murkweed", "minecraft:awkward"), ("minecraft:redstone", "betterend:end_veil"), ("betterend:ender_dust", "minecraft:water")];
    for (reagent, potion) in brews {
        let bottles: Vec<String> = [(0, "potion"), (1, "splash_potion"), (2, "lingering_potion")]
            .iter()
            .map(|(slot, kind)| format!(r#"{{Slot:{slot}b,id:"minecraft:{kind}",count:1,components:{{"minecraft:potion_contents":{{potion:"{potion}"}}}}}}"#))
            .collect();
        run(session, &[&format!(r#"setblock 0 -60 2 brewing_stand{{Fuel:20b,Items:[{},{{Slot:3b,id:"{reagent}",count:1}}]}}"#, bottles.join(","))]);
        step_ticks_at_once(session, 405);
        run(session, &["data get block 0 -60 2", "setblock 0 -60 2 air", "kill @e[type=item]"]);
    }
}

fn tables(session: &mut Session, hand: &Sequence) {
    for table in ["crafting_table", "betterend:helix_tree_crafting_table"] {
        run(session, &["tp @s 0.5 -60 0.5 0 60", &format!("setblock 0 -60 2 {table}")]);
        use_block(session, hand, &format!("opens the {table}"), [0, -60, 2]);
        run(session, &["tp @s 0.5 -60 -20.5 0 60"]);
        session.step_for("stays far away for a while", &[], Duration::from_millis(500));
        run(session, &["setblock 0 -60 2 stone"]);
        session.step_for("sees it close", &[], Duration::from_millis(500));
    }
    run(session, &["tp @s 0.5 -60 0.5 0 60", "clear", "experience add @s 40 levels", "item replace entity @s inventory.0 with diamond_sword", "item replace entity @s inventory.1 with lapis_lazuli 9"]);
    for shelf in ["bookshelf", "betterend:helix_tree_bookshelf", "betterend:helix_tree_chest", "chest"] {
        run(session, &["fill -2 -60 1 2 -59 6 air", &format!("fill -2 -60 5 2 -59 5 {shelf}"), "setblock 0 -60 3 enchanting_table"]);
        use_block(session, hand, &format!("opens a table beside {shelf}"), [0, -60, 3]);
        container_clicks(session, &[click("shifts the sword in", 2, 0, ClickInput::QuickMove, &[], "")]);
        container_clicks(session, &[click("shifts lapis in", 3, 0, ClickInput::QuickMove, &[], "")]);
        close(session, "closes the table");
        run(session, &["clear", "item replace entity @s inventory.0 with diamond_sword", "item replace entity @s inventory.1 with lapis_lazuli 9"]);
    }
    run(session, &["fill -2 -60 1 2 -59 6 air", "clear", "experience set @s 0 levels"]);
}

const CRYSTALITE: [(&str, &str); 4] = [
    ("head", "betterend:crystalite_helmet"),
    ("chest", "betterend:crystalite_chestplate"),
    ("legs", "betterend:crystalite_leggings"),
    ("feet", "betterend:crystalite_boots"),
];

fn gear(session: &mut Session) {
    let hand = begin(session);
    armour(session);
    pushing(session);
    resonance(session, &hand);
    staring(session);
    run(session, &["kill @e[type=!player]", "tp @s 0.5 -60 0.5 0 60"]);
    hold(session, "betterend:guidebook");
    session.answered("reads the guidebook", &[hand.use_item(MAIN_HAND, [0.0, 60.0])]);
    run(session, &["data get entity @s SelectedItem"]);
    trading(session);
    waking(session);
}

fn armour(session: &mut Session) {
    let given = |who: &str| {
        ["haste", "speed", "regeneration"].map(|effect| format!("execute if entity {who}[nbt={{active_effects:[{{id:\"minecraft:{effect}\",ambient:1b,show_particles:0b}}]}}]"))
    };
    let looks = |session: &mut Session, who: &str| {
        for look in given(who) {
            run(session, &[&look]);
        }
    };
    // Haste is renewed on every tick, and every time told to the player: nothing can wait for an answer until it stops.
    run(session, &["scoreboard objectives add worn dummy"]);
    let mut worn: Vec<(&str, &str)> = Vec::new();
    for piece in CRYSTALITE.into_iter().chain([("chest", "betterend:elytra_crystalite")]) {
        worn.push(piece);
        unseen(session, |session| {
            let dress: Vec<Vec<u8>> = worn.iter().map(|(slot, piece)| play::chat_command(&format!("item replace entity @s armor.{slot} with {piece}"))).collect();
            session.step_for("wears it for a while", &dress, TRAVEL);
            let mut undress: Vec<Vec<u8>> = given("@s")
                .iter()
                .zip(["haste", "speed", "regeneration"])
                .map(|(look, effect)| play::chat_command(&format!("execute store success score {effect} worn run {look}")))
                .collect();
            undress.push(play::chat_command("clear"));
            undress.push(play::chat_command("effect clear @s"));
            session.step_for("takes it off", &undress, Duration::from_secs(1));
        });
        run(session, &["scoreboard players get haste worn", "scoreboard players get speed worn", "scoreboard players get regeneration worn"]);
    }
    run(session, &["effect give @s blindness 5", "effect clear @s", "attribute @s betterend:generic.blindness_resistance base set 1", "effect give @s blindness 5", "effect give @s darkness 5", "effect clear @s", "attribute @s betterend:generic.blindness_resistance base set 0"]);
    run(session, &["summon husk 4.5 -60 6.5 {UUID:[I;9,7,8,1],NoAI:1b,Silent:1b,Tags:[\"one\"]}", "effect give @e[tag=one] blindness 5", "attribute @e[tag=one,limit=1] betterend:generic.blindness_resistance base set 1", "effect clear @e[tag=one]", "effect give @e[tag=one] blindness 5"]);
    for (slot, piece) in CRYSTALITE {
        run(session, &[&format!("item replace entity @e[tag=one] armor.{slot} with {piece}")]);
        step_ticks_at_once(session, 70);
        looks(session, "@e[tag=one]");
        run(session, &["data get entity @e[tag=one,limit=1] active_effects[{id:\"minecraft:haste\"}].duration"]);
    }
    run(session, &["item replace entity @e[tag=one] armor.chest with betterend:elytra_crystalite"]);
    step_ticks_at_once(session, 170);
    looks(session, "@e[tag=one]");
    run(session, &["data get entity @e[tag=one,limit=1] active_effects[{id:\"minecraft:regeneration\"}].duration", "kill @e[tag=one]"]);
    step_ticks_at_once(session, 25);
    run(session, &["kill @e[type=!player]"]);
    for wings in ["elytra", "betterend:elytra_armored", "betterend:elytra_crystalite"] {
        run(session, &[&format!(r#"summon husk 4.5 -30 6.5 {{UUID:[I;9,7,8,2],Silent:1b,FallFlying:1b,Motion:[0.6,0.0,0.4],Rotation:[-60f,10f],equipment:{{chest:{{id:"{wings}",count:1}}}},Tags:["one"]}}"#)]);
        step_ticks_at_once(session, 12);
        run(session, &["data get entity @e[tag=one,limit=1] Pos", "data get entity @e[tag=one,limit=1] Motion", "kill @e[type=!player]"]);
        step_ticks_at_once(session, 25);
        run(session, &["kill @e[type=!player]"]);
    }
}

fn pushing(session: &mut Session) {
    let victim = r#"summon pig 0.5 -60 4.5 {UUID:[I;9,7,8,3],Silent:1b,NoAI:0b,Tags:["struck"]}"#;
    for weapon in ["air", "betterend:iron_hammer", "betterend:aeternium_hammer", "stick[attribute_modifiers=[{type:\"minecraft:attack_knockback\",id:\"a:a\",amount:1.5,operation:\"add_value\",slot:\"offhand\"}]]"] {
        hold(session, weapon);
        run(session, &[victim, "damage @e[tag=struck,limit=1] 1 minecraft:player_attack by @s", "data get entity @e[tag=struck,limit=1] Motion", "kill @e[tag=struck]"]);
        step_ticks_at_once(session, 25);
        run(session, &["kill @e[type=!player]"]);
    }
    run(session, &[
        victim,
        r#"summon husk 2.5 -60 6.5 {UUID:[I;9,7,8,4],Silent:1b,NoAI:1b,equipment:{mainhand:{id:"betterend:diamond_hammer",count:1}},Tags:["foe"]}"#,
        "damage @e[tag=struck,limit=1] 1 minecraft:mob_attack by @e[tag=foe,limit=1]",
        "data get entity @e[tag=struck,limit=1] Motion",
        "damage @s 1 minecraft:mob_attack by @e[tag=foe,limit=1]",
        "kill @e[type=!player]",
    ]);
    step_ticks_at_once(session, 25);
    run(session, &["kill @e[type=!player]", "tp @s 0.5 -60 0.5 0 60", "effect give @s instant_health"]);
}

fn resonance(session: &mut Session, hand: &Sequence) {
    run(session, &["effect give @s haste infinite 255 true"]);
    let stats: &[&str] = &["data get entity @s SelectedItem", "scoreboard players get @s mined"];
    run(session, &["scoreboard objectives add mined minecraft.mined:minecraft.stone"]);
    for (level, pitch, target) in [(1, 0.0, [0, -59, 3]), (1, 90.0, [0, -61, 2]), (2, 0.0, [0, -58, 3])] {
        for sneaking in [false, true] {
            run(session, &[
                "tp @s 0.5 -60 0.5 0 0",
                "fill -4 -60 3 4 -55 8 stone",
                "fill -1 -60 4 1 -59 4 oak_log",
                "setblock 1 -58 4 bedrock",
                r#"setblock -1 -58 4 chest{Items:[{Slot:0b,id:"minecraft:apple",count:3}]}"#,
                "setblock 0 -57 5 diamond_ore",
                "fill -4 -61 0 4 -61 3 dirt",
            ]);
            hold(session, &format!("betterend:diamond_hammer[enchantments={{\"betterend:resonance\":{level}}}]"));
            session.answered("looks at the wall", &turn([0.0, pitch], true));
            session.answered("sneaks or not", &[play::player_input(sneaking)]);
            run(session, &["tick freeze"]);
            session.answered("strikes", &[hand.start(target)]);
            session.answered("stands", &[play::player_input(false)]);
            run(session, stats);
            run(session, &["execute as @e[type=item] run data get entity @s Item.id", "kill @e[type=item]", "kill @e[type=experience_orb]"]);
        }
    }
    run(session, &["gamemode creative", "fill -4 -60 3 4 -55 8 stone"]);
    session.answered("strikes as a creator", &[hand.start([0, -59, 3])]);
    run(session, stats);
    run(session, &["gamemode survival", "fill -4 -60 3 4 -55 8 air", "fill -4 -61 1 4 -61 8 grass_block", "fill -4 -63 1 4 -62 8 dirt", "clear", "effect clear @s", "kill @e[type=item]"]);
}

fn staring(session: &mut Session) {
    let enderman = r#"summon enderman 0.5 -60 8.5 {UUID:[I;9,7,8,5],Silent:1b,Rotation:[180f,0f],Tags:["stared"]}"#;
    for veil in ["effect clear @s", "effect give @s betterend:end_veil infinite 0 true", "item replace entity @s armor.head with iron_helmet[enchantments={\"betterend:end_veil\":1}]"] {
        run(session, &["effect clear @s", "tp @s 0.5 -60 0.5 0 -10", veil, enderman]);
        step_ticks_at_once(session, 12);
        run(session, &["execute as @e[tag=stared] on target run data get entity @s Health", "kill @e[type=!player]"]);
        step_ticks_at_once(session, 25);
        run(session, &["kill @e[type=!player]"]);
    }
    run(session, &["clear", "effect clear @s"]);
}

/// What an End trader of every level offers, and a villager who takes the job up.
fn trading(session: &mut Session) {
    let villager = registry("minecraft:entity_type").and_then(|types| types.id_of("minecraft:villager")).expect("vanilla has villagers") as i32;
    run(session, &["clear", "tp @s 0.5 -60 0.5 0 0"]);
    for (level, kind) in [(1, "minecraft:plains"), (2, "betterend:end"), (3, "minecraft:snow"), (4, "minecraft:plains"), (5, "minecraft:plains")] {
        run(session, &["tick freeze", &format!(r#"summon villager 0.5 -60 2.5 {{UUID:[I;9,7,8,6],NoAI:1b,Silent:1b,Rotation:[180f,0f],Tags:["trader"],VillagerData:{{type:"{kind}",profession:"betterend:end_trader",level:{level}}}}}"#)]);
        let id = session.transcript.spawned.iter().rev().find(|(_, kind)| *kind == villager).map(|(id, _)| *id).expect("a trader was summoned");
        session.answered("asks what it has", &[play::interact(&InteractRequest { entity: id, hand: MAIN_HAND, location: [0.0, 1.0, 0.0], secondary: false })]);
        close(session, "thinks about it");
        run(session, &["data get entity @e[tag=trader,limit=1] Offers", "data get entity @e[tag=trader,limit=1] VillagerData", "kill @e[tag=trader]"]);
        step_ticks_at_once(session, 25);
        run(session, &["kill @e[type=!player]"]);
    }
    run(session, &["time set 3000", "fill -2 -60 4 2 -58 8 glass hollow", "setblock 0 -60 7 betterend:end_stone_smelter", r#"summon villager 0.5 -60 5.5 {UUID:[I;9,7,8,7],Silent:1b,Tags:["trader"]}"#]);
    unseen(session, |session| step_ticks_at_once(session, 400));
    run(session, &["data get entity @e[tag=trader,limit=1] VillagerData", "kill @e[tag=trader]"]);
    unseen(session, |session| step_ticks_at_once(session, 25));
    run(session, &["fill -2 -60 4 2 -58 8 air", "kill @e[type=!player]"]);
}

/// Where a player wakes by an obelisk is chance: freezing seeds it anew on both servers.
fn waking(session: &mut Session) {
    run(session, &[
        "gamerule immediate_respawn false",
        "setblock 10 -60 10 betterend:respawn_obelisk[shape=bottom]",
        "setblock 10 -59 10 betterend:respawn_obelisk[shape=middle]",
        "setblock 10 -58 10 betterend:respawn_obelisk[shape=top]",
    ]);
    for (spot, walls) in [("10 -60 10", ""), ("10 -59 10", "fill 11 -60 10 11 -59 10 stone"), ("10 -58 10", "fill 9 -60 9 9 -59 11 stone"), ("10 -58 10", "fill 10 -60 9 10 -59 9 stone"), ("10 -58 10", "fill 10 -60 11 10 -59 11 stone")] {
        run(session, &[&format!("spawnpoint @s {spot} 35 0")]);
        if !walls.is_empty() {
            run(session, &[walls]);
        }
        run(session, &["kill @s", "tick freeze"]);
        // Entities show up when the teleport is confirmed, if the chunks have come by then.
        session.defer_teleports();
        session.step_for("wakes", &[play::client_command(PERFORM_RESPAWN)], Duration::from_secs(2));
        session.confirm_teleport();
        session.answered("has arrived", &[]);
        session.transcript.confirm_teleports = true;
        run(session, &["data get entity @s Pos", "data get entity @s Rotation"]);
    }
}
