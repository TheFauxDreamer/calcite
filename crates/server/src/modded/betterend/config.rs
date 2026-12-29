//! `config/betterend/generator.json` (`GeneratorConfig`, `GeneratorOptions`), read once at startup.

use std::path::Path;
use std::sync::OnceLock;

use calcite_java::json::JsonElement;
use calcite_worldgen::wover_end::{IslandOptions, LayerOptions};

use crate::modded::wunder_config::{ConfigFile, flag_of, float_of, int_of, number};

pub const VERSION: &str = "26.401.4";
const FOLDER: &str = "betterend";
const FILE: &str = "generator";
const STRUCTURE: &str = "structure";
const GENERATOR: &str = "generator";
const LAYERS: &str = "generator.layers";
const LAYER_NAMES: [&str; 3] = ["big_islands", "medium_islands", "small_islands"];
const ENTITY: &str = "entity";
const SPAWN: &str = "entity.spawn";
const COSMETIC: &str = "cosmetic";
const END_TYPE: &str = "minecraft:the_end";

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub islands: IslandOptions,
    pub obsidian_platform: bool,
    pub has_portal: bool,
    pub replace_portal: bool,
    pub has_pillars: bool,
    pub replace_pillars: bool,
    pub end_city_fail_chance: i32,
    pub dragon_fights: bool,
    /// Where players arrive in the End, if not where vanilla puts them.
    pub spawn: Option<[i32; 3]>,
    pub gives_guide_book: bool,
    pub changes_chorus_plants: bool,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

pub fn config() -> &'static Config {
    CONFIG.get_or_init(|| Config::of(&mut ConfigFile::load(Path::new("."), FOLDER, FILE, VERSION)))
}

/// The settings, if the mod is there to follow them.
pub fn changed() -> Option<&'static Config> {
    super::present().then(config)
}

/// `ServerLevelMixin.be_hasEnderDragonFight`: whether a dimension of this type may have its dragon.
pub fn allows_dragon_fight(dimension_type: &str) -> bool {
    changed().is_none_or(|config| config.dragon_fights) || dimension_type != END_TYPE
}

fn object<const N: usize>(members: [(&str, JsonElement); N]) -> JsonElement {
    JsonElement::Object(members.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
}

fn layer_json(layer: &LayerOptions) -> JsonElement {
    object([
        ("distance", number(layer.distance)),
        ("scale", number(layer.scale)),
        ("average_height", number(layer.average_height)),
        ("height_variation", number(layer.height_variation)),
        ("coverage", number(layer.coverage)),
        ("contains_central_island", JsonElement::Bool(layer.has_middle_island)),
    ])
}

fn read_layer(value: &JsonElement) -> Option<LayerOptions> {
    let float = |key: &str| float_of(value.get(key)?);
    Some(LayerOptions {
        distance: float("distance")?,
        scale: float("scale")?,
        average_height: float("average_height")?,
        height_variation: float("height_variation")?,
        coverage: float("coverage")?,
        has_middle_island: flag_of(value.get("contains_central_island")?)?,
    })
}

fn point_json([x, y, z]: [i32; 3]) -> JsonElement {
    let number = |value: i32| JsonElement::Number(value.to_string());
    object([("x", number(x)), ("y", number(y)), ("z", number(z))])
}

fn read_point(value: &JsonElement) -> Option<[i32; 3]> {
    let int = |key: &str| int_of(value.get(key)?);
    Some([int("x")?, int("y")?, int("z")?])
}

impl Config {
    /// In the order the mod reads them, which is the order it writes them in.
    fn of(file: &mut ConfigFile) -> Config {
        let has_middle_island = file.flag(STRUCTURE, "generate_central_island", true);
        let obsidian_platform = file.flag(STRUCTURE, "generate_obsidian_platform", true);
        let has_portal = file.flag(STRUCTURE, "has_portal", true);
        let replace_portal = file.flag(STRUCTURE, "replace_portal", true);
        let has_pillars = file.flag(STRUCTURE, "has_pillars", true);
        let replace_pillars = file.flag(STRUCTURE, "replace_pillars", true);
        // The mod reads this one and uses it nowhere.
        file.int(STRUCTURE, "biome_size_caves", 32, [1, 8192]);
        let end_city_fail_chance = file.int(STRUCTURE, "end_city_fail_chance", 1, [1, 50]);
        let places_biomes = file.flag(GENERATOR, "use_new_generator", true);
        let default = IslandOptions::DEFAULT;
        let layers = std::array::from_fn(|index| file.value(LAYERS, LAYER_NAMES[index], layer_json(&default.layers[index]), read_layer));
        let dragon_fights = file.flag(ENTITY, "has_dragon_fights", true);
        let has_spawn = file.flag(SPAWN, "has_spawn", false);
        let gives_guide_book = file.flag(ENTITY, "give_guide_book", true);
        let spawn = file.value(SPAWN, "point", point_json([20, 65, 0]), read_point);
        let changes_chorus_plants = file.flag(COSMETIC, "change_chorus_plant", true);
        Config {
            islands: IslandOptions { layers, has_middle_island, places_biomes },
            obsidian_platform,
            has_portal,
            replace_portal,
            has_pillars,
            replace_pillars,
            end_city_fail_chance,
            dragon_fights,
            spawn: has_spawn.then_some(spawn),
            gives_guide_book,
            changes_chorus_plants,
        }
    }
}

/// `Configs.saveConfigs`, under the server folder.
pub fn load(root: &Path) {
    let mut file = ConfigFile::load(root, FOLDER, FILE, VERSION);
    let config = Config::of(&mut file);
    file.save();
    if config.islands.places_biomes {
        calcite_structures::thin_out_end_cities(config.end_city_fail_chance);
    }
    if !config.obsidian_platform || config.spawn.is_some() {
        calcite_worldgen::feature::move_platform(config.spawn.filter(|_| config.obsidian_platform));
    }
    if super::present() {
        calcite_worldgen::feature::change_end(calcite_worldgen::feature::EndChanges {
            pillars: config.has_pillars,
            replaces_pillars: config.replace_pillars,
            portal: config.has_portal,
            replaces_portal: config.replace_portal,
        });
    }
    CONFIG.set(config).expect("the settings are read once, before anything uses them");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_has_the_mods_defaults() {
        let root = std::env::temp_dir().join(format!("calcite-betterend-config-{}", std::process::id()));
        let mut file = ConfigFile::load(&root, FOLDER, FILE, VERSION);
        let config = Config::of(&mut file);
        assert_eq!(config.islands, IslandOptions::DEFAULT);
        assert_eq!((config.spawn, config.end_city_fail_chance), (None, 1));
        file.save();
        let written = std::fs::read_to_string(root.join("config/betterend/generator.json")).expect("the file is written");
        std::fs::remove_dir_all(&root).expect("removable");
        let modpack = calcite_vanilla::modpack_dir().and_then(|modpack| std::fs::read_to_string(modpack.join("server/config/betterend/generator.json")).ok());
        if let Some(fabric) = modpack {
            assert_eq!(written, fabric);
        }
    }
}
