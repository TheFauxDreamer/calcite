//! The Aether's data that no vanilla registry holds: its fuels, NeoForge data maps on items (`AetherDataMaps`), and the
//! global loot modifiers (`LootTableModificationAPI`).

use calcite_data::block_recipes::BurnTimes;
use calcite_java::json::{JsonElement, parse_strict};
use calcite_loot::GlobalModifier;
use calcite_loot::decode::LootDecoder;

use crate::game::Resources;
use crate::log;

const ITEMS: &str = "minecraft:item";
const DATA_MAPS: &str = "data_maps/item";
const LOOT_MODIFIERS: &str = "loot_modifiers";
const MODIFIER_LIST: &str = "neoforge:global_loot_modifiers";
const JSON: &str = ".json";

fn member<'a>(json: &'a JsonElement, name: &str) -> Option<&'a JsonElement> {
    match json {
        JsonElement::Object(members) => members.iter().find(|(key, _)| key == name).map(|(_, value)| value),
        _ => None,
    }
}

fn items(name: &str) -> Vec<u32> {
    match name.strip_prefix('#') {
        Some(tag) => calcite_data::tags().get(ITEMS, tag).unwrap_or(&[]).to_vec(),
        None => calcite_data::entry_id(ITEMS, name).into_iter().collect(),
    }
}

/// One fuel map, merged over the packs that have it as `DataMapLoader` does, in item order.
fn burn_time_map(resources: &Resources, name: &str, thread: &str) -> Vec<(u32, i32)> {
    let mut times: std::collections::BTreeMap<u32, i32> = std::collections::BTreeMap::new();
    let stacks = resources.list_stacks(DATA_MAPS, JSON, thread);
    for resource in stacks.into_iter().filter(|(id, _)| id.strip(DATA_MAPS, JSON).as_deref() == Some(name)).flat_map(|(_, stack)| stack) {
        let Some(json) = resource.read().ok().and_then(|text| parse_strict(&text).ok()) else {
            log::error_from(thread, &format!("Could not read data map {name} from pack {}", resource.pack));
            continue;
        };
        if matches!(member(&json, "replace"), Some(JsonElement::Bool(true))) {
            times.clear();
        }
        if let Some(JsonElement::Object(values)) = member(&json, "values") {
            for (key, value) in values {
                let value = member(value, "value").unwrap_or(value);
                let time = match member(value, "burn_time").unwrap_or(value) {
                    JsonElement::Number(text) => calcite_codec::json::int_value(text),
                    _ => continue,
                };
                times.extend(items(key).into_iter().map(|item| (item, time)));
            }
        }
        if let Some(JsonElement::Array(removed)) = member(&json, "remove") {
            for key in removed {
                if let JsonElement::String(key) = key {
                    items(key).iter().for_each(|item| drop(times.remove(item)));
                }
            }
        }
    }
    times.into_iter().collect()
}

pub fn burn_times(resources: &Resources, thread: &str) -> BurnTimes {
    BurnTimes {
        altar: burn_time_map(resources, "aether:altar_fuel", thread),
        freezer: burn_time_map(resources, "aether:freezer_fuel", thread),
        incubator: burn_time_map(resources, "aether:incubator_fuel", thread),
    }
}

/// The modifiers `global_loot_modifiers.json` names, in its order.
pub fn global_modifiers(resources: &Resources, decoder: &LootDecoder, thread: &str) -> Vec<GlobalModifier> {
    let mut names: Vec<String> = Vec::new();
    let mut stacks = resources.list_stacks(LOOT_MODIFIERS, JSON, thread);
    let list = stacks.keys().find(|id| id.strip(LOOT_MODIFIERS, JSON).as_deref() == Some(MODIFIER_LIST)).cloned();
    for resource in list.and_then(|id| stacks.remove(&id)).unwrap_or_default() {
        let Some(json) = resource.read().ok().and_then(|text| parse_strict(&text).ok()) else {
            log::error_from(thread, &format!("Couldn't read global loot modifier list {MODIFIER_LIST} in data pack {}", resource.pack));
            continue;
        };
        if matches!(member(&json, "replace"), Some(JsonElement::Bool(true))) {
            names.clear();
        }
        if let Some(JsonElement::Array(entries)) = member(&json, "entries") {
            for entry in entries {
                if let JsonElement::String(name) = entry {
                    names.retain(|known| known != name);
                    names.push(name.clone());
                }
            }
        }
    }
    let mut modifiers = Vec::new();
    for name in names {
        let resource = stacks.iter().find(|(id, _)| id.strip(LOOT_MODIFIERS, JSON).as_deref() == Some(name.as_str())).and_then(|(_, stack)| stack.last());
        let Some(json) = resource.and_then(|resource| resource.read().ok()).and_then(|text| parse_strict(&text).ok()) else {
            continue;
        };
        match decoder.global_modifier(&json) {
            Ok(modifier) => modifiers.push(modifier),
            Err(error) => log::warn_from(thread, &format!("Could not decode GlobalLootModifier with json id {name} - error: {error}")),
        }
    }
    modifiers
}
