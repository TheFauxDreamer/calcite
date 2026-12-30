use calcite_data::identifier;
use calcite_nbt::{Compound, Tag};
use calcite_registries::codecs::presets::LEVEL_STEM;
use calcite_registries::value::Value;
use calcite_registries::{LoadedRegistry, elements, encode};
use calcite_world::Dimension;

use super::flat_settings;
use crate::log;

const PRESETS: &str = "minecraft:worldgen/world_preset";
const NORMAL: &str = "minecraft:normal";
const FLAT: &str = "minecraft:flat";
const OVERWORLD: &str = "minecraft:overworld";
const PACK_DIMENSIONS: &str = "minecraft:dimension";
const LEGACY_NAMES: [(&str, &str); 2] = [("default", NORMAL), ("largebiomes", "minecraft:large_biomes")];

fn preset(id: &str) -> Option<&'static (String, Value)> {
    elements(PRESETS).iter().find(|(name, _)| name == id)
}

fn requested_id(level_type: &str) -> Option<String> {
    identifier::parse(level_type).or_else(|| LEGACY_NAMES.iter().find(|(legacy, _)| *legacy == level_type).map(|(_, id)| (*id).to_owned()))
}

fn requested(level_type: &str) -> Option<&'static (String, Value)> {
    preset(&requested_id(level_type)?)
}

/// The generator a new world of this type gets for a dimension, for code that runs before the registries are installed.
pub fn generator_of(registries: &[LoadedRegistry], level_type: &str, dimension: &str) -> Option<Compound> {
    let presets = &registries.iter().find(|registry| registry.data.name == PRESETS)?.entries;
    let named = |id: &str| presets.iter().find(|entry| entry.id == id);
    let preset = requested_id(level_type).and_then(|id| named(&id)).or_else(|| named(NORMAL)).or_else(|| presets.first())?;
    let Value::Map(stems) = preset.value.at(0) else {
        return None;
    };
    let (_, stem) = stems.iter().find(|(name, _)| name.text() == dimension)?;
    stem_compound(dimension, stem).ok()?.compound("generator").cloned()
}

pub fn dimensions(level_type: &str, generator_settings: &str, thread: &str) -> Result<Vec<Dimension>, String> {
    let default = preset(NORMAL).or_else(|| elements(PRESETS).first()).ok_or("Invalid datapack contents: can't find default preset")?;
    let (id, preset) = requested(level_type).unwrap_or_else(|| {
        log::warn_from(thread, &format!("Failed to parse level-type {level_type}, defaulting to {}", default.0));
        default
    });
    let flat = if id == FLAT { flat_settings::parse(generator_settings, thread) } else { None };
    let Value::Map(stems) = preset.at(0) else {
        return Err(format!("{id} has no dimensions"));
    };
    stems
        .iter()
        .map(|(name, stem)| {
            let mut stem = stem_compound(name.text(), stem)?;
            if name.text() == OVERWORLD
                && let Some(settings) = &flat
            {
                stem.insert("generator".to_owned(), Tag::Compound(flat_generator(settings.clone())));
            }
            Dimension::from_stem(name.text(), &stem).ok_or_else(|| format!("{id}'s dimension {} is invalid", name.text()))
        })
        .collect()
}

/// The dimensions of a preset, if there is one with this id.
pub fn preset_dimensions(id: &str) -> Option<Vec<Dimension>> {
    let Value::Map(stems) = preset(id)?.1.at(0) else {
        return None;
    };
    stems.iter().map(|(name, stem)| Dimension::from_stem(name.text(), &stem_compound(name.text(), stem).ok()?)).collect()
}

fn stem_compound(name: &str, stem: &Value) -> Result<Compound, String> {
    match encode(&LEVEL_STEM, stem) {
        Tag::Compound(stem) => Ok(stem),
        _ => Err(format!("dimension {name} is not an object")),
    }
}

pub fn pack_dimensions() -> Result<Vec<Dimension>, String> {
    let mut pack = Vec::new();
    for (name, stem) in elements(PACK_DIMENSIONS) {
        let stem = stem_compound(name, stem)?;
        pack.push(Dimension::from_stem(name, &stem).ok_or_else(|| format!("dimension {name} is invalid"))?);
    }
    Ok(pack)
}

pub fn baked(saved: &[Dimension]) -> Result<Vec<Dimension>, String> {
    let pack = pack_dimensions()?;
    let mut names: Vec<&str> = Vec::new();
    for dimension in saved.iter().chain(&pack) {
        if !names.contains(&dimension.name.as_str()) {
            names.push(&dimension.name);
        }
    }
    names.sort_by_key(|name| *name != OVERWORLD);
    Ok(names
        .iter()
        .filter_map(|name| pack.iter().chain(saved).find(|dimension| dimension.name == *name).cloned())
        .collect())
}

fn flat_generator(settings: Compound) -> Compound {
    let mut generator = Compound::new();
    generator.insert("type".to_owned(), Tag::String(FLAT.to_owned()));
    generator.insert("settings".to_owned(), Tag::Compound(settings));
    generator
}
