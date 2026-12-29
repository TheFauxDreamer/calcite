//! World Weaver's End biome source (`WoverEndBiomeSource`), which Better End's biomes are laid out by: vanilla's five
//! regions, each with a map of its own that shares its space out among the region's biomes, and caves under the land.

mod hex;
mod islands;
mod picker;
mod square;

use std::collections::HashMap;
use std::fmt;

use calcite_data::BlockState;
use calcite_nbt::{Compound, Tag};
use calcite_registries::LoadedRegistry;
use calcite_registries::codecs::block_states::state;
use calcite_registries::codecs::betterend::{BIOME_DATA, BIOME_DATA_ENTRY, BiomeData};
use calcite_registries::value::Value;

use crate::biome::{Biome, biome, biome_name, biome_names};
use crate::biome_manager::obfuscate_seed;
use crate::carver::EndCaves;
use crate::noise::OpenSimplexNoise;
use hex::HexMap;
use islands::Islands;
pub use islands::{IslandOptions, LayerOptions};
use picker::{Pick, Picker};
use square::SquareMap;

const CENTER: &str = "wunder:is_end/center";
const BARRENS: &str = "wunder:is_end/barrens";
const SMALL_ISLANDS: &str = "wunder:is_end/small_island";
const HIGHLANDS: &str = "wunder:is_end/highland";
const MIDLANDS: &str = "wunder:is_end/midland";
const END: &str = "minecraft:is_end";
const CAVES: &str = "betterend:is_end_cave";

const MIDLANDS_FROM: f64 = -0.0625;
const ISLANDS_BELOW: f64 = -0.21875;

const CAVE_JITTER_SEED: i64 = 13_270_549;
const CAVE_REGION_SEED: i64 = 3_395_197_566;
const CAVE_JITTER_SCALE: f64 = 0.03;
const CAVE_REGION_SCALE: f64 = 0.004;
const CAVE_REGION_ABOVE: f64 = 0.1;

const LARGEST_BIOME: i32 = 8192;
const HIGHEST_CAVES: i32 = 256;
const LARGEST_JITTER: i32 = 16;

/// Better End's kinds of cave biome (`EndCaveBiome`), by what they do to a cave's walls and ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaveKind {
    Plain,
    LushAurora,
    Jade,
}

fn cave_kind(data_type: &str) -> Option<CaveKind> {
    match data_type.strip_prefix("betterend:")? {
        "lush_aurora_cave_biome" => Some(CaveKind::LushAurora),
        "jade_cave_biome" => Some(CaveKind::Jade),
        other => other.ends_with("cave_biome").then_some(CaveKind::Plain),
    }
}

/// What World Weaver knows of a biome beyond the biome itself (`wover:worldgen/biome_data`).
#[derive(Clone, Debug, PartialEq)]
pub struct EndBiomeData {
    pub biome: Biome,
    pub gen_chance: f32,
    pub edge_size: i32,
    pub edge: Option<Biome>,
    pub parent: Option<Biome>,
    pub intended_placement: Option<String>,
    pub has_caves: bool,
    /// How rough the islands' tops are, for a biome the library made.
    pub terrain_height: Option<f32>,
    /// The blocks its ground has at the top and under it (`SurfaceMaterialProvider`).
    pub surface: Option<[BlockState; 2]>,
    pub cave: Option<CaveKind>,
    /// Whether the biome has no data file, which `BiomeData.tempOf` makes up for.
    pub made_up: bool,
}

impl EndBiomeData {
    pub fn made_up(biome: Biome) -> EndBiomeData {
        EndBiomeData {
            biome,
            gen_chance: 1.0,
            edge_size: 0,
            edge: None,
            parent: None,
            intended_placement: None,
            has_caves: true,
            terrain_height: None,
            surface: None,
            cave: None,
            made_up: true,
        }
    }
}

/// Every entry of the biome data registry, for biomes there are.
pub fn biome_data(registries: &[LoadedRegistry]) -> Vec<EndBiomeData> {
    let Some(registry) = registries.iter().find(|registry| registry.data.name == BIOME_DATA) else {
        return Vec::new();
    };
    let named = |name: Option<&str>| name.filter(|name| biome_names().contains(name)).map(biome);
    let entry = |value: &Value| {
        let data = BiomeData::of(value);
        Some(EndBiomeData {
            biome: named(Some(data.biome()))?,
            gen_chance: data.gen_chance(),
            edge_size: data.edge_size(),
            edge: named(data.edge()),
            parent: named(data.parent()),
            intended_placement: data.intended_placement().map(str::to_owned),
            has_caves: data.has_caves().unwrap_or(true),
            terrain_height: data.terrain_height(),
            surface: match data.surface() {
                Some([top, under, _]) => Some([state(top), state(under)]),
                None => data.is_end_biome().then(|| [crate::state!("minecraft:end_stone"); 2]),
            },
            cave: cave_kind(BIOME_DATA_ENTRY.case_name(value.case().0)),
            made_up: false,
        })
    };
    registry.entries.iter().filter_map(|registered| entry(&registered.value)).collect()
}

/// `WoverEndConfig`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndConfig {
    pub hex: bool,
    /// Whether the End is Better End's own floating islands (`paulevs`) rather than vanilla's.
    pub island_layers: bool,
    pub with_void_biomes: bool,
    pub inner_void_radius_squared: i32,
    pub center_size: i32,
    pub void_size: i32,
    pub land_size: i32,
    pub barrens_size: i32,
    pub cave_size: i32,
    pub cave_top_y: i32,
    pub cave_top_jitter: i32,
}

impl EndConfig {
    pub const DEFAULT: EndConfig = EndConfig {
        hex: true,
        island_layers: false,
        with_void_biomes: true,
        inner_void_radius_squared: 1_048_576,
        center_size: 256,
        void_size: 256,
        land_size: 256,
        barrens_size: 256,
        cave_size: 128,
        cave_top_y: 48,
        cave_top_jitter: 8,
    };

    pub fn read(config: Option<&Compound>) -> EndConfig {
        let default = EndConfig::DEFAULT;
        let Some(config) = config else {
            return default;
        };
        let int = |name: &str, fallback: i32| config.get(name).and_then(Tag::int_value).unwrap_or(fallback);
        let size = |name: &str, fallback: i32| int(name, fallback).clamp(1, LARGEST_BIOME);
        EndConfig {
            hex: config.string("map_type").is_none_or(|kind| kind != "square"),
            island_layers: config.string("generator_version") == Some("paulevs"),
            with_void_biomes: int("with_void_biomes", i32::from(default.with_void_biomes)) != 0,
            inner_void_radius_squared: int("inner_void_radius_squared", default.inner_void_radius_squared),
            center_size: size("center_biomes_size", default.center_size),
            void_size: size("void_biomes_size", default.void_size),
            land_size: size("land_biomes_size", default.land_size),
            barrens_size: size("barrens_biomes_size", default.barrens_size),
            cave_size: size("cave_biomes_size", default.cave_size),
            cave_top_y: int("cave_biomes_top_y", default.cave_top_y).clamp(0, HIGHEST_CAVES),
            cave_top_jitter: int("cave_biomes_top_jitter", default.cave_top_jitter).clamp(0, LARGEST_JITTER),
        }
    }
}

/// How a region shares its space out among its biomes (`BiomeMap`).
enum BiomeMap {
    Hex(HexMap),
    Square(SquareMap),
}

impl BiomeMap {
    fn new(config: &EndConfig, seed: i64, size: i32, picker: Picker) -> BiomeMap {
        if config.hex { BiomeMap::Hex(HexMap::new(seed, size, picker)) } else { BiomeMap::Square(SquareMap::new(seed, size, picker)) }
    }

    fn at(&self, x: i32, z: i32) -> &Pick {
        let (x, z) = (f64::from(x), f64::from(z));
        match self {
            BiomeMap::Hex(map) => map.at(x, z),
            BiomeMap::Square(map) => map.at(x, z),
        }
    }
}

enum Suggested {
    Center,
    Barrens,
    Void,
    Land,
}

/// The grid the islands' densities are sampled on (`IslandTerrainDensityFunction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IslandShape {
    /// Across, and up.
    pub cell_size: [i32; 2],
    pub min_y: i32,
    pub height: i32,
}

impl IslandShape {
    pub fn cell_count(&self) -> i32 {
        (self.height / self.cell_size[1] + 1).max(1)
    }

    pub fn cell_of(&self, y: i32) -> i32 {
        (y - self.min_y).div_euclid(self.cell_size[1]).clamp(0, self.cell_count() - 1)
    }
}

struct Caves {
    map: BiomeMap,
    jitter: OpenSimplexNoise,
    region: OpenSimplexNoise,
}

pub struct WoverEnd {
    config: EndConfig,
    center: BiomeMap,
    barrens: BiomeMap,
    void: BiomeMap,
    land: BiomeMap,
    caves: Option<Caves>,
    possible: Vec<Biome>,
    carving: EndCaves,
    /// Set up whether or not the terrain is made of them: Better End's small islands are only placed where these have none.
    islands: Islands,
    max_height: i32,
    terrain_heights: HashMap<Biome, f32>,
}

impl fmt::Debug for WoverEnd {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("WoverEnd").field("config", &self.config).finish_non_exhaustive()
    }
}

struct Region {
    tag: &'static str,
    picker: usize,
}

impl WoverEnd {
    /// `tagged` gives the biomes of a tag, `data` is every entry of `wover:worldgen/biome_data`, `max_height` how high the
    /// noise settings let the terrain be.
    pub fn new(
        seed: i64,
        config: EndConfig,
        tagged: &dyn Fn(&str) -> Vec<Biome>,
        data: &[EndBiomeData],
        (options, max_height): (&IslandOptions, i32),
    ) -> WoverEnd {
        const CENTER_PICKER: usize = 0;
        const BARRENS_PICKER: usize = 1;
        const VOID_PICKER: usize = 2;
        const LAND_PICKER: usize = 3;
        const CAVE_PICKER: usize = 4;
        let mut pickers = vec![
            Picker::new(biome("minecraft:the_end")),
            Picker::new(biome("minecraft:end_barrens")),
            Picker::new(biome("minecraft:small_end_islands")),
            Picker::new(biome("minecraft:end_highlands")),
        ];
        let mut regions = Vec::new();
        let caves = crate::biome::biome_names().contains(&"betterend:empty_end_cave");
        if caves {
            pickers.push(Picker::new(biome("betterend:empty_end_cave")));
            regions.push(Region { tag: CAVES, picker: CAVE_PICKER });
        }
        regions.extend([
            Region { tag: CENTER, picker: CENTER_PICKER },
            Region { tag: BARRENS, picker: BARRENS_PICKER },
            Region { tag: SMALL_ISLANDS, picker: VOID_PICKER },
            Region { tag: HIGHLANDS, picker: LAND_PICKER },
            Region { tag: MIDLANDS, picker: LAND_PICKER },
            Region { tag: END, picker: LAND_PICKER },
        ]);
        let possible = populate(&regions, &mut pickers, tagged, data);
        // Each region rebuilds its picker, so one that serves several adds its sub-biomes as many times.
        for region in &regions {
            pickers[region.picker].rebuild(data);
        }
        if caves {
            pickers[CAVE_PICKER].rebuild(data);
        }
        pickers[BARRENS_PICKER].add(&data_of(data, biome("minecraft:end_barrens")), data);
        pickers[BARRENS_PICKER].rebuild(data);
        let source = |index: usize| if pickers[index].is_empty() { None } else { Some(pickers[index].clone()) };
        let land = pickers[LAND_PICKER].clone();
        let barrens = source(BARRENS_PICKER).unwrap_or_else(|| land.clone());
        let void = source(VOID_PICKER).unwrap_or_else(|| barrens.clone());
        let center = source(CENTER_PICKER).unwrap_or_else(|| {
            let mut center = pickers[CENTER_PICKER].clone();
            center.add(&data_of(data, biome("minecraft:the_end")), data);
            center.rebuild(data);
            if center.is_empty() { land.clone() } else { center }
        });
        WoverEnd {
            config,
            center: BiomeMap::new(&config, seed, config.center_size, center),
            barrens: BiomeMap::new(&config, seed, config.barrens_size, barrens),
            void: BiomeMap::new(&config, seed, config.void_size, void),
            land: BiomeMap::new(&config, seed, config.land_size, land),
            caves: caves.then(|| Caves {
                map: BiomeMap::new(&config, seed, config.cave_size, pickers[CAVE_PICKER].clone()),
                jitter: OpenSimplexNoise::new(seed ^ CAVE_JITTER_SEED),
                region: OpenSimplexNoise::new(seed ^ CAVE_REGION_SEED),
            }),
            possible,
            carving: EndCaves::new(obfuscate_seed(seed), config.cave_top_y),
            islands: Islands::new(obfuscate_seed(seed), options, config.center_size, config.inner_void_radius_squared),
            max_height,
            terrain_heights: data.iter().filter_map(|entry| Some((entry.biome, entry.terrain_height?))).collect(),
        }
    }

    pub fn possible_biomes(&self) -> &[Biome] {
        &self.possible
    }

    pub(crate) fn carving(&self) -> &EndCaves {
        &self.carving
    }

    pub fn has_islands(&self) -> bool {
        self.config.island_layers
    }

    /// `TerrainGenerator.isLand`, for a column of biomes in a world of some height.
    pub fn is_land(&self, x: i32, z: i32, max_height: i32) -> bool {
        self.islands.is_land(x, z, max_height)
    }

    /// The land biome of a column, wherever there is land.
    pub fn land_at(&self, x: i32, z: i32) -> Biome {
        self.land.at(x, z).biome
    }

    /// `erosion` samples vanilla's islands at a block.
    pub(crate) fn at(&self, erosion: &mut dyn FnMut([i32; 3]) -> f32, quart: [i32; 3]) -> Biome {
        let [x, y, z] = quart.map(|quart| quart.wrapping_shl(2));
        let radius = self.config.inner_void_radius_squared;
        let distance = if x.wrapping_abs().wrapping_add(z.wrapping_abs()) > radius {
            i64::from(radius) + 1
        } else {
            i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z)
        };
        let in_center = distance <= i64::from(radius);
        // `EndLandBiomeDecider.suggestType` for the first branch.
        let region = if self.config.island_layers && self.islands.places_biomes {
            match (self.islands.is_land(quart[0], quart[2], self.max_height), in_center) {
                (true, true) => Suggested::Center,
                (true, false) => Suggested::Land,
                (false, true) => Suggested::Barrens,
                (false, false) => Suggested::Void,
            }
        } else if in_center {
            Suggested::Center
        } else {
            let middle = |block: i32| (block >> 4).wrapping_mul(2).wrapping_add(1).wrapping_mul(8);
            let height = f64::from(erosion([middle(x), y, middle(z)]));
            if height >= MIDLANDS_FROM {
                Suggested::Land
            } else if height < ISLANDS_BELOW {
                Suggested::Void
            } else if self.config.with_void_biomes {
                Suggested::Barrens
            } else {
                Suggested::Land
            }
        };
        match region {
            Suggested::Center => self.center.at(x, z).biome,
            Suggested::Void => self.void.at(x, z).biome,
            Suggested::Barrens => self.barrens.at(x, z).biome,
            Suggested::Land => {
                let land = self.land.at(x, z);
                match &self.caves {
                    Some(caves) if self.is_cave(caves, land, [x, y, z]) => caves.map.at(x, z).biome,
                    _ => land.biome,
                }
            }
        }
    }

    /// The densities of the islands in a column of cells, whose corner is at a block (`TerrainGenerator.fillTerrainDensity`).
    pub(crate) fn sample_islands(&self, erosion: &mut dyn FnMut([i32; 3]) -> f32, [x, z]: [i32; 2], shape: &IslandShape, cells: impl Iterator<Item = i32>) -> Vec<f32> {
        let cell = [x, z].map(|block| block.div_euclid(shape.cell_size[0]));
        let y = (self.config.cave_top_y + self.config.cave_top_jitter + 8) >> 2;
        let mut height_at = |[x, z]: [i32; 2]| self.terrain_heights.get(&self.at(erosion, [x, y, z])).copied();
        let height = islands::average_height(cell.map(|along| along << 1), &mut height_at) * 0.5;
        self.islands.sample_column(cell, shape.cell_size, shape.height, height, cells)
    }

    /// `TerrainGenerator.getSurfaceHeight`: the highest block of the islands in a column, or the lowest there can be.
    pub(crate) fn island_surface(&self, erosion: &mut dyn FnMut([i32; 3]) -> f32, column: [i32; 2], shape: &IslandShape) -> i32 {
        let densities = self.sample_islands(erosion, column, shape, 0..shape.cell_count());
        densities.iter().rposition(|&density| density > 0.0).map_or(shape.min_y, |cell| shape.min_y + cell as i32 * shape.cell_size[1])
    }

    /// `EndCaveBiomeDecider.suggestType`.
    fn is_cave(&self, caves: &Caves, land: &Pick, [x, y, z]: [i32; 3]) -> bool {
        let (x, z) = (f64::from(x), f64::from(z));
        let top = || {
            let jitter = caves.jitter.eval_2d(x * CAVE_JITTER_SCALE, z * CAVE_JITTER_SCALE);
            f64::from(self.config.cave_top_y) + jitter * f64::from(self.config.cave_top_jitter)
        };
        self.config.cave_top_y > 0
            && f64::from(y) <= top()
            && land.has_caves
            && caves.region.eval_2d(x * CAVE_REGION_SCALE, z * CAVE_REGION_SCALE) > CAVE_REGION_ABOVE
    }
}

fn data_of(data: &[EndBiomeData], biome: Biome) -> EndBiomeData {
    data.iter().find(|entry| entry.biome == biome).cloned().unwrap_or_else(|| EndBiomeData::made_up(biome))
}

/// Whether a biome comes about by itself, not as a part or the edge of another.
fn is_pickable(entry: &EndBiomeData, data: &[EndBiomeData]) -> bool {
    entry.made_up || entry.parent.is_none() && !data.iter().any(|other| other.edge == Some(entry.biome))
}

/// `WoverBiomeSourceImpl.populateBiomePickers`: gives every biome of the End to the first region that has its tag.
fn populate(regions: &[Region], pickers: &mut [Picker], tagged: &dyn Fn(&str) -> Vec<Biome>, data: &[EndBiomeData]) -> Vec<Biome> {
    let mut added = Vec::new();
    let mut possible = Vec::new();
    for region in regions {
        let mut biomes: Vec<Biome> = tagged(region.tag).into_iter().filter(|biome| !added.contains(biome)).collect();
        biomes.sort_by_key(|&biome| biome_name(biome));
        for biome in biomes {
            let entry = data_of(data, biome);
            if entry.gen_chance <= 0.0 {
                continue;
            }
            if is_pickable(&entry, data) {
                pickers[region.picker].add(&entry, data);
                // Goes on to the small islands' own region as well.
                if region.tag == BARRENS && entry.intended_placement.as_deref() == Some(SMALL_ISLANDS) {
                    continue;
                }
            }
            added.push(biome);
            if !possible.contains(&biome) {
                possible.push(biome);
            }
        }
    }
    possible
}
