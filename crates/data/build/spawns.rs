use std::fmt::Write;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use calcite_vanilla::Vanilla;

use crate::extractor::Extraction;
use crate::network::{data_file, datapack_entries, with_mod_packs};
use crate::read_json;
use crate::wire::{id, registry_ids};

pub const EXTRACTION: Extraction = Extraction { source: "build/SpawnRules.java", outputs: &["spawn_rules.json"] };
const UNIFORM: &str = "minecraft:uniform";
const DIMENSION_TYPES: &str = "minecraft:dimension_type";
const ENTITY_TYPES: &str = "minecraft:entity_type";

struct Context<'a> {
    entity_ids: &'a std::collections::HashMap<String, u32>,
}

fn count(value: &Value, what: &str) -> String {
    match value {
        Value::Number(number) => format!("SpawnCount::Constant({})", number.as_i64().unwrap_or_else(|| panic!("{what} has a fractional count"))),
        Value::Object(provider) if provider["type"] == UNIFORM => {
            let bound = |key: &str| provider[key].as_i64().unwrap_or_else(|| panic!("{what} lacks {key}"));
            format!("SpawnCount::Uniform {{ min: {}, max: {} }}", bound("min_inclusive"), bound("max_inclusive"))
        }
        other => panic!("{what} has the unported count provider {other}"),
    }
}

fn spawners(context: &Context, list: &Value, what: &str) -> String {
    let entries: Vec<String> = list
        .as_array()
        .unwrap_or_else(|| panic!("{what} is not a list"))
        .iter()
        .map(|entry| {
            let name = entry["type"].as_str().unwrap_or_else(|| panic!("{what} has an untyped spawner"));
            let weight = entry["weight"].as_i64().unwrap_or_else(|| panic!("{what} has a spawner without weight"));
            format!(
                "Spawner {{ entity_type: {}, count: {}, weight: {weight} }}",
                id(context.entity_ids, name),
                count(&entry["count"], what)
            )
        })
        .collect();
    format!("&[{}]", entries.join(","))
}

fn monster_light(resources: &Path, dir: &Path) -> String {
    let mut table = String::new();
    for name in with_mod_packs(datapack_entries(dir, DIMENSION_TYPES), "dimension_type") {
        let file = read_json(&data_file(resources, &name, "dimension_type"));
        let limit = file["monster_spawn_block_light_limit"].as_i64().unwrap_or_else(|| panic!("dimension type {name} lacks a block light limit"));
        let level = count(&file["monster_spawn_light_level"], &format!("dimension type {name}"));
        write!(table, "MonsterSpawnLight {{ dimension_type: {name:?}, block_light_limit: {limit}, light_level: {level} }},").expect("writing to a string");
    }
    table
}

pub fn generate(vanilla: &Vanilla, registries: &Map<String, Value>, out_dir: &Path, out: &mut String) -> Vec<PathBuf> {
    let extracted = out_dir.join(EXTRACTION.outputs[0]);
    let text = std::fs::read_to_string(&extracted).expect("the extractor wrote its output");
    let rules: Value = serde_json::from_str(&text).expect("extracted spawn rules are JSON");
    let entity_ids = registry_ids(registries, ENTITY_TYPES);
    let categories_json = rules["categories"].as_array().expect("categories are a list");
    let context = Context {
        entity_ids: &entity_ids,
    };
    let mut categories = String::new();
    for category in categories_json {
        let number = |key: &str| category[key].as_i64().unwrap_or_else(|| panic!("a category lacks {key}"));
        let flag = |key: &str| category[key].as_bool().unwrap_or_else(|| panic!("a category lacks {key}"));
        write!(
            categories,
            "MobCategory {{ name: {:?}, max: {}, friendly: {}, persistent: {}, despawn_distance: {}, no_despawn_distance: {} }},",
            category["name"].as_str().expect("names are text"),
            number("max"),
            flag("friendly"),
            flag("persistent"),
            number("despawn_distance"),
            number("no_despawn_distance")
        )
        .expect("writing to a string");
    }
    let types = rules["types"].as_array().expect("types are a list");
    let mut placements = String::new();
    for entry in types {
        let text = |key: &str| entry[key].as_str().unwrap_or_else(|| panic!("a spawn type lacks {key}"));
        let placement = match text("placement") {
            "no_restrictions" => "Placement::NoRestrictions",
            "in_water" => "Placement::InWater",
            "in_lava" => "Placement::InLava",
            "on_ground" => "Placement::OnGround",
            other => panic!("unknown spawn placement {other}"),
        };
        let scale: i64 = text("scale").parse().expect("scale bits are a number");
        write!(
            placements,
            "SpawnType {{ registered: {}, placement: {placement}, heightmap: {:?}, far_from_player: {}, scale: f32::from_bits({}u32), immune_to: {:?} }},",
            entry["registered"].as_bool().expect("registered is a flag"),
            text("heightmap"),
            entry["far_from_player"].as_bool().expect("far_from_player is a flag"),
            scale as u32,
            text("immune_to")
        )
        .expect("writing to a string");
    }
    let mut valid = String::new();
    for rule in rules["valid_spawn"].as_array().expect("valid spawn rules are a list") {
        let text = rule.as_str().expect("valid spawn rules are text");
        if text == "default" {
            valid.push_str("ValidSpawn::Default,");
            continue;
        }
        let names: Vec<String> = serde_json::from_str(text).expect("a valid spawn rule lists types");
        if names.is_empty() {
            valid.push_str("ValidSpawn::Never,");
        } else if names.len() == types.len() {
            valid.push_str("ValidSpawn::Always,");
        } else {
            let ids: Vec<String> = names.iter().map(|name| id(&entity_ids, name).to_string()).collect();
            write!(valid, "ValidSpawn::Only(&[{}]),", ids.join(",")).expect("writing to a string");
        }
    }
    let data = vanilla.resources().join("data/minecraft");
    let dimension_dir = data.join("dimension_type");
    let fortress = spawners(&context, &rules["fortress_enemies"], "the fortress enemies");
    writeln!(out, "pub static MOB_CATEGORIES: &[MobCategory] = &[{categories}];").expect("writing to a string");
    writeln!(out, "pub static SPAWN_TYPES: &[SpawnType] = &[{placements}];").expect("writing to a string");
    writeln!(out, "pub static VALID_SPAWN: &[ValidSpawn] = &[{valid}];").expect("writing to a string");
    writeln!(out, "pub static FORTRESS_ENEMIES: &[Spawner] = {fortress};").expect("writing to a string");
    writeln!(out, "pub static MONSTER_SPAWN_LIGHT: &[MonsterSpawnLight] = &[{}];", monster_light(&vanilla.resources(), &dimension_dir)).expect("writing to a string");
    vec![dimension_dir]
}
