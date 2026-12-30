//! Better End's cave carvers (`org.betterx.betterend.world.carvers`), which hollow out the ground under its cave biomes.

use calcite_java::mth::sin;
use calcite_random::{LegacyRandom, RandomSource};

use crate::carver::mask::CarvingMask;
use crate::definition::{EndRoundCaveDef, EndTunnelDef};
use crate::material::wover::hash;
use crate::noise::OpenSimplexNoise;
use crate::providers::Generation;

const DEFAULT_CEILING: i32 = 48;
const ROUND_CAVE_SEED: i32 = 534;

/// What the End's biome source tells the carvers (`TerrainGenerator`).
pub struct EndCaves {
    /// How high the caves reach.
    pub ceiling: i32,
    horizontal: OpenSimplexNoise,
    vertical: OpenSimplexNoise,
    detail: OpenSimplexNoise,
}

impl EndCaves {
    /// `seed` is the obfuscated one that biomes are zoomed with.
    pub fn new(seed: i64, ceiling: i32) -> EndCaves {
        let mut random = LegacyRandom::new(seed);
        let mut noise = || OpenSimplexNoise::new(i64::from(random.next_int()));
        EndCaves { ceiling, horizontal: noise(), vertical: noise(), detail: noise() }
    }
}

/// `MHelper.floor`, which takes whole numbers below zero one too low.
fn floor(value: f64) -> i32 {
    if value < 0.0 { (value - 1.0) as i32 } else { value as i32 }
}

/// One of the round caves (`EndCaveCarver`), whose place and size are drawn where it starts.
pub struct RoundCave {
    center: [i32; 3],
    radius: i32,
    squash: f32,
}

impl RoundCave {
    pub fn new(def: &EndRoundCaveDef, generation: &Generation, random: &mut LegacyRandom, source: [i32; 2]) -> RoundCave {
        let center_x = (source[0] << 4) + random.next_int_bounded(16);
        let center_z = (source[1] << 4) + random.next_int_bounded(16);
        let center_y = def.y.sample(random, generation);
        RoundCave { center: [center_x, center_y, center_z], radius: def.radius.sample(random), squash: def.vertical_squash }
    }

    pub fn carve(&self, chunk: [i32; 2], caves: Option<&EndCaves>, mask: &mut CarvingMask) {
        let ([center_x, center_y, center_z], radius) = (self.center, self.radius);
        let squash = self.squash;
        let reach = radius + 5;
        let min = [chunk[0] << 4, chunk[1] << 4];
        let far = |center: i32, min: i32| center + reach < min || center - reach > min + 15;
        if far(center_x, min[0]) || far(center_z, min[1]) {
            return;
        }
        // `MHelper.getSeed` with two coordinates.
        let noise = OpenSimplexNoise::new(i64::from(hash([center_x, center_z, 0], ROUND_CAVE_SEED)));
        let (hard, soft) = (f64::from(radius) * 0.75, f64::from(radius) * 0.25);
        let ceiling = caves.map_or(DEFAULT_CEILING, |caves| caves.ceiling);
        let vertical_reach = reach as f32 / squash;
        let low = floor(f64::from(center_y as f32 - vertical_reach)).max(mask.min_y());
        let high = floor(f64::from(center_y as f32 + vertical_reach)).min(mask.max_y()).min(ceiling);
        for local_x in 0..16 {
            let x = min[0] + local_x;
            let dx = x - center_x;
            if dx.abs() > reach {
                continue;
            }
            for local_z in 0..16 {
                let z = min[1] + local_z;
                let dz = z - center_z;
                if dz.abs() > reach {
                    continue;
                }
                for y in low..=high {
                    let dy = (y - center_y) as f32 * squash;
                    let distance = f64::from(dx * dx + dz * dz + (dy * dy) as i32);
                    let edge = noise.eval(f64::from(x) * 0.1, f64::from(y) * 0.1, f64::from(z) * 0.1) * soft + hard;
                    if distance < edge * edge {
                        mask.carve(local_x, y, local_z);
                    }
                }
            }
        }
    }
}

pub fn carve_tunnels(def: &EndTunnelDef, chunk: [i32; 2], caves: Option<&EndCaves>, mask: &mut CarvingMask) {
    let Some(caves) = caves else {
        return;
    };
    let ceiling = caves.ceiling.min(mask.max_y());
    for local_x in 0..16 {
        let x = f64::from((chunk[0] << 4) + local_x);
        for local_z in 0..16 {
            let z = f64::from((chunk[1] << 4) + local_z);
            let bend = caves.vertical.eval_2d(x * 0.01, z * 0.01) as f32 * 20.0;
            for y in mask.min_y()..=ceiling {
                let gradient = 1.0 - ((ceiling - y) as f32 * 0.1).clamp(0.0, 1.0);
                if gradient > 0.5 {
                    break;
                }
                let height = f64::from(y);
                let across = (caves.horizontal.eval(x * 0.02, height * 0.01, z * 0.02) as f32).abs();
                let along = sin(f64::from((y as f32 + bend) * 0.1)) * 0.9;
                let detail = caves.detail.eval(x * 0.1, height * 0.1, z * 0.1) as f32 * 0.12;
                if across + along * along + detail + 0.0 + gradient < def.threshold {
                    mask.carve(local_x, y, local_z);
                }
            }
        }
    }
}
