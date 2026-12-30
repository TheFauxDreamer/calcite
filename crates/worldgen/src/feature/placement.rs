use std::sync::OnceLock;

use calcite_data::{Block, BlockState};
use calcite_java::JavaException;
use calcite_random::RandomSource;

use crate::biome::{Biome, biome_names};
use crate::chunk::HeightmapKind;
use crate::feature::aether;
use crate::feature::betterend::placement as betterend;
use crate::feature::defs::{ModifierDef, PlacedDef, PlacedId, biome_features, placed_def};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::temperature::biome_info_noise;

const ILLEGAL_STATE: &str = "java.lang.IllegalStateException";
const UNREGISTERED_BIOME_CHECK: &str = "Tried to biome check an unregistered feature, or a feature that should not restrict the biome";

pub type HasFeature<'f> = dyn Fn(Biome, PlacedId) -> bool + Sync + 'f;

type Top<'c> = Option<(PlacedId, &'c HasFeature<'c>)>;

pub fn place<L: FeatureLevel>(level: &mut L, random: &mut L::Random, placed: PlacedId, origin: [i32; 3], biome_check: Option<&HasFeature<'_>>) -> bool {
    let def = placed_def(placed);
    let top = biome_check.map(|has| (placed, has));
    apply(level, random, def, top, 0, origin)
}

enum Origins {
    None,
    One([i32; 3]),
    Repeated(i32),
    Many(Vec<[i32; 3]>),
}

impl Origins {
    fn when(condition: bool, position: [i32; 3]) -> Origins {
        if condition { Origins::One(position) } else { Origins::None }
    }
}

fn apply<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    def: &'static PlacedDef,
    top: Top,
    mut index: usize,
    mut position: [i32; 3],
) -> bool {
    while let Some(modifier) = def.placement.get(index) {
        index += 1;
        match modify(modifier, level, random, top, position) {
            Origins::None => return false,
            Origins::One(moved) => position = moved,
            Origins::Repeated(count) => return (0..count).fold(false, |placed, _| placed | apply(level, random, def, top, index, position)),
            Origins::Many(origins) => {
                return origins.into_iter().fold(false, |placed, origin| placed | apply(level, random, def, top, index, origin));
            }
        }
    }
    level.place_feature(random, def.feature, position)
}

/// Whether a lone modifier lets a position through, outside any placed feature.
pub(super) fn passes<L: FeatureLevel>(modifier: &ModifierDef, level: &L, random: &mut L::Random, position: [i32; 3]) -> bool {
    match modify(modifier, level, random, None, position) {
        Origins::None => false,
        Origins::One(_) => true,
        Origins::Repeated(count) => count > 0,
        Origins::Many(origins) => !origins.is_empty(),
    }
}

fn modify<L: LevelReader + ?Sized>(modifier: &ModifierDef, region: &L, random: &mut impl RandomSource, top: Top, [x, y, z]: [i32; 3]) -> Origins {
    match modifier {
        ModifierDef::Biome => {
            let Some((feature, has)) = top else {
                JavaException::throw(ILLEGAL_STATE, UNREGISTERED_BIOME_CHECK);
            };
            Origins::when(has(region.biome([x, y, z]), feature), [x, y, z])
        }
        ModifierDef::InSquare => {
            let x = random.next_int_bounded(16) + x;
            let z = random.next_int_bounded(16) + z;
            Origins::One([x, y, z])
        }
        ModifierDef::Count(count) => Origins::Repeated(count.sample(random)),
        ModifierDef::CountOnEveryLayer(count) => Origins::Many(count_on_every_layer(count, region, random, [x, y, z])),
        ModifierDef::Rarity(chance) => Origins::when(random.next_float() < 1.0 / *chance as f32, [x, y, z]),
        ModifierDef::RandomChance(chance) => Origins::when(random.next_float() < *chance, [x, y, z]),
        ModifierDef::HeightRange(height) => Origins::One([x, height.sample(random, &region.generation()), z]),
        ModifierDef::Heightmap(kind) => {
            let height = region.height(*kind, x, z);
            Origins::when(height > region.min_y(), [x, height, z])
        }
        ModifierDef::Filter(predicate) => Origins::when(predicate.test(region, [x, y, z]), [x, y, z]),
        ModifierDef::SurfaceWaterDepth(max) => {
            let floor = region.height(HeightmapKind::OceanFloor, x, z);
            let surface = region.height(HeightmapKind::WorldSurface, x, z);
            Origins::when(surface - floor <= *max, [x, y, z])
        }
        ModifierDef::SurfaceRelative { heightmap, min, max } => {
            let surface = i64::from(region.height(*heightmap, x, z));
            Origins::when(surface + i64::from(*min) <= i64::from(y) && i64::from(y) <= surface + i64::from(*max), [x, y, z])
        }
        ModifierDef::NoiseBasedCount { ratio, factor, offset } => {
            let noise = f64::from(biome_info_noise(f64::from(x) / factor, f64::from(z) / factor));
            Origins::Repeated(((noise + offset) * f64::from(*ratio)).ceil() as i32)
        }
        ModifierDef::NoiseThresholdCount { level, below, above } => {
            let noise = f64::from(biome_info_noise(f64::from(x) / 200.0, f64::from(z) / 200.0));
            Origins::Repeated(if noise < *level { *below } else { *above })
        }
        ModifierDef::Cuboid { xz_size, y_size, edges, interior } => {
            let height = y_size.sample(random);
            let width = xz_size.sample(random);
            let length = xz_size.sample(random);
            let mut out = Vec::new();
            for dx in 0..width {
                for dy in 0..height {
                    for dz in 0..length {
                        let x_edge = dx == 0 || dx == width - 1;
                        let y_edge = dy == 0 || dy == height - 1;
                        let z_edge = dz == 0 || dz == length - 1;
                        if (*edges || !(x_edge && y_edge)) && (*edges || !(z_edge && y_edge)) && (*edges || !(x_edge && z_edge))
                            && (*interior || x_edge || y_edge || z_edge)
                        {
                            out.push([x + dx, y + dy, z + dz]);
                        }
                    }
                }
            }
            Origins::Many(out)
        }
        ModifierDef::EnvironmentScan { up, target, allowed, max_steps } => {
            let step = if *up { 1 } else { -1 };
            let mut position = [x, y, z];
            if !allowed.test(region, position) {
                return Origins::None;
            }
            for _ in 0..*max_steps {
                if target.test(region, position) {
                    return Origins::One(position);
                }
                position[1] += step;
                if region.is_outside_build_height(position[1]) {
                    return Origins::None;
                }
                if !allowed.test(region, position) {
                    break;
                }
            }
            Origins::when(target.test(region, position), position)
        }
        ModifierDef::Offset([dx, dy, dz]) => {
            let dx = dx.sample(random);
            let dy = dy.sample(random);
            let dz = dz.sample(random);
            Origins::One([x + dx, y + dy, z + dz])
        }
        ModifierDef::RandomlySelected(list) => {
            let chosen = &list[random.next_int_bounded(list.len() as i32) as usize];
            modify(chosen, region, random, top, [x, y, z])
        }
        ModifierDef::AetherConfig(entry) => {
            Origins::when(aether::placement::config_enabled(entry), [x, y, z])
        }
        ModifierDef::AetherDungeonBlacklist => {
            Origins::when(region.in_blacklisted_structure([x, y, z]) == Some(false), [x, y, z])
        }
        ModifierDef::AetherHoliday => Origins::when(aether::placement::is_holiday(), [x, y, z]),
        ModifierDef::AetherImprovedLayer { heightmap, count, vertical_bounds } => {
            let mut out = Vec::new();
            aether::placement::improved_layers((*heightmap, count, *vertical_bounds), region, random, [x, y, z], &mut out);
            Origins::Many(out)
        }
        ModifierDef::WoverEveryLayer(def) => {
            let mut out = Vec::new();
            betterend::every_layer(def, region, [x, y, z], &mut out);
            Origins::Many(out)
        }
        ModifierDef::WoverIs { predicate, offset } => {
            Origins::when(predicate.test(region, [x + offset[0], y + offset[1], z + offset[2]]), [x, y, z])
        }
        ModifierDef::WoverFindInDirection(def) => {
            let mut out = Vec::new();
            betterend::find_in_direction(def, region, random, [x, y, z], &mut out);
            Origins::Many(out)
        }
        ModifierDef::WoverInBiome { biomes, negate } => {
            Origins::when(betterend::in_biome(biomes, *negate, region, [x, y, z]), [x, y, z])
        }
        ModifierDef::Fixed(positions) => {
            Origins::Many(positions.iter().copied().filter(|position| position[0] >> 4 == x >> 4 && position[2] >> 4 == z >> 4).collect())
        }
    }
}

fn count_on_every_layer<L: LevelReader + ?Sized>(
    count: &crate::feature::defs::IntDef,
    region: &L,
    random: &mut impl RandomSource,
    [x, _, z]: [i32; 3],
) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    let mut layer = 0;
    loop {
        let mut found = false;
        let mut index = 0;
        while index < count.sample(random) {
            let column_x = random.next_int_bounded(16) + x;
            let column_z = random.next_int_bounded(16) + z;
            let start = region.height(HeightmapKind::MotionBlocking, column_x, column_z);
            if let Some(y) = on_ground(region, column_x, start, column_z, layer) {
                out.push([column_x, y, column_z]);
                found = true;
            }
            index += 1;
        }
        layer += 1;
        if !found {
            return out;
        }
    }
}

fn on_ground<L: LevelReader + ?Sized>(region: &L, x: i32, start: i32, z: i32, wanted: i32) -> Option<i32> {
    let bedrock = bedrock();
    let mut layer = 0;
    let mut current = region.block([x, start, z]);
    let mut y = start;
    while y > region.min_y() {
        let below = region.block([x, y - 1, z]);
        if !is_empty(below) && is_empty(current) && below.block() != bedrock {
            if layer == wanted {
                return Some(y);
            }
            layer += 1;
        }
        current = below;
        y -= 1;
    }
    None
}

pub(super) fn bedrock() -> Block {
    static BEDROCK: OnceLock<Block> = OnceLock::new();
    *BEDROCK.get_or_init(|| Block::from_name("minecraft:bedrock").expect("bedrock is a block"))
}

pub(super) fn is_empty(state: BlockState) -> bool {
    static FLUIDS: OnceLock<[Block; 2]> = OnceLock::new();
    let [water, lava] = FLUIDS.get_or_init(|| {
        let block = |name: &str| Block::from_name(name).unwrap_or_else(|| panic!("{name} is a block"));
        [block("minecraft:water"), block("minecraft:lava")]
    });
    state.is_air() || state.block() == *water || state.block() == *lava
}

pub fn biome_has_feature(biome: Biome, placed: PlacedId) -> bool {
    static SETS: OnceLock<Vec<OnceLock<Vec<u64>>>> = OnceLock::new();
    let sets = SETS.get_or_init(|| (0..biome_names().len()).map(|_| OnceLock::new()).collect());
    let set = sets[usize::from(biome)].get_or_init(|| {
        let mut set = vec![0u64; crate::feature::defs::placed().len().div_ceil(64)];
        for step in biome_features(biome).steps {
            for &feature in step.members().iter() {
                set[usize::from(feature) / 64] |= 1 << (feature % 64);
            }
        }
        set
    });
    set[usize::from(placed) / 64] & 1 << (placed % 64) != 0
}
