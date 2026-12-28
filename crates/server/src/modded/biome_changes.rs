//! Changes to the loaded biome registry, which mods' biome modifications are made of.

use calcite_registries::value::Value;

const NATURAL_MOB_SPAWNS: &str = "minecraft:gameplay/natural_mob_spawns";
const OVERLAY: &str = "overlay";
/// The biome record's attributes, and its generation settings' features (`codecs::biome::BIOME`).
const ATTRIBUTES: usize = 1;
const GENERATION: usize = 3;
const FEATURES: usize = 1;

/// The mobs that spawn in a biome, each category's name with its list of spawners: what the biome sets, or what it lays
/// over the dimension's.
pub fn spawners(biome: &Value) -> Option<&[(Value, Value)]> {
    let Value::Map(entries) = biome.field(ATTRIBUTES)? else {
        panic!("a biome's attributes decode to a map");
    };
    let (_, attribute) = entries.iter().find(|(name, _)| name.text() == NATURAL_MOB_SPAWNS)?;
    let settings = match attribute {
        Value::First(settings) => settings.as_ref(),
        Value::Second(full) if full.at(0).text() == OVERLAY => full.at(1),
        other => panic!("natural mob spawns decode to an override or an overlay, not {other:?}"),
    };
    match settings.at(0) {
        Value::Map(categories) => Some(categories),
        other => panic!("spawn settings hold their categories in a map, not {other:?}"),
    }
}

/// Adds spawners after a category's others. A biome without spawn settings gets its own.
pub fn add_spawners(biome: &mut Value, category: &str, added: impl IntoIterator<Item = Value>) {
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
    match categories.iter_mut().find(|(name, _)| name.text() == category) {
        Some((_, Value::List(spawners))) => spawners.extend(added),
        Some((_, other)) => panic!("a spawn category holds a list, not {other:?}"),
        None => categories.push((Value::String(category.to_owned()), Value::List(added.into_iter().collect()))),
    }
}

/// The biome's placed features by generation step (`codecs::features::PLACED_STEP`).
pub fn features(biome: &Value) -> &[Value] {
    biome.at(GENERATION).at(FEATURES).items()
}

/// Adds placed features to a step, with empty steps added up to it: at an index, or after the step's others.
pub fn add_features(biome: &mut Value, step: usize, at: Option<usize>, added: impl IntoIterator<Item = Value>) {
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
        Value::List(features) | Value::Direct(features) => {
            let at = at.unwrap_or(features.len());
            features.splice(at..at, added);
        }
        other => panic!("a feature step decodes to a list, not {other:?}"),
    }
}
