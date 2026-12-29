//! Better End against the modpack's Fabric server (see `fabric.rs`).
//!
//! `betterend-placing`, with `-2` and `-3`: every block item of the mod and its libraries placed on the ground, against a
//! wall, under a ceiling and in water, with what its neighbours make of it. A third of the items each, nine at a time.
//!
//! `betterend-blocks`: the blocks with code of their own. Pedestals stacked, filled and emptied by hand and by hoppers;
//! flower pots; pallidium grown; silk moth hives shorn; juice from a cluster; the respawn obelisk; chairs, stools and
//! taburets, and who sits on them; worn anvils; furnaces;
//! and the plants and ice that do something to who touches them. What works by chance is left out.

use std::net::SocketAddr;

use calcite_data::{Direction, item_interaction};
use calcite_protocol::play::{self, ClickInput};

use super::clicks::{click, container_clicks};
use super::commands::{run, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::stepping;

/// The libraries' commands, not ported: World Weaver's for its story system, which Better End does not use, and BCLib's
/// for its developers.
pub const LIBRARY_COMMANDS: [&str; 2] = ["wover", "bclib"];
pub const PLACING_GROUP: &str = "betterend-placing";
pub const PLACING_2_GROUP: &str = "betterend-placing-2";
pub const PLACING_3_GROUP: &str = "betterend-placing-3";
pub const BLOCKS_GROUP: &str = "betterend-blocks";

const NAMESPACES: [&str; 3] = ["betterend:", "bclib:", "wover:"];
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const SIDE: [f32; 3] = [0.5, 0.5, 0.0];
const UNDER: [f32; 3] = [0.5, 0.0, 0.5];

pub fn compare_placing(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), PLACING_GROUP, &[(OPERATOR, |session| placing(session, 0))])
}

pub fn compare_placing_2(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), PLACING_2_GROUP, &[(OPERATOR, |session| placing(session, 1))])
}

pub fn compare_placing_3(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), PLACING_3_GROUP, &[(OPERATOR, |session| placing(session, 2))])
}

pub fn compare_blocks(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), BLOCKS_GROUP, &[(OPERATOR, blocks)])
}

/// The names of the mods' items that place a block.
fn block_items() -> Vec<&'static str> {
    let items = calcite_data::registry("minecraft:item").expect("there are items").entries;
    (0..items.len())
        .filter(|item| item_interaction(*item as u32).block >= 0)
        .map(|item| items[item])
        .filter(|name| NAMESPACES.iter().any(|namespace| name.starts_with(namespace)))
        .collect()
}

fn hold(session: &mut Session, item: &str) {
    run(session, &[&format!("item replace entity @s weapon.mainhand with {item}")]);
}

const PLACING_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule block_drops false",
    "tp @s 0.5 -60 0.5 0 60",
    "gamemode creative",
    "attribute @s block_interaction_range base set 64",
    "clear",
    "tick freeze",
    "gamerule log_admin_commands false",
];
/// The items of a round, one in each hotbar slot, each with a stage of its own.
const ROUND: usize = 9;
const SHARDS: usize = 3;
/// The stages' columns, and the distance between two of them.
const COLUMNS: i32 = 5;
const STAGE_WIDTH: i32 = 8;
const STAGE_DEPTH: i32 = 7;

/// Where a stage's own `[0, 0]` is: two rows in front of and behind the player.
fn stage(slot: usize) -> [i32; 2] {
    let slot = slot as i32;
    [(slot % COLUMNS - COLUMNS / 2) * STAGE_WIDTH, -(slot / COLUMNS) * STAGE_DEPTH]
}

/// End stone to place on, a wall to the north of the third spot and a ceiling over the second, with moss that more
/// plants live on under the fourth and water in the last.
fn build([x, z]: [i32; 2]) -> [String; 6] {
    [
        format!("fill {} -60 {} {} -56 {} air", x - 3, z + 1, x + 4, z + 5),
        format!("fill {} -61 {} {} -61 {} end_stone", x - 3, z + 1, x + 4, z + 5),
        format!("setblock {x} -58 {} end_stone", z + 2),
        format!("setblock {} -60 {} end_stone", x + 2, z + 3),
        format!("setblock {} -61 {} betterend:end_moss", x - 2, z + 2),
        format!("setblock {} -61 {} water", x + 4, z + 3),
    ]
}

/// What a block does when its support or its neighbour goes.
fn take_away([x, z]: [i32; 2]) -> [String; 4] {
    [
        format!("setblock {} -61 {} air", x + 1, z + 2),
        format!("setblock {x} -58 {} air", z + 2),
        format!("setblock {} -60 {} stone", x + 2, z + 3),
        format!("setblock {} -61 {} stone", x - 2, z + 2),
    ]
}

fn at_once(session: &mut Session, label: &str, commands: impl Iterator<Item = String>) {
    let packets: Vec<Vec<u8>> = commands.map(|command| play::chat_command(&command)).collect();
    session.burst(label, &packets);
}

fn placing(session: &mut Session, shard: usize) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, PLACING_FIELD);
    session.transcript.hide_system_chat = true;
    session.transcript.mask_plant_ages = true;
    let items = block_items();
    for round in items.chunks(ROUND).skip(shard).step_by(SHARDS) {
        let names = round.join(", ");
        session.transcript.burst_outcomes = true;
        at_once(session, &format!("stages for {names}"), (0..round.len()).flat_map(|slot| build(stage(slot))));
        session.transcript.burst_outcomes = false;
        // One command, so that no tick ends between two items and splits the advancements they give.
        let pools: Vec<String> = round.iter().map(|item| format!("{{rolls:1,entries:[{{type:item,name:\"{item}\"}}]}}")).collect();
        at_once(session, "holds them", std::iter::once(format!("loot replace entity @s hotbar.0 {ROUND} loot {{pools:[{}]}}", pools.join(","))));
        let mut clicks = Vec::new();
        for slot in 0..round.len() {
            let [x, z] = stage(slot);
            clicks.push(play::set_carried_item(slot as i16));
            // On the ground, under a ceiling, on a wall, on moss and on the bottom of water.
            for (pos, face, cursor) in [
                ([x + 1, -61, z + 2], Direction::Up, TOP),
                ([x, -58, z + 2], Direction::Down, UNDER),
                ([x + 2, -60, z + 3], Direction::North, SIDE),
                ([x - 2, -61, z + 2], Direction::Up, TOP),
                ([x + 4, -62, z + 3], Direction::Up, TOP),
            ] {
                clicks.push(hand.click(MAIN_HAND, pos, face, cursor));
            }
        }
        stepping::burst_after_sync(session, &format!("places {names}"), &clicks);
        step_ticks_at_once(session, 2);
        let taken: Vec<Vec<u8>> = (0..round.len()).flat_map(|slot| take_away(stage(slot))).map(|command| play::chat_command(&command)).collect();
        stepping::burst_after_sync(session, &format!("takes the supports of {names}"), &taken);
        step_ticks_at_once(session, 2);
        // An anvil still falling lands on its own clock, and could leave an item in reach.
        run(session, &["kill @e[type=!player]"]);
    }
    session.transcript.hide_system_chat = false;
}

const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "tp @s 0.5 -60 0.5 0 60",
    "gamemode survival",
    "clear",
    "effect give @s haste infinite 255 true",
    "tick freeze",
];
const CLEAR: &[&str] = &["fill -4 -60 1 4 -57 6 air", "fill -4 -61 1 4 -61 6 end_stone", "kill @e[type=item]", "clear"];
const EMPTY: &str = "air";
const EDGE: [f32; 3] = [0.5, 0.9, 0.5];

fn blocks(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, FIELD);
    pedestals(session, &hand);
    pots(session, &hand);
    clicks(session, &hand);
    chairs(session, &hand);
    anvils(session, &hand);
    furnaces(session, &hand);
    touching(session);
    run(session, CLEAR);
    run(session, &["effect clear @s"]);
    hives(session, &hand);
}

fn use_block(session: &mut Session, hand: &Sequence, label: &str, pos: [i32; 3]) {
    session.answered(label, &[hand.click(MAIN_HAND, pos, Direction::North, EDGE)]);
}

fn pedestals(session: &mut Session, hand: &Sequence) {
    const PEDESTAL: [i32; 3] = [0, -60, 2];
    const DATA: &[&str] = &["data get block 0 -60 2", "data get entity @s SelectedItem", "execute if block 0 -60 2 betterend:flavolite_pedestal[has_item=true]"];
    run(session, CLEAR);
    for pedestal in ["betterend:andesite_pedestal", "betterend:infusion_pedestal", "betterend:eternal_pedestal"] {
        run(session, &[&format!("setblock 0 -60 2 {pedestal}"), "data get block 0 -60 2"]);
        hold(session, EMPTY);
        use_block(session, hand, &format!("finds nothing on {pedestal}"), PEDESTAL);
        hold(session, "apple 3");
        use_block(session, hand, &format!("lays an apple on {pedestal}"), PEDESTAL);
        run(session, DATA);
        use_block(session, hand, &format!("takes it off {pedestal}"), PEDESTAL);
        run(session, DATA);
        // The eternal crystal wakes the eternal pedestal, whose ritual is still to be ported.
        hold(session, if pedestal == "betterend:eternal_pedestal" { "glowstone" } else { "betterend:eternal_crystal" });
        use_block(session, hand, &format!("lights {pedestal}"), PEDESTAL);
        run(session, &["data get block 0 -60 2", "setblock 0 -60 2 air", "kill @e[type=item]"]);
    }
    let stone = "betterend:flavolite_pedestal";
    run(session, &["clear", &format!("setblock 0 -60 2 {stone}"), &format!("item replace block 0 -60 2 container.0 with stick 5")]);
    run(session, DATA);
    run(session, &[&format!("setblock 0 -59 2 {stone}")]);
    run(session, DATA);
    run(session, &["execute if entity @e[type=item]", &format!("setblock 0 -58 2 {stone}"), "setblock 0 -57 2 end_stone", "setblock 0 -57 2 air"]);
    session.answered("mines the middle pedestal", &[hand.start([0, -59, 2])]);
    run(session, &["kill @e[type=item]"]);
    run(session, &[
        "fill 0 -60 2 0 -57 2 air",
        &format!("setblock 2 -60 4 {stone}"),
        "setblock 3 -60 4 comparator[facing=west]",
        r#"setblock 2 -59 4 hopper{Items:[{Slot:0b,id:"minecraft:stick",count:3}]}"#,
    ]);
    step_ticks_at_once(session, 20);
    run(session, &["data get block 2 -60 4", "data get block 2 -59 4 Items", "data get block 3 -60 4", "setblock 2 -61 4 hopper"]);
    step_ticks_at_once(session, 30);
    run(session, &["data get block 2 -60 4", "data get block 2 -59 4 Items", "data get block 2 -61 4 Items"]);
    session.answered("mines a pedestal with an item", &[hand.start([2, -60, 4])]);
    run(session, &["execute as @e[type=item] run data get entity @s Item"]);
}

fn pots(session: &mut Session, hand: &Sequence) {
    const POT: [i32; 3] = [0, -60, 2];
    run(session, CLEAR);
    run(session, &["setblock 0 -60 2 betterend:end_stone_flower_pot", "data get block 0 -60 2"]);
    for (label, item) in [
        ("does nothing with an empty hand", EMPTY),
        ("won't take a stick", "stick"),
        ("won't take stone", "stone"),
        ("takes end stone dust", "betterend:endstone_dust 2"),
        ("takes dirt", "dirt 2"),
        ("takes end moss", "betterend:end_moss 2"),
        ("won't take stone on soil", "stone"),
        ("takes an allium", "allium 2"),
        ("takes a creeping moss", "betterend:creeping_moss 2"),
        ("takes a blue vine seed", "betterend:blue_vine_seed 2"),
        ("gives the plant back", EMPTY),
        ("gives the soil back", EMPTY),
        ("has nothing left", EMPTY),
    ] {
        hold(session, item);
        use_block(session, hand, &format!("the pot {label}"), POT);
        run(session, &["data get block 0 -60 2", "data get entity @s Inventory"]);
    }
    run(session, &["clear", r#"setblock 1 -60 2 betterend:end_stone_flower_pot{plant:"betterend:blue_vine_seed",soil:"betterend:end_moss"}"#]);
    run(session, &["execute if block 1 -60 2 betterend:end_stone_flower_pot[pot_light=0]"]);
    session.answered("mines a pot with a plant", &[hand.start([1, -60, 2])]);
    run(session, &["execute as @e[type=item] run data get entity @s Item"]);
}

fn clicks(session: &mut Session, hand: &Sequence) {
    run(session, CLEAR);
    run(session, &[
        "setblock 0 -60 2 betterend:pallidium_tiny",
        "setblock 2 -60 2 betterend:umbrella_tree_cluster[natural=true]",
        "setblock -1 -60 2 betterend:respawn_obelisk[shape=bottom]",
        "setblock -1 -59 2 betterend:respawn_obelisk[shape=middle]",
        "setblock -1 -58 2 betterend:respawn_obelisk[shape=top]",
    ]);
    hold(session, "bone_meal 5");
    for _ in 0..4 {
        use_block(session, hand, "thickens pallidium", [0, -60, 2]);
    }
    hold(session, "glass_bottle 2");
    use_block(session, hand, "fills a bottle", [2, -60, 2]);
    use_block(session, hand, "tries an empty cluster", [2, -60, 2]);
    run(session, &["data get entity @s Inventory"]);
    hold(session, "betterend:amber_gem 5");
    use_block(session, hand, "has too few gems", [-1, -60, 2]);
    hold(session, "betterend:amber_gem 8");
    use_block(session, hand, "sets the spawn point", [-1, -60, 2]);
    run(session, &["data get entity @s respawn", "data get entity @s SelectedItem"]);
    session.answered("mines an obelisk", &[hand.start([-1, -59, 2])]);
}

/// Comes last: how much silk falls, and whether a matrix does, is chance, and later entities would be numbered after it.
fn hives(session: &mut Session, hand: &Sequence) {
    run(session, CLEAR);
    run(session, &["gamerule log_admin_commands false", "setblock 1 -60 2 betterend:silk_moth_hive[fullness=3,facing=south]"]);
    hold(session, "stick");
    use_block(session, hand, "pokes a hive", [1, -60, 2]);
    hold(session, "shears");
    // It falls out of the player's reach.
    let before = session.transcript.packets.len();
    use_block(session, hand, "shears a hive", [1, -60, 2]);
    run(session, &["kill @e[type=item]"]);
    session.transcript.packets.truncate(before);
    run(session, &["data get entity @s SelectedItem", "execute if block 1 -60 2 betterend:silk_moth_hive[fullness=0]"]);
    use_block(session, hand, "shears it again", [1, -60, 2]);
}

fn chairs(session: &mut Session, hand: &Sequence) {
    run(session, CLEAR);
    for (item, x) in [("dragon_tree_chair", -2), ("dragon_tree_bar_stool", 0), ("dragon_tree_taburet", 2)] {
        hold(session, &format!("betterend:{item}"));
        session.answered(&format!("places a {item}"), &[hand.click(MAIN_HAND, [x, -61, 2], Direction::Up, TOP)]);
        run(session, &["data get entity @e[type=bclib:chair,limit=1,sort=nearest] Pos", "data get entity @e[type=bclib:chair,limit=1,sort=nearest] Rotation"]);
        hold(session, "stick");
        let spot = if x == -2 { [x, -59, 2] } else { [x, -60, 2] };
        use_block(session, hand, &format!("sits on the {item}"), spot);
        run(session, &["execute on vehicle run data get entity @s NoGravity", "execute on vehicle run data get entity @s Silent", "data get entity @s Pos"]);
        use_block(session, hand, "is sitting already", spot);
        session.answered("gets up", &[play::player_input(true)]);
        session.answered("stands", &[play::player_input(false)]);
        run(session, &["data get entity @s Pos", "tp @s 0.5 -60 0.5 0 60"]);
        let seat = session.transcript.spawned.last().map(|(id, _)| *id).expect("the chair has a seat");
        for secondary in [true, false] {
            let request = play::InteractRequest { entity: seat, hand: 0, location: [0.0, 0.3, 0.0], secondary };
            session.answered(&format!("uses the seat, sneaking: {secondary}"), &[play::interact(&request)]);
        }
        run(session, &["execute on vehicle run data get entity @s Pos", &format!("setblock {x} -60 2 air"), "execute if entity @e[type=bclib:chair]", "data get entity @s Pos"]);
        run(session, &["tp @s 0.5 -60 0.5 0 60", "clear"]);
    }
    run(session, &["setblock 0 -60 4 betterend:dragon_tree_taburet", "summon cod 0.5 -60 4.5 {NoAI:1b,Tags:[\"guest\"]}"]);
    step_ticks_at_once(session, 3);
    run(session, &["execute as @e[type=bclib:chair] on passengers run data get entity @s id", "kill @e[tag=guest]", "summon pig 0.5 -60 4.5 {NoAI:1b,Tags:[\"guest\"]}"]);
    step_ticks_at_once(session, 3);
    run(session, &["execute as @e[type=bclib:chair] on passengers run data get entity @s Pos"]);
    hold(session, EMPTY);
    use_block(session, hand, "finds the taburet taken", [0, -60, 4]);
    run(session, &["damage @e[type=bclib:chair,limit=1] 5", "setblock 0 -60 4 air"]);
    step_ticks_at_once(session, 2);
    run(session, &["execute if entity @e[type=bclib:chair]", "kill @e[tag=guest]"]);
}

fn anvils(session: &mut Session, hand: &Sequence) {
    run(session, CLEAR);
    for (item, x) in [
        ("betterend:thallasium_anvil", -2),
        ("betterend:thallasium_anvil[bclib:anvil_entity_data={destruction:1,durability:3}]", -1),
        ("betterend:aeternium_anvil[bclib:anvil_entity_data={destruction:7}]", 0),
        ("betterend:terminite_anvil[bclib:anvil_entity_data={destruction:9,durability:99}]", 1),
    ] {
        hold(session, item);
        session.answered(&format!("places {item}"), &[hand.click(MAIN_HAND, [x, -61, 2], Direction::Up, TOP)]);
    }
    hold(session, "netherite_pickaxe");
    for x in -2..2 {
        session.answered("mines the anvil", &[hand.start([x, -60, 2])]);
    }
    run(session, &["execute as @e[type=item] run data get entity @s Item", "kill @e[type=item]", "setblock 0 -60 2 betterend:thallasium_anvil"]);
    hold(session, EMPTY);
    session.answered("mines an anvil by hand", &[hand.start([0, -60, 2])]);
    run(session, &["execute as @e[type=item] run data get entity @s Item"]);
}

fn furnaces(session: &mut Session, hand: &Sequence) {
    run(session, CLEAR);
    run(session, &["setblock 0 -60 2 betterend:end_stone_furnace", "item replace entity @s inventory.0 with raw_iron 2", "item replace entity @s inventory.1 with coal"]);
    use_block(session, hand, "opens a furnace", [0, -60, 2]);
    container_clicks(session, &[click("puts iron in", 3, 0, ClickInput::QuickMove, &[], "")]);
    container_clicks(session, &[click("puts coal in", 4, 0, ClickInput::QuickMove, &[], "")]);
    step_ticks_at_once(session, 210);
    let container = session.transcript.container;
    session.answered("closes the furnace", &[play::container_close(container)]);
    run(session, &["data get block 0 -60 2"]);
    session.answered("mines the furnace", &[hand.start([0, -60, 2])]);
    run(session, &["execute as @e[type=item] run data get entity @s Item"]);
}

fn touching(session: &mut Session) {
    run(session, CLEAR);
    run(session, &["gamerule mob_drops false", "effect clear @s"]);
    for block in ["betterend:murkweed", "betterend:needlegrass", "betterend:neon_cactus"] {
        run(session, &[
            "setblock 2 -61 4 betterend:shadow_grass",
            &format!("setblock 2 -60 4 {block}"),
            "summon pig 2.5 -60 4.5 {NoAI:1b,Tags:[\"touch\"]}",
        ]);
        step_ticks_at_once(session, 5);
        run(session, &["data get entity @e[tag=touch,limit=1] Health", "data get entity @e[tag=touch,limit=1] active_effects", "kill @e[tag=touch]", "setblock 2 -60 4 air"]);
        step_ticks_at_once(session, 25);
    }
}
