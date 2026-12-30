//! World Weaver's material rules and conditions (`de.ambertation.wover.surface.impl`), and the numbers that Better End
//! picks its ground blocks by (`org.betterx.betterend.world.surface`).

use std::sync::LazyLock;

use calcite_random::{LegacyRandom, RandomSource};

use crate::feature::defs::FloatDef;
use crate::material::context::Context;
use crate::noise::OpenSimplexNoise;

pub(crate) const ROUGHNESS: &str = "wover:roughness_noise";

const RANDOM_SPREAD: f64 = 0.1;
const SPLIT_NOISE: i64 = 4141;
const SPLIT_SEED: i32 = 1_936_747_636;
const SPLIT_SPREAD: f32 = 0.4;
const MOUNTAIN_SPREAD: f32 = 0.2;
const SULPHURIC_NOISE: i64 = 5123;
const SULPHURIC_SEED: i32 = 1_937_075_302;
const UMBRA_NOISE: i64 = 1512;
const UMBRA_SEED: i32 = 1_970_102_898;
const NETHER_NOISE: i64 = 245;
const NETHER_ROUGHNESS: FloatDef = FloatDef::Uniform { min: -0.1, max: 0.2 };

/// `NumericProvider`: which of a switch rule's rules a block gets.
pub enum Selector {
    Random { range: i32, seed: i32 },
    NetherNoise(Box<OpenSimplexNoise>),
    Split(Box<OpenSimplexNoise>),
    Sulphuric(Box<OpenSimplexNoise>),
    Umbra(Box<OpenSimplexNoise>),
    VerticalBand { noise: u16, offset_scale: f64, band_scale: f64, xz_scale: f64, y_scale: f64 },
}

impl std::fmt::Debug for Selector {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Selector::Random { .. } => "Random",
            Selector::NetherNoise(_) => "NetherNoise",
            Selector::Split(_) => "Split",
            Selector::Sulphuric(_) => "Sulphuric",
            Selector::Umbra(_) => "Umbra",
            Selector::VerticalBand { .. } => "VerticalBand",
        })
    }
}

/// `ThresholdConditionImpl`, and `VolumeThresholdConditionImpl` when it looks at the height too.
pub struct Threshold {
    pub noise: OpenSimplexNoise,
    pub seed: i32,
    pub threshold: f64,
    pub roughness: FloatDef,
    pub scale: [f64; 3],
    pub is_3d: bool,
}

impl std::fmt::Debug for Threshold {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Threshold").field("seed", &self.seed).field("threshold", &self.threshold).finish_non_exhaustive()
    }
}

/// `MathHelper.getSeed`.
pub fn hash([x, y, z]: [i32; 3], seed: i32) -> i32 {
    let hash = seed.wrapping_add(x.wrapping_mul(374_761_393)).wrapping_add(y.wrapping_mul(668_265_263)).wrapping_add(z);
    let hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    hash ^ (hash >> 16)
}

/// `MathHelper.getSeed` of one number, cut back to an int.
fn hash_one(value: i32) -> i32 {
    let mut hash = value as u32;
    hash ^= (hash >> 20) ^ (hash >> 12);
    hash ^= (hash >> 7) ^ (hash >> 4);
    hash as i32
}

fn random_at(position: [i32; 3], seed: i32) -> LegacyRandom {
    LegacyRandom::new(i64::from(hash(position, seed)))
}

fn between(random: &mut LegacyRandom, min: f32, max: f32) -> f32 {
    min + random.next_float() * (max - min)
}

/// The noise that both the sulphur springs and the Umbra valley lay their ground out by.
fn rough_patches(noise: &OpenSimplexNoise, position: [i32; 3], seed: i32) -> f64 {
    let [x, _, z] = position.map(f64::from);
    let mut random = random_at(position, seed);
    noise.eval_2d(x * 0.03, z * 0.03) + noise.eval_2d(x * 0.1, z * 0.1) * 0.3 + (-RANDOM_SPREAD + random.next_double() * (RANDOM_SPREAD - -RANDOM_SPREAD))
}

fn umbra_patch(noise: &OpenSimplexNoise, position: [i32; 3]) -> i32 {
    match rough_patches(noise, position, UMBRA_SEED) {
        value if value > 0.4 => 0,
        value if value > 0.15 => 1,
        value if value > -0.15 => 2,
        value if value > -0.4 => 3,
        _ => 4,
    }
}

/// `UmbraValleyBiome.getDepth`: which of the valley's five kinds of ground a column has.
pub fn umbra_depth(x: i32, z: i32) -> i32 {
    static NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(UMBRA_NOISE));
    umbra_patch(&NOISE, [x, 0, z])
}

/// `SplitNoiseCondition.getNoise`, which Better End's mountains ask for themselves.
pub fn split_noise(x: i32, z: i32) -> f32 {
    static NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(SPLIT_NOISE));
    let mut random = random_at([x, 0, z], SPLIT_SEED);
    NOISE.eval_2d(f64::from(x) * 0.1, f64::from(z) * 0.1) as f32 + between(&mut random, -MOUNTAIN_SPREAD, MOUNTAIN_SPREAD)
}

impl Selector {
    pub fn random(range: i32) -> Selector {
        Selector::Random { range, seed: hash_one(range) }
    }

    pub fn nether_noise() -> Selector {
        Selector::NetherNoise(Box::new(OpenSimplexNoise::new(NETHER_NOISE)))
    }

    pub fn split() -> Selector {
        Selector::Split(Box::new(OpenSimplexNoise::new(SPLIT_NOISE)))
    }

    pub fn sulphuric() -> Selector {
        Selector::Sulphuric(Box::new(OpenSimplexNoise::new(SULPHURIC_NOISE)))
    }

    pub fn umbra() -> Selector {
        Selector::Umbra(Box::new(OpenSimplexNoise::new(UMBRA_NOISE)))
    }

    pub(super) fn select(&self, context: &Context) -> i32 {
        let position = [context.block_x, context.block_y, context.block_z];
        let [x, y, z] = position.map(f64::from);
        match self {
            Selector::Random { range, seed } => random_at(position, *seed).next_int_bounded(*range),
            Selector::NetherNoise(noise) => {
                let value = noise.eval(x * 0.1, y * 0.2, z * 0.1);
                let mut random = random_at(position, NETHER_NOISE as i32);
                let offset = if random.next_int_bounded(20) == 0 { 3 } else { 0 };
                let edge = f64::from(between(&mut random, 0.4, 0.5));
                if value > edge || value < -edge {
                    2 + offset
                } else if value > f64::from(NETHER_ROUGHNESS.sample(&mut random)) {
                    offset
                } else {
                    1 + offset
                }
            }
            Selector::Split(noise) => {
                let mut random = random_at(position, SPLIT_SEED);
                let value = noise.eval_2d(x * 0.1, z * 0.1) as f32 + between(&mut random, -SPLIT_SPREAD, SPLIT_SPREAD);
                i32::from(value > 0.0)
            }
            Selector::Sulphuric(noise) => match rough_patches(noise, position, SULPHURIC_SEED) {
                value if value < -0.6 => 0,
                value if value < -0.3 => 1,
                value if value < 0.5 => 2,
                _ => 3,
            },
            Selector::Umbra(noise) => umbra_patch(noise, position),
            Selector::VerticalBand { noise, offset_scale, band_scale, xz_scale, y_scale } => {
                let sampler = context.system.condition_noise(*noise);
                let offset = f64::from(sampler.get(x * xz_scale, y * y_scale * 10.0, z * xz_scale)) * offset_scale;
                (y / band_scale + offset) as i32
            }
        }
    }
}

impl Threshold {
    pub(super) fn holds(&self, position: [i32; 3]) -> bool {
        let [x, y, z] = position.map(f64::from);
        let [scale_x, scale_y, scale_z] = self.scale;
        let (value, at) = if self.is_3d {
            (self.noise.eval(x * scale_x, y * scale_y, z * scale_z), position)
        } else {
            (self.noise.eval_2d(x * scale_x, z * scale_z), [position[0], 0, position[2]])
        };
        value + f64::from(self.roughness.sample(&mut random_at(at, self.seed))) > self.threshold
    }
}
