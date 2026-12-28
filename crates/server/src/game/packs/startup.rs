use std::path::Path;

use calcite_registries::{KnownPack, LoadedRegistry};
use calcite_world::LevelData;

use super::Resources;
use super::registry_load::RegistryErrors;
use super::selection::Packs;
use super::world_registries::{KnownPackNames, known_pack, load_world_registries};
use crate::config::Configuration;
use crate::game::WORKER_THREAD;
use crate::log;
use crate::options::Options;
use crate::properties::ServerProperties;
use crate::world::creation;
use crate::world::validation::DirectoryValidator;

use crate::log::MAIN_THREAD;
const EXECUTION_EXCEPTION: &str = "java.util.concurrent.ExecutionException";
pub const LOAD_FAILED: &str = "Failed to load datapacks, can't proceed with server load. You can either fix your datapacks or reset to vanilla with --safeMode";

pub struct StartupPacks {
    pub packs: Packs,
    pub world: Vec<LoadedRegistry>,
    pub offered: Vec<KnownPack>,
}

pub fn load_failure(errors: &RegistryErrors) -> String {
    failure_with(LOAD_FAILED, errors)
}

pub fn failure_with(headline: &str, errors: &RegistryErrors) -> String {
    let exception = errors.exception();
    let mut lines = vec![headline.to_owned(), format!("{EXECUTION_EXCEPTION}: {}", exception[0])];
    lines.extend(exception.into_iter().map(|line| format!("Caused by: {line}")));
    lines.join("\n")
}

pub fn select_startup_packs((world_dir, validator): (&Path, DirectoryValidator), has_world_data: bool, properties: &ServerProperties, (options, configuration): (&Options, &Configuration)) -> Option<StartupPacks> {
    let stored = if has_world_data { LevelData::load(world_dir).ok() } else { None };
    let lists = match &stored {
        Some(data) => data.data_packs.clone(),
        None => Some(creation::initial_packs(properties, options.has("demo"))),
    };
    let features = stored.as_ref().and_then(|data| data.enabled_features.clone());
    let packs = Packs::configure((world_dir, validator), lists.as_ref(), features.as_deref(), (!has_world_data, options.has("safeMode")));
    let origin = if has_world_data {
        WorldOrigin::Saved(world_dir)
    } else {
        WorldOrigin::New(if options.has("demo") { creation::DEMO_PRESET } else { &properties.level_type })
    };
    match load_startup_registries(packs, configuration, origin) {
        Ok(startup_packs) => Some(startup_packs),
        Err(errors) => {
            log::warn_from(MAIN_THREAD, &load_failure(&errors));
            None
        }
    }
}

/// Each biome tag's members, as indices into the loaded biome registry, for mods' biome selectors, which run before
/// the tags load with the rest of the data. Problems are reported when the tags load.
fn mod_biome_tags(resources: &Resources, world: &[calcite_registries::LoadedRegistry]) -> std::collections::HashMap<String, Vec<usize>> {
    let biomes = crate::modded::friendsandfoes::biomes::BIOMES;
    let Some(registry) = world.iter().find(|registry| registry.data.name == biomes) else {
        return std::collections::HashMap::new();
    };
    let builders = super::tags::load_tags(resources, &super::tags::tags_dir(biomes), WORKER_THREAD);
    super::tags::build_tags_reporting(&builders, |id, _| registry.entries.iter().position(|entry| entry.id == id), |_| {})
}

/// The world the registries are loaded for: one in a folder, or a new one of a level type.
pub enum WorldOrigin<'a> {
    Saved(&'a Path),
    New(&'a str),
}

pub fn load_startup_registries(packs: Packs, configuration: &Configuration, origin: WorldOrigin) -> Result<StartupPacks, RegistryErrors> {
    let names = KnownPackNames { namespace: configuration.known_pack_namespace.clone(), core: configuration.known_pack_id.clone() };
    let selected = packs.repository.selected();
    let resources = Resources::open(&selected, Some(MAIN_THREAD));
    let mut world = match load_world_registries(&resources, &selected, &names, WORKER_THREAD) {
        Ok(world) => world,
        Err(mut errors) => {
            errors.log(WORKER_THREAD);
            return Err(errors);
        }
    };
    if crate::modded::friendsandfoes::present() {
        let biome_tags = mod_biome_tags(&resources, &world);
        crate::modded::friendsandfoes::biomes::modify(&mut world, &biome_tags);
        crate::modded::friendsandfoes::villages::modify(&mut world);
    }
    if crate::modded::betterend::present() {
        use crate::modded::betterend::{end_generator, end_tags};
        let is_enforced = match origin {
            WorldOrigin::Saved(dir) => end_generator::saved_is_enforced(&dir.join(creation::DATA_FOLDER)),
            WorldOrigin::New(level_type) => end_generator::created_is_enforced(&world, level_type),
        };
        let biome_tags = mod_biome_tags(&resources, &world);
        end_tags::prepare(&mut world, biome_tags, is_enforced);
    }
    calcite_registries::install(&world);
    let offered = selected.iter().filter_map(|pack| known_pack(pack, &names)).collect();
    Ok(StartupPacks { packs, world, offered })
}
