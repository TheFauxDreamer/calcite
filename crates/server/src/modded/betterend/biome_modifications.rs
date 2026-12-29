//! World Weaver's biome modifications (`BiomeModificationRegistryImpl.whenReady`): data files that give the biomes they
//! pick more features, spawns and tags. Every biome, in registry order, takes each modification that picks it.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use calcite_data::{entity_type_id, entity_types};
use calcite_registries::codecs::betterend::{BIOME_MODIFICATIONS, BIOME_PREDICATE};
use calcite_registries::value::Value;
use calcite_registries::{Entry, LoadedRegistry};

use super::end_tags::{Addition, END};
use crate::modded::biome_changes::{add_features, add_spawners, features, spawners};
use crate::modded::wunder_config::stored_value;

pub const BIOMES: &str = "minecraft:worldgen/biome";
const STRUCTURES: &str = "minecraft:worldgen/structure";
const FEATURES: &str = "minecraft:worldgen/feature";
const PLACED_FEATURES: &str = "minecraft:worldgen/placed_feature";
/// The tag that has the biomes of a dimension's own generator.
const DIMENSIONS: [(&str, &str); 2] = [("minecraft:overworld", "minecraft:is_overworld"), ("minecraft:the_nether", "minecraft:is_nether")];
const THE_END: &str = "minecraft:the_end";
/// `GenerationStep.Decoration`.
const STEPS: usize = 11;
const PREPEND: &str = "prepend";

struct Context<'r> {
    registries: &'r [LoadedRegistry],
    tags: HashMap<&'r str, HashSet<usize>>,
}

impl Context<'_> {
    fn has_tag(&self, tag: &str, biome: usize) -> bool {
        self.tags.get(tag).is_some_and(|members| members.contains(&biome))
    }

    fn entry(&self, registry: &str, id: &str) -> Option<&Entry> {
        self.registries.iter().find(|loaded| loaded.data.name == registry)?.entries.iter().find(|entry| entry.id == id)
    }

    fn picks(&self, predicate: &Value, index: usize, biome: &Entry) -> bool {
        let (case, body) = predicate.case();
        let text = || body.at(0).text();
        let (namespace, path) = biome.id.split_once(':').unwrap_or(("minecraft", &biome.id));
        let placed = || features(&biome.value).iter().flat_map(Value::items);
        match BIOME_PREDICATE.case_name(case) {
            "wover:not" => !self.picks(body.at(0), index, biome),
            "wover:and" => body.at(0).items().iter().all(|predicate| self.picks(predicate, index, biome)),
            "wover:or" => body.at(0).items().iter().any(|predicate| self.picks(predicate, index, biome)),
            "wover:is_biome" => biome.id == text(),
            "wover:has_tag" => self.has_tag(text(), index),
            // The generators do not exist yet, so the tags say which biomes they have.
            "wover:in_dimension" if text() == THE_END => END.iter().any(|tag| self.has_tag(tag, index)),
            "wover:in_dimension" => DIMENSIONS.iter().any(|(dimension, tag)| *dimension == text() && self.has_tag(tag, index)),
            "wover:is_namespace" => namespace == text(),
            "wover:location_path_contains" => path.contains(text()),
            "wover:spawns" => spawners(&biome.value).into_iter().flatten().flat_map(|(_, spawners)| spawners.items()).any(|spawner| spawner_type(spawner) == text()),
            "wover:has_structure" => self.entry(STRUCTURES, text()).is_some_and(|structure| match structure.value.case().1.at(0).at(0) {
                Value::TagSet(tag) => self.has_tag(tag, index),
                biomes => biomes.items().iter().any(|allowed| allowed.text() == biome.id),
            }),
            "wover:has_placed_feature" => placed().any(|feature| matches!(feature, Value::Reference(id) if id == text())),
            "wover:has_feature" => placed().any(|feature| self.places(feature, text(), &mut HashSet::new())),
            "wover:config_is" => {
                let (folder, name) = text().split_once(':').unwrap_or(("minecraft", text()));
                stored_value(Path::new("."), folder, name, (body.at(1).text(), body.at(2).text())).as_deref() == Some(body.at(3).text())
            }
            _ => true,
        }
    }

    /// Whether a value is, or has somewhere in it, the feature with this id (`PlacedFeature.getFeatures`).
    fn places<'v>(&'v self, value: &'v Value, feature: &str, seen: &mut HashSet<&'v str>) -> bool {
        match value {
            Value::Reference(id) => {
                if !seen.insert(id) {
                    return false;
                }
                if let Some(placed) = self.entry(PLACED_FEATURES, id)
                    && self.places_first(placed.value.at(0), feature, seen)
                {
                    return true;
                }
                false
            }
            Value::Inline(inner) | Value::First(inner) | Value::Second(inner) | Value::Case(_, inner) => self.places(inner, feature, seen),
            Value::List(values) | Value::Direct(values) => values.iter().any(|value| self.places(value, feature, seen)),
            Value::Record(fields) => fields.iter().flatten().any(|value| self.places(value, feature, seen)),
            _ => false,
        }
    }

    /// The feature a placed one places: itself, or one of those it chooses from.
    fn places_first<'v>(&'v self, placed: &'v Value, feature: &str, seen: &mut HashSet<&'v str>) -> bool {
        match placed {
            Value::Reference(id) => id == feature || self.entry(FEATURES, id).is_some_and(|entry| self.places(&entry.value, feature, seen)),
            inline => self.places(inline, feature, seen),
        }
    }
}

fn spawner_type(spawner: &Value) -> &str {
    spawner.at(0).at(0).text()
}

/// Changes the biomes, and gives the tags they get. `tags` holds each biome tag's members, as indices into the registry.
pub fn apply(world: &mut [LoadedRegistry], tags: &HashMap<String, Vec<usize>>) -> Vec<Addition> {
    let Some(place) = world.iter().position(|registry| registry.data.name == BIOMES) else {
        return Vec::new();
    };
    let mut biomes = std::mem::take(&mut world[place].entries);
    let added = change(&mut biomes, world, tags);
    world[place].entries = biomes;
    added
}

fn change(biomes: &mut [Entry], registries: &[LoadedRegistry], tags: &HashMap<String, Vec<usize>>) -> Vec<Addition> {
    let context = Context { registries, tags: tags.iter().map(|(tag, members)| (tag.as_str(), members.iter().copied().collect())).collect() };
    let Some(modifications) = registries.iter().find(|registry| registry.data.name == BIOME_MODIFICATIONS) else {
        return Vec::new();
    };
    let mut additions = Vec::new();
    for (index, biome) in biomes.iter_mut().enumerate() {
        let mut prepended = [0; STEPS];
        let mut spawns: Vec<&Value> = Vec::new();
        for modification in modifications.entries.iter().map(|entry| &entry.value) {
            if !context.picks(modification.at(0), index, biome) {
                continue;
            }
            for tag in modification.at(3).items() {
                additions.push(Addition { tag: tag.text().to_owned(), biome: biome.id.clone() });
            }
            for (step, added) in modification.at(1).items().iter().take(STEPS).enumerate().filter(|(_, added)| !added.items().is_empty()) {
                let at = (modification.at(2).text() == PREPEND).then_some(prepended[step]);
                add_features(&mut biome.value, step, at, added.items().iter().cloned());
                if at.is_some() {
                    prepended[step] += added.items().len();
                }
            }
            spawns.extend(modification.at(4).items());
        }
        for spawner in spawns {
            let category = entity_type_id(spawner_type(spawner)).map_or("misc", |id| entity_types()[id].category);
            add_spawners(&mut biome.value, category, [spawner.clone()]);
        }
    }
    additions
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFERENCE: fn(&str) -> Value = |id| Value::Reference(id.to_owned());

    fn biome() -> Value {
        let generation = Value::Record(vec![Some(Value::List(Vec::new())), Some(Value::List(vec![Value::List(vec![REFERENCE("own")])]))]);
        Value::Record(vec![None, None, None, Some(generation)])
    }

    #[test]
    fn features_go_first_or_last() {
        let mut biome = biome();
        add_features(&mut biome, 0, Some(0), [REFERENCE("first")]);
        add_features(&mut biome, 0, Some(1), [REFERENCE("second")]);
        add_features(&mut biome, 2, None, [REFERENCE("later")]);
        let steps: Vec<Vec<&str>> = features(&biome).iter().map(|step| step.items().iter().map(Value::text).collect()).collect();
        assert_eq!(steps, [vec!["first", "second", "own"], vec![], vec!["later"]]);
    }

    #[test]
    fn spawners_make_the_settings_they_need() {
        let mut biome = biome();
        assert!(spawners(&biome).is_none());
        add_spawners(&mut biome, "monster", [Value::Int(1)]);
        add_spawners(&mut biome, "monster", [Value::Int(2)]);
        let categories = spawners(&biome).expect("the biome has spawn settings");
        assert_eq!(categories, [(Value::String("monster".to_owned()), Value::List(vec![Value::Int(1), Value::Int(2)]))]);
    }
}
