//! The biome tags World Weaver changes as a world starts (`BiomeRepairHelper`, `BiomeModificationRegistryImpl`): each
//! biome it adds to vanilla's End joins its region's tag, every biome of vanilla's End joins the highlands' if the world
//! has World Weaver's own End, and the biome modifications add theirs. A reload reads the tags again and leaves them as
//! the data packs have them. Also the biomes data packs keep out of the End (`BiomeSourceManagerImpl`).

use std::collections::HashMap;
use std::sync::OnceLock;

use calcite_data::{TagSet, entry_id};
use calcite_java::json::{JsonElement, parse_lenient};
use calcite_registries::LoadedRegistry;
use calcite_registries::codecs::betterend::{BIOME_DATA, BiomeData};
use calcite_worldgen::fabric_end::region;

use super::biome_modifications::{BIOMES, apply};
use crate::game::{Resources, WORKER_THREAD};

const VANILLA: &str = "minecraft:";
const HIGHLANDS: &str = "wunder:is_end/highland";
/// The tags `WoverEndBiomeSource` takes biomes from, in its order.
pub const END: [&str; 6] = [
    "wunder:is_end/center",
    "wunder:is_end/barrens",
    "wunder:is_end/small_island",
    HIGHLANDS,
    "wunder:is_end/midland",
    "minecraft:is_end",
];
/// What vanilla's own End is made of.
const VANILLA_END: [&str; 5] =
    ["minecraft:the_end", "minecraft:end_highlands", "minecraft:end_midlands", "minecraft:small_end_islands", "minecraft:end_barrens"];

const CONFIG_FOLDER: &str = "config";
const EXCLUSIONS_FILE: &str = "wover:config/biome_config.json";
const EXCLUDE: &str = "exclude";
const WHOLE_END: &str = "*:is_end";
const WHOLE_NETHER: &str = "*:is_nether";

/// A biome that joins a tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addition {
    pub tag: String,
    pub biome: String,
}

static ADDED: OnceLock<Vec<Addition>> = OnceLock::new();
static EXCLUDED: OnceLock<Vec<Exclusion>> = OnceLock::new();

/// Changes the biomes as the library does, once per start. `tags` holds each biome tag's members, as indices into the
/// biome registry; `is_enforced` is whether the world has the library's End.
pub fn prepare(world: &mut [LoadedRegistry], mut tags: HashMap<String, Vec<usize>>, is_enforced: bool) {
    let mut added = of_the_end(world, is_enforced);
    if let Some(biomes) = world.iter().find(|registry| registry.data.name == BIOMES) {
        for addition in &added {
            let Some(index) = biomes.entries.iter().position(|entry| entry.id == addition.biome) else {
                continue;
            };
            let members = tags.entry(addition.tag.clone()).or_default();
            if !members.contains(&index) {
                members.push(index);
            }
        }
    }
    added.extend(apply(world, &tags));
    let _ = ADDED.set(added);
}

fn of_the_end(world: &[LoadedRegistry], is_enforced: bool) -> Vec<Addition> {
    let Some(data) = world.iter().find(|registry| registry.data.name == BIOME_DATA) else {
        return Vec::new();
    };
    let mut added: Vec<Addition> = data
        .entries
        .iter()
        .filter_map(|entry| {
            let data = BiomeData::of(&entry.value);
            if data.biome().starts_with(VANILLA) || data.gen_chance() <= 0.0 {
                return None;
            }
            let tag = region(data.intended_placement()?, data.parent().is_some())?;
            Some(Addition { tag: tag.to_owned(), biome: data.biome().to_owned() })
        })
        .collect();
    added.sort_by(|left, right| left.biome.cmp(&right.biome));
    if is_enforced {
        let own = added.iter().map(|addition| addition.biome.clone());
        let end: Vec<Addition> =
            VANILLA_END.iter().map(|&biome| biome.to_owned()).chain(own).map(|biome| Addition { tag: HIGHLANDS.to_owned(), biome }).collect();
        added.extend(end);
    }
    added
}

/// Adds what [`prepare`] found to the tags of a world that starts.
pub fn add(tags: &mut TagSet) {
    for Addition { tag, biome } in ADDED.get().into_iter().flatten() {
        if let Some(id) = entry_id(BIOMES, biome) {
            tags.extend(BIOMES, tag, &[id]);
        }
    }
}

/// Biomes that a region of the End leaves out: one, or with the path `*` all of a namespace.
#[derive(Debug, PartialEq, Eq)]
struct Exclusion {
    tag: String,
    biome: String,
}

impl Exclusion {
    fn covers(&self, tag: &str, biome: &str) -> bool {
        self.tag == tag && (self.biome == biome || self.biome.strip_suffix('*').is_some_and(|namespace| namespace.ends_with(':') && biome.starts_with(namespace)))
    }
}

fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("{VANILLA}{id}") }
}

fn exclusions(root: &JsonElement) -> Vec<Exclusion> {
    let mut found = Vec::new();
    for (tag, biomes) in root.get(EXCLUDE).and_then(JsonElement::members).unwrap_or_default() {
        let tags: Vec<String> = match tag.as_str() {
            WHOLE_END => END.map(str::to_owned).to_vec(),
            WHOLE_NETHER => continue,
            tag => vec![full_id(tag)],
        };
        let biomes: Vec<&JsonElement> = match biomes {
            JsonElement::Array(biomes) => biomes.iter().collect(),
            biome => vec![biome],
        };
        for biome in biomes {
            let JsonElement::String(biome) = biome else {
                continue;
            };
            found.extend(tags.iter().map(|tag| Exclusion { tag: tag.clone(), biome: full_id(biome) }));
        }
    }
    found
}

/// Reads every data pack's file of excluded biomes. The file's `no_fabric_register` does nothing on a server, which has
/// loaded the biomes by the time the library reads it.
pub fn load_exclusions(resources: &Resources) {
    let mut found = Vec::new();
    for (id, stack) in resources.list_stacks(CONFIG_FOLDER, ".json", WORKER_THREAD) {
        if id.to_string() != EXCLUSIONS_FILE {
            continue;
        }
        for resource in stack {
            let parsed = resource.read().map_err(|error| error.to_string()).and_then(|text| parse_lenient(&text).map_err(|error| error.syntax_exception()));
            match parsed {
                Ok(root) => found.extend(exclusions(&root)),
                Err(error) => crate::log::error_from(WORKER_THREAD, &format!("Error occurred while loading resource json {id}\n{error}")),
            }
        }
    }
    let _ = EXCLUDED.set(found);
}

pub fn is_excluded(tag: &str, biome: &str) -> bool {
    EXCLUDED.get().into_iter().flatten().any(|exclusion| exclusion.covers(tag, biome))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusions_name_a_biome_or_a_namespace() {
        let json = r#"{"exclude": {"*:is_end": "betterend:*", "wunder:is_end/barrens": ["end_barrens"], "*:is_nether": "a:b"}}"#;
        let found = exclusions(&parse_lenient(json).expect("the file is JSON"));
        let excluded = |tag: &str, biome: &str| found.iter().any(|exclusion| exclusion.covers(tag, biome));
        assert_eq!(found.len(), END.len() + 1);
        assert!(excluded("minecraft:is_end", "betterend:megalake"));
        assert!(excluded("wunder:is_end/barrens", "minecraft:end_barrens"));
        assert!(!excluded("minecraft:is_end", "minecraft:end_barrens"));
        assert!(!excluded("betterend:is_end_cave", "betterend:megalake"));
    }
}
