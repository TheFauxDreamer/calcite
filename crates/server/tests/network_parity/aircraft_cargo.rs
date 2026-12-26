//! The inventory screen, hoppers, crafting, the advancement, and the mod's settings.

use std::net::SocketAddr;

use calcite_protocol::play::{self, ClickInput, ContainerClick};

use super::aircraft::{CONFIG, END, KINDS, SETTLE, STATE, command, look, pilot_input, start, summon};
use super::boats::use_on;
use super::commands::{run, step_ticks_at_once};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::{Script, compare_scattered_scenarios};
use super::sight::punch;
use super::waits::STEP;

pub const MENU_GROUP: &str = "aircraft-menu";
pub const RECIPES_GROUP: &str = "aircraft-recipes";
pub const CONFIG_GROUP: &str = "aircraft-config";
pub const CLOSED_GROUP: &str = "aircraft-closed";
pub const CONFIG_FILES: &[(&str, &str)] = &[(
    CONFIG,
    r##"{"version": 1, "requireShiftForRepair": true, "repairSpeed": 0.2, "dropInventory": false, "dropUpgrades": true, "regenerateHealthEveryNTicks": 1, "acceptVanillaFuel": false,
        "fuelList": {"#minecraft:logs": 50, "minecraft:stick": 5000}, "damagePerHealthPoint": 10, "collisionDamageMultiplier": 1.0, "crashDamage": 100.0, "preventKillThroughCrash": false,
        "enableCrashFire": true, "enableCrashBlockDestruction": true, "crashExplosionRadius": 3.0, "burnFuelInCreative": true, "canEnter": {"minecraft:cow": false, "#minecraft:raiders": false}}"##,
)];
pub const CLOSED_FILES: &[(&str, &str)] = &[(
    CONFIG,
    r#"{"version": 1, "validDimensions": {"minecraft:overworld": false}, "dropAircraft": false, "dropInventory": false, "defaultCanEnter": false, "canEnter": {"minecraft:cow": true, "nonsense nonsense": true}, "enableCrashExplosion": false, "collisionDamage": false}"#,
)];

const INVENTORY: i32 = 1;
const CLEAR: &str = "kill @e[type=!player]";
const HOME: &str = "tp @s 0.5 -60 0.5 270 0";
/// How many slots each aircraft has, in the order of `KINDS`.
const SIZES: [i16; 7] = [23, 87, 79, 24, 22, 9, 24];
const PLAYER_SLOTS: i16 = 36;
const HOTBAR: [&str; 9] = [
    "coal 20",
    "immersive_aircraft:rotary_cannon 2",
    "immersive_aircraft:sturdy_pipes 2",
    "white_banner 3",
    "red_dye 4",
    "firework_rocket 5",
    "lava_bucket",
    "stone 64",
    "immersive_aircraft:telescope",
];
const PACK: [&str; 6] = ["coal 64", "stone 30", "immersive_aircraft:heavy_crossbow", "immersive_aircraft:hull_reinforcement", "iron_sword[damage=3]", "ender_pearl 16"];

fn fill_player(session: &mut Session) {
    run(session, &["clear"]);
    for (slot, item) in HOTBAR.iter().enumerate() {
        let item = if item.contains(' ') { (*item).to_owned() } else { format!("{item} 1") };
        run(session, &[&format!("item replace entity @s hotbar.{slot} with {item}")]);
    }
    for (slot, item) in PACK.iter().enumerate() {
        run(session, &[&format!("item replace entity @s inventory.{} with {item}", slot * 2)]);
    }
}

/// One click, which claims to change nothing: whatever it does change comes back from the server.
fn click(session: &Session, slot: i16, button: i8, input: ClickInput) -> Vec<u8> {
    let (state_id, container) = (session.transcript.state_id, session.transcript.container);
    play::container_click(&ContainerClick { container, state_id, slot, button, input, changed: Vec::new(), carried: None })
}

fn open(session: &mut Session, ship: i32) {
    session.step("sneaks", &[play::player_input(true)], STEP);
    session.step("opens it", &[use_on(ship, true)], SETTLE);
    session.step("stops sneaking", &[play::player_input(false)], STEP);
}

fn looks(session: &mut Session) {
    run(session, &["data get entity @s Inventory"]);
    look(session, &["Inventory"]);
}

fn menus(session: &mut Session, kinds: std::ops::Range<usize>) {
    start(session);
    for (kind, size) in KINDS.into_iter().zip(SIZES).skip(kinds.start).take(kinds.len()) {
        let ship = summon(session, kind, "4.5 -60 0.5", r#",Inventory:[{Slot:8b,id:"minecraft:stone",count:60}]"#);
        fill_player(session);
        open(session, ship);
        for slot in size..size + PLAYER_SLOTS {
            if slot < size + 12 || slot >= size + PLAYER_SLOTS - 9 {
                let packet = click(session, slot, 0, ClickInput::QuickMove);
                session.step(&format!("{kind}: shifts {} in", slot - size), &[packet], STEP);
            }
        }
        looks(session);
        for slot in 0..size.min(14) {
            let packet = click(session, slot, 0, ClickInput::QuickMove);
            session.step(&format!("{kind}: shifts {slot} out"), &[packet], STEP);
        }
        looks(session);
        fill_player(session);
        // Every number key on every kind of slot.
        for slot in 0..size.min(14) {
            let keys: Vec<Vec<u8>> = (0..9).map(|key| click(session, slot, key, ClickInput::Swap)).collect();
            session.step(&format!("{kind}: number keys on {slot}"), &keys, STEP);
        }
        looks(session);
        for (label, slot, button, input) in [
            ("picks up stone", size + 34, 0, ClickInput::Pickup),
            ("puts one down in the first slot", 0, 1, ClickInput::Pickup),
            ("puts one down in the last slot", size - 1, 1, ClickInput::Pickup),
            ("starts a drag", -999, 0, ClickInput::QuickCraft),
            ("drags over the last slot", size - 1, 1, ClickInput::QuickCraft),
            ("drags over the first slot", 0, 1, ClickInput::QuickCraft),
            ("ends the drag", -999, 2, ClickInput::QuickCraft),
            ("gathers", size - 1, 0, ClickInput::PickupAll),
            ("throws one from the last slot", size - 1, 0, ClickInput::Throw),
            ("puts it back", size + 34, 0, ClickInput::Pickup),
            ("a slot that is not there", size + PLAYER_SLOTS, 0, ClickInput::Pickup),
        ] {
            let packet = click(session, slot, button, input);
            session.step(&format!("{kind}: {label}"), &[packet], STEP);
        }
        looks(session);
        // It closes when the aircraft goes away or gets too far off.
        if kind == "airship" {
            run(session, &["tp @e[tag=ship] 24.5 -60 0.5"]);
        } else {
            run(session, &["kill @e[tag=ship]"]);
        }
        session.step("the menu closes", &[], SETTLE);
        run(session, &["kill @e[type=!player]"]);
    }
    run(session, END);
}

fn first_menus(session: &mut Session) {
    menus(session, 0..4);
}

fn last_menus(session: &mut Session) {
    menus(session, 4..7);
}

/// The menu from the pilot's seat, and for a spectator.
fn aboard(session: &mut Session) {
    start(session);
    fill_player(session);
    let ship = summon(session, "quadrocopter", "4.5 -60 0.5", r#",Inventory:[{Slot:3b,id:"minecraft:coal",count:2}]"#);
    session.transcript.flown.push(ship);
    session.step("opens nothing from the ground", &[command(INVENTORY, [0.0; 3])], STEP);
    session.step("gets aboard", &[use_on(ship, false)], SETTLE);
    session.step("opens the inventory aboard", &[command(INVENTORY, [0.0; 3])], SETTLE);
    let packet = click(session, 3, 0, ClickInput::QuickMove);
    session.step("shifts the coal out", &[packet], STEP);
    let packet = click(session, 9 + 27, 0, ClickInput::QuickMove);
    session.step("shifts coal into the boiler", &[packet], SETTLE);
    look(session, &["Inventory", "Fuel0"]);
    session.step("closes it", &[play::container_close(session.transcript.container)], STEP);
    run(session, &["ride @s dismount", HOME, "gamemode spectator"]);
    session.step("looks in as a spectator", &[use_on(ship, false)], SETTLE);
    run(session, &["gamemode survival", CLEAR, HOME]);
    run(session, END);
}

/// Hoppers under and over a parked aircraft.
fn hoppers(session: &mut Session) {
    start(session);
    for kind in ["airship", "cargo_airship", "warship"] {
        run(session, &["setblock 5 -61 0 hopper", r#"setblock 5 -58 0 hopper{Items:[{Slot:0b,id:"minecraft:coal",count:3},{Slot:1b,id:"minecraft:stone",count:3},{Slot:2b,id:"immersive_aircraft:sturdy_pipes",count:1}]}"#]);
        summon(session, kind, "5.5 -60 0.5", r#",NoGravity:1b,Inventory:[{Slot:0b,id:"immersive_aircraft:sturdy_pipes",count:1},{Slot:6b,id:"minecraft:coal",count:2},{Slot:22b,id:"minecraft:dirt",count:2}]"#);
        for _ in 0..3 {
            step_ticks_at_once(session, 30);
            look(session, &["Inventory"]);
            run(session, &["data get block 5 -61 0 Items", "data get block 5 -58 0 Items"]);
        }
        run(session, &["setblock 5 -61 0 grass_block", "setblock 5 -58 0 air", CLEAR]);
    }
    run(session, END);
}

pub fn compare_menus(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), MENU_GROUP, &[(OPERATOR, first_menus)])
}

pub const MORE_MENUS_GROUP: &str = "aircraft-menus";

pub fn compare_more_menus(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let scenes: &[(&str, Script)] = &[(OPERATOR, last_menus), (OPERATOR, aboard), (OPERATOR, hoppers)];
    compare_scattered_scenarios((fabric, None), (ours, None), MORE_MENUS_GROUP, scenes)
}

// Crafting.

const RECIPES: [(&str, [&str; 9]); 30] = [
    ("airship", ["immersive_aircraft:sail", "immersive_aircraft:sail", "immersive_aircraft:sail", "immersive_aircraft:sail", "immersive_aircraft:sail", "immersive_aircraft:sail", "immersive_aircraft:hull", "immersive_aircraft:hull", "immersive_aircraft:engine"]),
    ("airship_dyed", ["immersive_aircraft:airship", "red_dye", "yellow_dye", "", "", "", "", "", ""]),
    ("bamboo_hopper", ["immersive_aircraft:biplane", "immersive_aircraft:hull", "immersive_aircraft:biplane", "bamboo_block", "immersive_aircraft:engine", "bamboo_block", "bamboo_block", "bamboo_block", "bamboo_block"]),
    ("biplane", ["", "immersive_aircraft:hull", "", "immersive_aircraft:hull", "immersive_aircraft:engine", "immersive_aircraft:propeller", "", "immersive_aircraft:hull", ""]),
    ("boiler", ["copper_ingot", "copper_ingot", "copper_ingot", "copper_ingot", "", "copper_ingot", "copper_ingot", "furnace", "copper_ingot"]),
    ("bomb_bay", ["iron_ingot", "tnt", "iron_ingot", "iron_ingot", "", "iron_ingot", "", "", ""]),
    ("cargo_airship", ["chest", "immersive_aircraft:airship", "chest", "chest", "immersive_aircraft:hull", "chest", "", "", ""]),
    ("cargo_airship_dyed", ["immersive_aircraft:cargo_airship", "red_dye", "yellow_dye", "", "", "", "", "", ""]),
    ("eco_engine", ["slime_ball", "gold_ingot", "slime_ball", "gold_ingot", "immersive_aircraft:engine", "gold_ingot", "brick", "brick", "brick"]),
    ("engine", ["", "cobblestone", "", "piston", "blast_furnace", "piston", "cobblestone", "immersive_aircraft:boiler", "cobblestone"]),
    ("enhanced_propeller", ["copper_ingot", "copper_ingot", "", "", "immersive_aircraft:propeller", "", "", "copper_ingot", "copper_ingot"]),
    ("gyrodyne", ["", "immersive_aircraft:sail", "", "immersive_aircraft:hull", "immersive_aircraft:propeller", "immersive_aircraft:hull", "", "immersive_aircraft:sail", ""]),
    ("gyroscope", ["comparator", "compass", "comparator", "", "", "", "", "", ""]),
    ("gyroscope_dials", ["clock", "clock", "clock", "note_block", "immersive_aircraft:gyroscope", "lever", "", "", ""]),
    ("gyroscope_hud", ["gold_nugget", "glass_pane", "gold_nugget", "gold_ingot", "redstone_lamp", "gold_ingot", "note_block", "immersive_aircraft:gyroscope", "lever"]),
    ("heavy_crossbow", ["crossbow", "tripwire_hook", "", "birch_log", "", "", "", "", ""]),
    ("hull", ["birch_log", "birch_log", "birch_log", "iron_ingot", "iron_ingot", "iron_ingot", "birch_log", "birch_log", "birch_log"]),
    ("hull_reinforcement", ["iron_ingot", "iron_ingot", "iron_ingot", "immersive_aircraft:hull", "immersive_aircraft:hull", "immersive_aircraft:hull", "iron_ingot", "iron_ingot", "iron_ingot"]),
    ("improved_landing_gear", ["", "iron_ingot", "iron_ingot", "coal", "coal", "iron_ingot", "coal", "coal", ""]),
    ("industrial_gears", ["", "iron_ingot", "iron_ingot", "copper_ingot", "lever", "iron_ingot", "copper_ingot", "copper_ingot", ""]),
    ("nether_engine", ["magma_cream", "netherite_ingot", "magma_cream", "blaze_rod", "immersive_aircraft:engine", "blaze_rod", "nether_brick", "nether_brick", "nether_brick"]),
    ("propeller", ["iron_ingot", "iron_ingot", "", "", "iron_ingot", "", "", "iron_ingot", "iron_ingot"]),
    ("quadrocopter", ["immersive_aircraft:propeller", "bamboo", "immersive_aircraft:propeller", "bamboo", "immersive_aircraft:engine", "bamboo", "immersive_aircraft:propeller", "bamboo", "immersive_aircraft:propeller"]),
    ("rotary_cannon", ["", "dispenser", "", "", "immersive_aircraft:industrial_gears", "", "", "copper_ingot", ""]),
    ("sail", ["white_carpet", "white_carpet", "string", "white_carpet", "white_carpet", "string", "white_carpet", "white_carpet", "string"]),
    ("steel_boiler", ["iron_ingot", "iron_ingot", "iron_ingot", "iron_ingot", "immersive_aircraft:boiler", "iron_ingot", "iron_ingot", "blast_furnace", "iron_ingot"]),
    ("sturdy_pipes", ["", "", "copper_ingot", "iron_ingot", "copper_ingot", "iron_ingot", "copper_ingot", "", ""]),
    ("telescope", ["spyglass", "", "", "copper_ingot", "", "", "", "", ""]),
    ("warship", ["immersive_aircraft:sail", "immersive_aircraft:hull", "immersive_aircraft:sail", "immersive_aircraft:engine", "immersive_aircraft:cargo_airship", "immersive_aircraft:engine", "immersive_aircraft:hull", "immersive_aircraft:industrial_gears", "immersive_aircraft:hull"]),
    ("warship_dyed", ["immersive_aircraft:warship", "red_dye", "yellow_dye", "", "", "", "", "", ""]),
];

/// Every recipe in a crafter that hands its result to a barrel.
fn crafting(session: &mut Session) {
    start(session);
    run(session, &["tick unfreeze"]);
    for (recipe, items) in RECIPES {
        let stacks: Vec<String> = items.iter().enumerate().filter(|(_, item)| !item.is_empty()).map(|(slot, item)| format!(r#"{{Slot:{slot}b,id:"{item}",count:1}}"#)).collect();
        run(session, &["setblock 5 -60 0 barrel", &format!("setblock 4 -60 0 crafter[orientation=east_up]{{Items:[{}]}}", stacks.join(",")), "setblock 4 -59 0 redstone_block"]);
        session.step(&format!("crafts {recipe}"), &[], SETTLE);
        run(session, &["data get block 5 -60 0 Items", "data get block 4 -60 0 Items", "fill 4 -60 0 5 -59 0 air", "kill @e[type=item]"]);
        run(session, &[&format!("recipe give @s immersive_aircraft:{recipe}")]);
    }
    run(session, &["recipe take @s *", "advancement grant @s only immersive_aircraft:misc/aircraftery", "advancement revoke @s everything"]);
    for item in ["hull", "engine", "biplane", "sail"] {
        run(session, &[&format!("give @s immersive_aircraft:{item}"), "clear"]);
    }
    run(session, &["advancement revoke @s everything", "recipe take @s *"]);
    // Tooltips and rarities come from the items' own components.
    for tag in ["aircraft", "weapons", "upgrades"] {
        run(session, &[&format!("execute if items entity @s container.* #immersive_aircraft:{tag}")]);
    }
    session.step("reloads", &[play::chat_command("reload")], SETTLE * 4);
    run(session, END);
}

pub fn compare_recipes(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), RECIPES_GROUP, &[(OPERATOR, crafting)])
}

// Settings.

fn configured(session: &mut Session) {
    start(session);
    let hold = r#",VehicleHealth:0.5f,Inventory:[{Slot:1b,id:"immersive_aircraft:sturdy_pipes",count:1},{Slot:6b,id:"minecraft:oak_log",count:2},{Slot:9b,id:"minecraft:stone",count:5}]"#;
    let ship = summon(session, "airship", "4.5 -60 0.5", hold);
    session.step("sneaks", &[play::player_input(true)], STEP);
    session.step("repairs it", &[use_on(ship, true)], STEP);
    session.step("stops sneaking", &[play::player_input(false)], STEP);
    look(session, &["VehicleHealth"]);
    step_ticks_at_once(session, 3);
    look(session, STATE);
    run(session, &["data modify entity @e[tag=ship,limit=1] VehicleHealth set value 0.99f"]);
    session.transcript.flown.push(ship);
    session.step("does not repair standing up", &[use_on(ship, false)], SETTLE);
    look(session, &["Fuel0", "SeatAssignments", "VehicleHealth"]);
    run(session, &["ride @s dismount", HOME]);
    run(session, &["damage @e[tag=ship,limit=1] 1 minecraft:arrow", "damage @e[tag=ship,limit=1] 100 minecraft:arrow", "execute as @e[type=item] run data get entity @s Item.id", "data get entity @s Health"]);
    run(session, &[CLEAR, "effect give @s instant_health 1 9", "fill -2 -61 -6 12 -61 8 grass_block", "fill -2 -60 -6 12 -57 8 air"]);
    for boarder in ["cow", "pillager", "pig"] {
        summon(session, "cargo_airship", "5.5 -60 1.5", "");
        run(session, &[&format!("summon {boarder} 5.5 -60 2.4 {{NoAI:1b,Silent:1b,Tags:[\"mate\"],UUID:[I;7,3,1,2]}}")]);
        step_ticks_at_once(session, 2);
        look(session, &["SeatAssignments"]);
        run(session, &[CLEAR]);
    }
    run(session, END);
}

pub fn compare_configured(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), CONFIG_GROUP, &[(OPERATOR, configured)])
}

fn closed(session: &mut Session) {
    start(session);
    let ship = summon(session, "biplane", "4.5 -60 0.5", r#",Inventory:[{Slot:9b,id:"minecraft:stone",count:5}]"#);
    session.step("may not board here", &[use_on(ship, false)], SETTLE);
    session.step("pushes the stick anyway", &[pilot_input(ship, [1.0, 0.0, 0.0])], STEP);
    for hit in 0..7 {
        session.step(&format!("punches it ({hit})"), &[play::attack(ship), punch()], STEP);
    }
    run(session, &["execute as @e[type=item] run data get entity @s Item.id", CLEAR]);
    for boarder in ["cow", "pig"] {
        summon(session, "cargo_airship", "5.5 -60 1.5", "");
        run(session, &[&format!("summon {boarder} 5.5 -60 2.4 {{NoAI:1b,Silent:1b,Tags:[\"mate\"],UUID:[I;7,3,1,2]}}")]);
        step_ticks_at_once(session, 2);
        look(session, &["SeatAssignments"]);
        run(session, &[CLEAR]);
    }
    run(session, END);
}

pub fn compare_closed(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), CLOSED_GROUP, &[(OPERATOR, closed)])
}
