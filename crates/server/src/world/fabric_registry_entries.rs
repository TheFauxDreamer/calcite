//! Fabric API's `data/fabric/registry_entries.dat` (`RegistryCustomContentState.writeIfNeeded`): at startup a Fabric
//! server writes the modded entries of its registries into the world, and warns on a later start when entries a world
//! used have gone. A modpack build writes the same file, as the Fabric server wrote it for the same mods, so a world
//! moved back to Fabric carries it. Other builds write nothing.

use std::fs;
use std::path::Path;

use crate::log;

const FOLDER: &str = "data/fabric";
const FILE: &str = "registry_entries.dat";
const TEMPORARY: &str = "registry_entries.dat_tmp";

pub fn write(world_dir: &Path) {
    let Some(bytes) = calcite_data::fabric_registry_entries() else {
        return;
    };
    let folder = world_dir.join(FOLDER);
    let written = fs::create_dir_all(&folder)
        .and_then(|()| fs::write(folder.join(TEMPORARY), bytes))
        .and_then(|()| fs::rename(folder.join(TEMPORARY), folder.join(FILE)));
    if let Err(error) = written {
        log::error_from(log::MAIN_THREAD, &format!("Failed to write the registry entries file!\n{error}"));
    }
}
