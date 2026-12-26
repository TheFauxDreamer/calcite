//! What the Aether adds to the world registries: its Moa types, and the tool transforms its Fabric build registers with
//! Fabric API's `BlockTransformerHelper`.

use calcite_data::entry_id;
use calcite_java::json::{JsonElement, parse_strict_all};

use crate::schema::{FLOAT, INT, Preset, Schema, defaulted, optional, required};

pub const MOA_TYPES: &str = "aether:moa_type";
const TRANSFORMERS: &str = "minecraft:block_transformer";

const EGG: Schema = Schema::Record(&[
    required("id", &Schema::Identifier),
    defaulted("count", &INT, Preset::Int(1)),
]);

/// `MoaType.CODEC`.
pub const MOA_TYPE: Schema = Schema::Record(&[
    required("egg", &EGG),
    required("max_jumps", &INT),
    required("speed", &FLOAT),
    required("spawn_chance", &INT),
    required("moa_texture", &Schema::Identifier),
    required("saddle_texture", &Schema::Identifier),
    optional("jumps_texture", &Schema::Identifier),
]);

pub fn present() -> bool {
    entry_id("minecraft:item", "aether:altar").is_some()
}

const STRIPPED: [(&str, &str); 4] = [
    ("skyroot_log", "stripped_skyroot_log"),
    ("golden_oak_log", "stripped_skyroot_log"),
    ("skyroot_wood", "stripped_skyroot_wood"),
    ("golden_oak_wood", "stripped_skyroot_wood"),
];
const TILLED: [(&str, &str); 4] = [
    ("aether_dirt", "aether_farmland"),
    ("aether_grass_block", "aether_farmland"),
    ("enchanted_aether_grass_block", "aether_farmland"),
    ("aether_dirt_path", "aether_farmland"),
];
const FLATTENED: [(&str, &str); 3] = [
    ("aether_grass_block", "aether_dirt_path"),
    ("enchanted_aether_grass_block", "aether_dirt_path"),
    ("aether_dirt", "aether_dirt_path"),
];

/// The transforms added to one of vanilla's transformers.
pub fn added_transforms(registry: &str, id: &str) -> Vec<JsonElement> {
    if registry != TRANSFORMERS || !present() {
        return Vec::new();
    }
    let texts: Vec<String> = match id {
        "minecraft:axe" => STRIPPED.iter().map(|(from, to)| stripping(from, to)).collect(),
        "minecraft:hoe" => TILLED.iter().map(|(from, to)| worked(from, to, "minecraft:item.hoe.till")).collect(),
        "minecraft:shovel" => FLATTENED.iter().map(|(from, to)| worked(from, to, "minecraft:item.shovel.flatten")).collect(),
        _ => return Vec::new(),
    };
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    parse_strict_all(&texts).into_iter().flatten().collect()
}

fn stripping(from: &str, to: &str) -> String {
    format!(
        r#"{{"block_state_provider":{{"type":"minecraft:rule_based","rules":[{{"if_true":{{"type":"minecraft:matching_blocks","blocks":"aether:{from}"}},"then":{{"type":"minecraft:copy_properties","source":{{"id":"aether:{to}"}}}}}}]}},"item_damage_per_use":1,"sound":"minecraft:item.axe.strip"}}"#
    )
}

fn worked(from: &str, to: &str, sound: &str) -> String {
    format!(
        r#"{{"block_state_provider":{{"type":"minecraft:rule_based","rules":[{{"if_true":{{"type":"minecraft:all_of","predicates":[{{"type":"minecraft:matching_blocks","blocks":"aether:{from}"}},{{"type":"minecraft:matching_block_tag","offset":[0,1,0],"tag":"minecraft:air"}}]}},"then":{{"id":"aether:{to}"}}}}]}},"disallowed_faces":["down"],"item_damage_per_use":1,"sound":"{sound}"}}"#
    )
}
