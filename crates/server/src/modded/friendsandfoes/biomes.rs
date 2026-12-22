//! Friends & Foes' biome modifications, as Fabric API applies them while the world loads
//! (`FriendsAndFoesEntityTypes.addSpawnBiomeModifications`, `BiomeModifications.addButtercupFeature`, Fabric's
//! `BiomeModificationImpl.finalizeWorldGen`).
//!
//! Each modifier has an id, and Fabric applies them sorted by id (path first) after their phase, the same id in the
//! order they were made. A biome, in registry order, takes every modifier whose selector matches it: spawns go at the
//! end of their category's list, and a feature at the end of its step. A biome any modifier matched loses its known
//! pack, so clients get its data in full.

use std::collections::{HashMap, HashSet};

use calcite_registries::LoadedRegistry;
use calcite_registries::codecs::attribute_values::SPAWNERS;
use calcite_registries::value::Value;

use super::config::{Config, config};

pub const BIOMES: &str = "minecraft:worldgen/biome";
const OVERWORLD: &str = "minecraft:is_overworld";
const NATURAL_MOB_SPAWNS: &str = "minecraft:gameplay/natural_mob_spawns";
const OVERLAY: &str = "overlay";
const BUTTERCUP_BIOMES: &str = "friendsandfoes:has_buttercup_patch";
const BUTTERCUP_PATCH: &str = "friendsandfoes:buttercup_patch";
/// `GenerationStep.Decoration.VEGETAL_DECORATION`.
const VEGETAL_DECORATION: usize = 9;
/// The biome record's attributes, and its generation settings' features (`codecs::biome::BIOME`).
const ATTRIBUTES: usize = 1;
const GENERATION: usize = 3;
const FEATURES: usize = 1;

/// A spawn F&F adds: biomes with the tag (and in the overworld), the category, and the spawner.
struct Spawn {
    tag: &'static str,
    category: &'static str,
    entity: &'static str,
    weight: i32,
    min: i32,
    max: i32,
}

enum Change {
    Spawn(Spawn),
    Buttercups,
}

/// The modifiers in Fabric's order: `friendsandfoes:add_buttercup_patch`, then each spawn by its entity's id, the
/// mauler's three in the order F&F makes them.
fn modifiers(config: &Config) -> Vec<Change> {
    let mut changes = vec![Change::Buttercups];
    let mut spawn = |enabled: bool, tag, category, entity, (weight, min, max)| {
        if enabled {
            changes.push(Change::Spawn(Spawn { tag, category, entity, weight, min, max }));
        }
    };
    let c = config;
    spawn(c.enable_barnacle && c.enable_barnacle_spawn, "friendsandfoes:has_barnacle", "monster", "friendsandfoes:barnacle", (c.barnacle_spawn_weight, c.barnacle_spawn_min_group_size, c.barnacle_spawn_max_group_size));
    spawn(c.enable_crab && c.enable_crab_spawn, "friendsandfoes:has_crab", "creature", "friendsandfoes:crab", (c.crab_spawn_weight, c.crab_spawn_min_group_size, c.crab_spawn_max_group_size));
    spawn(c.enable_glare && c.enable_glare_spawn, "friendsandfoes:has_glare", "friendsandfoes:glares", "friendsandfoes:glare", (c.glare_spawn_weight, c.glare_spawn_min_group_size, c.glare_spawn_max_group_size));
    let maulers = c.enable_mauler && c.enable_mauler_spawn;
    spawn(maulers && c.enable_mauler_spawn_in_badlands, "friendsandfoes:has_badlands_mauler", "creature", "friendsandfoes:mauler", (c.mauler_badlands_spawn_weight, c.mauler_badlands_spawn_min_group_size, c.mauler_badlands_spawn_max_group_size));
    spawn(maulers && c.enable_mauler_spawn_in_desert, "friendsandfoes:has_desert_mauler", "creature", "friendsandfoes:mauler", (c.mauler_desert_spawn_weight, c.mauler_desert_spawn_min_group_size, c.mauler_desert_spawn_max_group_size));
    spawn(maulers && c.enable_mauler_spawn_in_savanna, "friendsandfoes:has_savanna_mauler", "creature", "friendsandfoes:mauler", (c.mauler_savanna_spawn_weight, c.mauler_savanna_spawn_min_group_size, c.mauler_savanna_spawn_max_group_size));
    spawn(c.enable_moobloom && c.enable_moobloom_spawn, "friendsandfoes:has_moobloom/any", "creature", "friendsandfoes:moobloom", (c.moobloom_spawn_weight, c.moobloom_spawn_min_group_size, c.moobloom_spawn_max_group_size));
    spawn(c.enable_penguin && c.enable_penguin_spawn, "friendsandfoes:has_penguin", "creature", "friendsandfoes:penguin", (c.penguin_spawn_weight, c.penguin_spawn_min_group_size, c.penguin_spawn_max_group_size));
    spawn(c.enable_rascal && c.enable_rascal_spawn, "friendsandfoes:has_rascal", "friendsandfoes:rascals", "friendsandfoes:rascal", (c.rascal_spawn_weight, c.rascal_spawn_min_group_size, c.rascal_spawn_max_group_size));
    changes
}

fn decoded(schema: &'static calcite_registries::schema::Schema, json: &str) -> Value {
    let element = calcite_java::json::parse_strict(json).expect("the modification is JSON");
    match calcite_registries::decode_installed(schema, &element) {
        (Some(value), None) => value,
        (_, problem) => panic!("a biome modification decodes: {problem:?}"),
    }
}

/// `new SpawnerData(type, count)` with its weight: the count is constant when the group sizes match, else uniform.
fn spawner(spawn: &Spawn) -> Value {
    let count = if spawn.min == spawn.max {
        spawn.min.to_string()
    } else {
        format!(r#"{{"type": "minecraft:uniform", "min_inclusive": {}, "max_inclusive": {}}}"#, spawn.min, spawn.max)
    };
    let json = format!(r#"[{{"type": "{}", "count": {count}, "weight": {}}}]"#, spawn.entity, spawn.weight);
    match decoded(&SPAWNERS, &json) {
        Value::List(mut spawners) => spawners.remove(0),
        other => panic!("a spawner list decodes to a list, not {other:?}"),
    }
}

/// `MobSpawnSettingsContext.addSpawn`, with Fabric's rebuild at the end: the biome's spawn settings, overlaid if they
/// were, else set outright, with the spawner after its category's others.
fn add_spawn(biome: &mut Value, spawn: &Spawn) {
    let Value::Record(fields) = biome else {
        panic!("a biome decodes to a record");
    };
    let attributes = fields[ATTRIBUTES].get_or_insert_with(|| Value::Map(Vec::new()));
    let Value::Map(entries) = attributes else {
        panic!("a biome's attributes decode to a map");
    };
    let position = match entries.iter().position(|(name, _)| name.text() == NATURAL_MOB_SPAWNS) {
        Some(position) => position,
        None => {
            let empty = Value::Record(vec![Some(Value::Map(Vec::new())), Some(Value::Map(Vec::new()))]);
            entries.push((Value::String(NATURAL_MOB_SPAWNS.to_owned()), Value::First(Box::new(empty))));
            entries.len() - 1
        }
    };
    let settings = match &mut entries[position].1 {
        Value::First(settings) => settings.as_mut(),
        Value::Second(full) if full.at(0).text() == OVERLAY => match full.as_mut() {
            Value::Record(parts) => parts[1].as_mut().expect("a modifier has an argument"),
            other => panic!("a modified attribute decodes to a record, not {other:?}"),
        },
        other => panic!("natural mob spawns decode to an override or an overlay, not {other:?}"),
    };
    let Value::Record(parts) = settings else {
        panic!("spawn settings decode to a record");
    };
    let Some(Value::Map(categories)) = parts[0].as_mut() else {
        panic!("spawn settings hold their categories in a map");
    };
    match categories.iter_mut().find(|(name, _)| name.text() == spawn.category) {
        Some((_, Value::List(spawners))) => spawners.push(spawner(spawn)),
        Some((_, other)) => panic!("a spawn category holds a list, not {other:?}"),
        None => categories.push((Value::String(spawn.category.to_owned()), Value::List(vec![spawner(spawn)]))),
    }
}

/// `GenerationSettingsContext.addFeature`: the feature after the step's others, with empty steps added up to it. A
/// step decodes to a list of placed feature references (`codecs::features::PLACED_STEP`).
fn add_feature(biome: &mut Value, step: usize, feature: &str) {
    let Value::Record(fields) = biome else {
        panic!("a biome decodes to a record");
    };
    let Some(Value::Record(generation)) = fields[GENERATION].as_mut() else {
        panic!("a biome's generation settings decode to a record");
    };
    let Some(Value::List(steps)) = generation[FEATURES].as_mut() else {
        panic!("a biome's features decode to a list of steps");
    };
    while steps.len() <= step {
        steps.push(Value::List(Vec::new()));
    }
    match &mut steps[step] {
        Value::List(features) => features.push(Value::Reference(feature.to_owned())),
        other => panic!("a feature step decodes to a list, not {other:?}"),
    }
}

/// Applies the modifications to the loaded biome registry. `tags` holds each biome tag's members, as indices into the
/// registry's entries.
pub fn modify(world: &mut [LoadedRegistry], tags: &HashMap<String, Vec<usize>>) {
    let Some(biomes) = world.iter_mut().find(|registry| registry.data.name == BIOMES) else {
        return;
    };
    let members: HashMap<&str, HashSet<usize>> = tags.iter().map(|(name, entries)| (name.as_str(), entries.iter().copied().collect())).collect();
    let has = |tag: &str, biome: usize| members.get(tag).is_some_and(|entries| entries.contains(&biome));
    let changes = modifiers(config());
    for (index, entry) in biomes.entries.iter_mut().enumerate() {
        let mut modified = false;
        for change in &changes {
            match change {
                Change::Buttercups if has(BUTTERCUP_BIOMES, index) => {
                    add_feature(&mut entry.value, VEGETAL_DECORATION, BUTTERCUP_PATCH);
                    modified = true;
                }
                Change::Spawn(spawn) if has(spawn.tag, index) && has(OVERWORLD, index) => {
                    add_spawn(&mut entry.value, spawn);
                    modified = true;
                }
                _ => {}
            }
        }
        if modified {
            entry.known = None;
        }
    }
}
