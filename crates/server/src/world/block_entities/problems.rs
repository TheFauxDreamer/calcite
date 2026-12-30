use calcite_items::{Stored, component_map_error, decode_component};
use calcite_nbt::{Compound, Tag};
use calcite_world::load_problems::{decoded, keyed_ints, numeric, registry_entry, resource_key, slotted_items, typed};

use super::Family;
use super::components::id;
use crate::game::component::{self, Decoding};

const MOB_EFFECTS: &str = "minecraft:mob_effect";
const CUSTOM_NAME: &str = "CustomName";

enum Read {
    Lock,
    Name(&'static str),
    Items,
    LootItems,
    Number(&'static str),
    Ints(&'static str),
    Effect(&'static str),
    Component(&'static str, &'static str),
    Decoded(&'static str, fn(&Tag) -> Result<(), String>),
}

const FRONT_TEXT: &str = "minecraft:sign_text_front";
const BACK_TEXT: &str = "minecraft:sign_text_back";

const CONTAINER: &[Read] = &[Read::Lock, Read::Name(CUSTOM_NAME), Read::LootItems];
const HOPPER: &[Read] = &[Read::Lock, Read::Name(CUSTOM_NAME), Read::LootItems, Read::Number("TransferCooldown")];
const CRAFTER: &[Read] = &[
    Read::Lock,
    Read::Name(CUSTOM_NAME),
    Read::Number("crafting_ticks_remaining"),
    Read::LootItems,
    Read::Ints("disabled_slots"),
    Read::Number("triggered"),
];
const FURNACE: &[Read] = &[
    Read::Lock,
    Read::Name(CUSTOM_NAME),
    Read::Items,
    Read::Number("cooking_time_spent"),
    Read::Number("cooking_total_time"),
    Read::Number("lit_time_remaining"),
    Read::Number("lit_total_time"),
    Read::Number("speed_multiplier"),
    Read::Decoded("RecipesUsed", keyed_ints),
];
const BREWING: &[Read] = &[
    Read::Lock,
    Read::Name(CUSTOM_NAME),
    Read::Items,
    Read::Number("BrewTime"),
    Read::Number("total_brew_time"),
    Read::Number("Fuel"),
    Read::Number("total_fuel"),
    Read::Number("speed_multiplier"),
];
const BEACON: &[Read] = &[Read::Effect("primary_effect"), Read::Effect("secondary_effect"), Read::Name(CUSTOM_NAME), Read::Lock];
const BANNER: &[Read] = &[Read::Name(CUSTOM_NAME), Read::Component("patterns", "minecraft:banner_patterns")];
const INCUBATOR: &[Read] = &[Read::Lock, Read::Name(CUSTOM_NAME), Read::Items, Read::Number("LitTime"), Read::Number("IncubationProgress"), Read::Number("IncubationTotalTime")];
const SMELTER: &[Read] = &[
    Read::Lock,
    Read::Name(CUSTOM_NAME),
    Read::Items,
    Read::Number("BurnTime"),
    Read::Number("FuelTime"),
    Read::Number("SmeltTime"),
    Read::Number("SmeltTimeTotal"),
    Read::Decoded("RecipesUsed", keyed_ints),
];
const NAMED: &[Read] = &[Read::Name(CUSTOM_NAME)];
const BOOKSHELF: &[Read] = &[Read::Items, Read::Number("last_interacted_slot")];
const SHELF: &[Read] = &[Read::Items, Read::Number("align_items_to_bottom")];
const CAMPFIRE: &[Read] = &[Read::Items, Read::Ints("CookingTimes"), Read::Ints("CookingTotalTimes")];
const COMPARATOR: &[Read] = &[Read::Number("OutputSignal")];
const SIGN: &[Read] = &[
    Read::Number("allow_op_features"),
    Read::Component("front_text", FRONT_TEXT),
    Read::Component("back_text", BACK_TEXT),
    Read::Number("is_waxed"),
];
const SKULL: &[Read] = &[
    Read::Component("profile", "minecraft:profile"),
    Read::Decoded("note_block_sound", resource_key),
    Read::Name("custom_name"),
];
const PEDESTAL: &[Read] = &[Read::Decoded("active_item", record_item)];
const END_FLOWER_POT: &[Read] = &[Read::Decoded("plant", resource_key), Read::Decoded("soil", resource_key)];
const JUKEBOX: &[Read] = &[Read::Decoded("RecordItem", record_item), Read::Number("ticks_since_song_started")];
const SPAWNER: &[Read] = &[
    Read::Number("Delay"),
    Read::Number("MinSpawnDelay"),
    Read::Number("MaxSpawnDelay"),
    Read::Number("SpawnCount"),
    Read::Number("MaxNearbyEntities"),
    Read::Number("RequiredPlayerRange"),
    Read::Number("SpawnRange"),
];

fn reads(family: Family) -> &'static [Read] {
    match family {
        Family::Container { .. } | Family::TreasureChest => CONTAINER,
        Family::Incubator => INCUBATOR,
        Family::Smelter => SMELTER,
        Family::Hopper => HOPPER,
        Family::Crafter => CRAFTER,
        Family::Furnace => FURNACE,
        Family::Brewing => BREWING,
        Family::Beacon => BEACON,
        Family::Banner => BANNER,
        Family::Named => NAMED,
        Family::Bookshelf => BOOKSHELF,
        Family::Shelf => SHELF,
        Family::Campfire => CAMPFIRE,
        Family::Comparator => COMPARATOR,
        Family::Sign => SIGN,
        Family::Skull => SKULL,
        Family::Jukebox => JUKEBOX,
        Family::Pedestal(_) => PEDESTAL,
        Family::EndFlowerPot => END_FLOWER_POT,
        Family::Spawner => SPAWNER,
        _ => &[],
    }
}

pub fn load_problems(family: Family, tag: &Compound) -> Vec<String> {
    let mut problems = Vec::new();
    for read in reads(family) {
        report(read, tag, &mut problems);
    }
    if matches!(family, Family::TrialSpawner) {
        problems.extend(super::trial_spawner::config_problem(tag));
    }
    decoded(tag, "components", |map| component_map_error(&Stored, map).map_or(Ok(()), Err), &mut problems);
    problems
}

fn report(read: &Read, tag: &Compound, problems: &mut Vec<String>) {
    match read {
        Read::Lock => {
            decoded(tag, "lock", |lock| component("minecraft:lock", lock), problems);
        }
        Read::Name(field) => {
            decoded(tag, field, |name| component::decode(&Decoding::new(), name).into_result().map(drop), problems);
        }
        Read::Items => {
            slotted_items(tag, "Items", problems);
        }
        Read::LootItems => {
            let has_table = decoded(tag, "LootTable", resource_key, problems);
            numeric(tag, "LootTableSeed", problems);
            if !has_table {
                slotted_items(tag, "Items", problems);
            }
        }
        Read::Number(name) => numeric(tag, name, problems),
        Read::Ints(name) => {
            typed(tag, name, "INT[]", problems);
        }
        Read::Effect(name) => {
            decoded(tag, name, |effect| registry_entry(effect, MOB_EFFECTS), problems);
        }
        Read::Component(name, component_name) => {
            decoded(tag, name, |value| component(component_name, value), problems);
        }
        Read::Decoded(name, decode) => {
            decoded(tag, name, decode, problems);
        }
    }
}

fn record_item(tag: &Tag) -> Result<(), String> {
    calcite_items::ItemStack::decode_error(tag).map_or(Ok(()), Err)
}

fn component(name: &str, tag: &Tag) -> Result<(), String> {
    decode_component(&Stored, id(name), tag).into_result().map(drop)
}
