mod betterend;
mod biomes;
mod blocks;
mod caves;
mod inline;
mod kinds;
mod nether;
mod placements;
mod providers;
mod templates;
mod trees;

use std::collections::HashMap;

use calcite_registries::LoadedRegistry;
use calcite_registries::value::Value;

use crate::feature::defs::{BiomeFeatures, FeatureDef, FeatureId, PlacedDef, PlacedId};
use crate::tables::leak;
use crate::tables::processors::Processors;

pub use blocks::{block, block_set, predicate, rule_test};
pub use inline::{inline_converted, inline_feature, inline_feature_def, inline_placed_def, inline_processor_list};
pub use providers::Providers;
pub use placements::heightmap;

use crate::tags::IdSet;

const PLACED: &str = "minecraft:worldgen/placed_feature";

pub struct FeatureTables {
    pub features: Vec<FeatureDef>,
    pub feature_names: Vec<&'static str>,
    pub placed: Vec<PlacedDef>,
    pub placed_names: Vec<&'static str>,
    pub biomes: Vec<BiomeFeatures>,
    pub bone_meal: IdSet<FeatureId>,
}

pub struct Features<'r, 'p> {
    pub(in crate::tables) providers: Providers<'r>,
    processors: &'p mut Processors<'r>,
    feature_ids: HashMap<&'r str, FeatureId>,
    placed_ids: HashMap<&'r str, PlacedId>,
    features: Vec<Option<FeatureDef>>,
    placed: Vec<Option<PlacedDef>>,
}

fn ids(registry: &LoadedRegistry) -> HashMap<&str, u16> {
    registry.entries.iter().enumerate().map(|(index, entry)| (entry.id.as_str(), index as u16)).collect()
}

fn names(registry: &LoadedRegistry) -> Vec<&'static str> {
    registry.entries.iter().map(|entry| leak::text(&entry.id)).collect()
}

pub struct Sources<'r> {
    pub features: &'r LoadedRegistry,
    pub placed: &'r LoadedRegistry,
    pub providers: &'r LoadedRegistry,
    pub biomes: &'r LoadedRegistry,
}

pub fn feature_tables<'r, S>(sources: Sources<'r>, processors: &mut Processors<'r>, extra: impl FnOnce(&mut Features<'r, '_>) -> S) -> (FeatureTables, S) {
    let Sources { features, placed, providers, biomes } = sources;
    let mut builder = Features {
        providers: Providers::new(providers),
        processors,
        feature_ids: ids(features),
        placed_ids: ids(placed),
        features: features.entries.iter().map(|_| None).collect(),
        placed: placed.entries.iter().map(|_| None).collect(),
    };
    for (index, entry) in features.entries.iter().enumerate() {
        builder.features[index] = Some(builder.feature_body(&entry.value));
    }
    for (index, entry) in placed.entries.iter().enumerate() {
        builder.placed[index] = Some(builder.placed_body(&entry.value));
    }
    let biomes = biomes.entries.iter().map(|entry| builder.biome(&entry.id, &entry.value)).collect();
    let bone_meal = biomes::bone_meal_tag();
    let built = extra(&mut builder);
    let tables = FeatureTables {
        features: builder.features.into_iter().map(|feature| feature.expect("every feature is converted")).collect(),
        feature_names: names(features),
        placed: builder.placed.into_iter().map(|placed| placed.expect("every placed feature is converted")).collect(),
        placed_names: names(placed),
        biomes,
        bone_meal,
    };
    (tables, built)
}

impl Features<'_, '_> {
    pub fn feature(&mut self, value: &Value) -> FeatureId {
        match value {
            Value::Reference(id) => *self.feature_ids.get(id.as_str()).unwrap_or_else(|| panic!("the feature {id} is bound")),
            Value::Inline(direct) => {
                let feature = self.feature_body(direct);
                self.features.push(Some(feature));
                (self.features.len() - 1) as FeatureId
            }
            other => panic!("a feature is a reference or inline, not {other:?}"),
        }
    }

    pub fn processor_list(&mut self, value: &Value) -> u16 {
        self.processors.list(value)
    }

    pub fn named_feature(&self, name: &str) -> FeatureId {
        *self.feature_ids.get(name).unwrap_or_else(|| panic!("the feature {name} is loaded"))
    }

    pub fn placed(&mut self, value: &Value) -> PlacedId {
        match value {
            Value::Reference(id) => *self.placed_ids.get(id.as_str()).unwrap_or_else(|| panic!("the placed feature {id} is bound")),
            Value::Inline(direct) => {
                let placed = self.placed_body(direct);
                self.placed.push(Some(placed));
                (self.placed.len() - 1) as PlacedId
            }
            other => panic!("a placed feature is a reference or inline, not {other:?}"),
        }
    }

    pub fn placed_set(&mut self, value: &Value) -> IdSet<PlacedId> {
        match value {
            Value::TagSet(tag) => IdSet::tagged(PLACED, tag, |id| id as PlacedId),
            listed => IdSet::Listed(leak::slice(listed.items().iter().map(|item| self.placed(item)).collect())),
        }
    }

    fn placed_body(&mut self, value: &Value) -> PlacedDef {
        PlacedDef { feature: self.feature(value.at(0)), placement: placements::placement(value.at(1)) }
    }
}
