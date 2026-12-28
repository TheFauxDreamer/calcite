//! Which End a world has (World Weaver's `WorldGeneratorConfigImpl` and `BiomeRepairHelper`). The library keeps the
//! generators a world was made with in a file of its own, and gives a world without that file its own End. Fabric's
//! library does the same to the Nether, which stays as it is here.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use calcite_nbt::{Accounter, Compound, Tag, write_named};
use calcite_registries::LoadedRegistry;
use calcite_world::{Dimension, read_nbt_file};
use flate2::Compression;
use flate2::write::GzEncoder;

use super::config::VERSION;
use crate::world::creation;

const FILE: &str = "wover-generator.nbt";
const REPLACED_FILE: &str = "wover-generator_old.nbt";
const WRITTEN_FILE: &str = "wover-generator_temp.nbt";
const PRESET: &str = "wover:normal";
const END: &str = "minecraft:the_end";
/// Vanilla's layout of the Nether's biomes.
const NETHER_BIOMES: &str = "minecraft:nether";
const NOISE: &str = "minecraft:noise";
const BETTERX: &str = "wover:betterx";
const END_SOURCE: &str = "wover:end_biome_source";
const NETHER_SOURCE: &str = "wover:nether_biome_source";

fn text(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

fn compound<const N: usize>(entries: [(&str, Tag); N]) -> Compound {
    let mut compound = Compound::new();
    for (key, value) in entries {
        compound.insert(key.to_owned(), value);
    }
    compound
}

/// The End of the preset `wover:normal`. What its settings leave out has its default.
fn default_end() -> Compound {
    let source = compound([("type", text(END_SOURCE)), ("config", Tag::Compound(Compound::new())), ("seed", Tag::Long(0))]);
    compound([("type", text(BETTERX)), ("biome_source", Tag::Compound(source)), ("settings", text("minecraft:end"))])
}

fn vanilla_nether(settings: Option<&Tag>) -> Compound {
    let source = compound([("type", text("minecraft:multi_noise")), ("preset", text(NETHER_BIOMES))]);
    let settings = settings.cloned().unwrap_or_else(|| text("minecraft:nether"));
    compound([("type", text(NOISE)), ("biome_source", Tag::Compound(source)), ("settings", settings)])
}

fn source_type(generator: &Compound) -> Option<&str> {
    generator.compound("biome_source").and_then(|source| source.string("type"))
}

/// Whether the End of the library's file is one it holds a world to (`EnforceableChunkGenerator`). A world without the
/// file gets the library's own.
pub fn saved_is_enforced(world_data: &Path) -> bool {
    read(&world_data.join(FILE)).is_none_or(|generators| generators.compound(END).is_some_and(is_enforced))
}

/// The same for a world that is about to be made.
pub fn created_is_enforced(registries: &[LoadedRegistry], level_type: &str) -> bool {
    creation::generator_of(registries, level_type, END).is_some_and(|generator| is_enforced(&generator))
}

fn is_enforced(generator: &Compound) -> bool {
    generator.string("type") == Some(BETTERX)
}

/// Gives the dimensions of a world that loads the generators the library's file has for them. A world that has just been
/// made keeps the generators it was made with.
pub fn enforce(world_data: &Path, is_created: bool, dimensions: &mut [Dimension]) {
    if !super::present() {
        return;
    }
    keep_nether(dimensions);
    let path = world_data.join(FILE);
    let saved = if is_created { None } else { read(&path) };
    let generators = match saved {
        Some(generators) => generators,
        None => {
            let generators = if is_created { generators_of(dimensions) } else { first_generators() };
            if let Err(error) = write(world_data, &generators) {
                crate::log::error(&format!("Failed to save the End's generator settings: {error}"));
            }
            generators
        }
    };
    let Some(reference) = generators.compound(END).filter(|generator| source_type(generator) == Some(END_SOURCE)) else {
        return;
    };
    let Some(end) = dimensions.iter_mut().find(|dimension| dimension.name == END) else {
        return;
    };
    let mut generator = reference.clone();
    // The terrain's shape stays what the world has.
    if [NOISE, BETTERX].contains(&end.generator.as_str())
        && let Some(settings) = end.stem.compound("generator").and_then(|generator| generator.get("settings"))
    {
        generator.insert("settings".to_owned(), settings.clone());
    }
    replace_generator(end, generator);
}

/// Gives a Nether that is the library's vanilla's layout.
fn keep_nether(dimensions: &mut [Dimension]) {
    for dimension in dimensions {
        let Some(generator) = dimension.stem.compound("generator").filter(|generator| source_type(generator) == Some(NETHER_SOURCE)) else {
            continue;
        };
        replace_generator(dimension, vanilla_nether(generator.get("settings")));
    }
}

/// Gives the library's End in a world's settings the world's seed (`WoverBiomeSource.setSeed`), which Fabric saves with it.
pub fn seed_sources(dimensions: &mut [Dimension], seed: i64) {
    for dimension in dimensions {
        let Some(mut generator) = dimension.stem.compound("generator").filter(|generator| source_type(generator) == Some(END_SOURCE)).cloned() else {
            continue;
        };
        if let Some(Tag::Compound(source)) = generator.get_mut("biome_source") {
            source.insert("seed".to_owned(), Tag::Long(seed));
        }
        replace_generator(dimension, generator);
    }
}

fn replace_generator(dimension: &mut Dimension, generator: Compound) {
    let mut stem = dimension.stem.clone();
    stem.insert("generator".to_owned(), Tag::Compound(generator));
    if let Some(replaced) = Dimension::from_stem(&dimension.name, &stem) {
        *dimension = replaced;
    }
}

fn generators_of(dimensions: &[Dimension]) -> Compound {
    let mut generators = Compound::new();
    for dimension in dimensions {
        if let Some(generator) = dimension.stem.compound("generator") {
            generators.insert(dimension.name.clone(), Tag::Compound(generator.clone()));
        }
    }
    generators
}

/// What the file has for a world from before the mod: the library's preset, whatever the world's own generators are.
fn first_generators() -> Compound {
    let Some(mut dimensions) = creation::preset_dimensions(PRESET) else {
        return compound([(END, Tag::Compound(default_end()))]);
    };
    keep_nether(&mut dimensions);
    generators_of(&dimensions)
}

fn read(path: &Path) -> Option<Compound> {
    let root = read_nbt_file(path, Accounter::unlimited()).ok().flatten()?;
    root.compound("preset")?.compound("dimensions").cloned()
}

fn write(world_data: &Path, generators: &Compound) -> io::Result<()> {
    let preset = compound([("dimensions", Tag::Compound(generators.clone()))]);
    let root = compound([("create_version", text(VERSION)), ("modify_version", text(VERSION)), ("preset", Tag::Compound(preset))]);
    let mut raw = Vec::new();
    write_named(&root.into_java_order(), &mut raw);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw)?;
    fs::create_dir_all(world_data)?;
    let path = world_data.join(FILE);
    let written = world_data.join(WRITTEN_FILE);
    fs::write(&written, encoder.finish()?)?;
    if path.exists() {
        fs::rename(&path, world_data.join(REPLACED_FILE))?;
    }
    fs::rename(written, path)
}
