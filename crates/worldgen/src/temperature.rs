use std::sync::OnceLock;

use calcite_random::LegacyRandom;

use crate::biome::{Biome, biome_def};
use crate::noise::SimplexNoise;

const TEMPERATURE_SEED: i64 = 1234;
const FROZEN_SEED: i64 = 3456;
const BIOME_INFO_SEED: i64 = 2345;
const FROZEN_LAYERS: [(f64, f32); 3] = [(1.0, 0.142_857_15), (0.5, 0.285_714_3), (0.25, 0.571_428_6)];
const SNOW_LEVEL_ABOVE_SEA: i32 = 17;
const ICEBERG_MELT_ABOVE: f32 = 0.1;
const FROZEN_TEMPERATURE: f32 = 0.2;
const RAIN_FROM: f32 = 0.15;
const NOISE_REACH: f32 = 24.0;

struct Noises {
    temperature: SimplexNoise,
    frozen: Vec<(SimplexNoise, f64, f32)>,
    biome_info: SimplexNoise,
}

fn noises() -> &'static Noises {
    static NOISES: OnceLock<Noises> = OnceLock::new();
    NOISES.get_or_init(|| {
        let mut frozen_random = LegacyRandom::new(FROZEN_SEED);
        Noises {
            temperature: SimplexNoise::without_offset(&mut LegacyRandom::new(TEMPERATURE_SEED)),
            frozen: FROZEN_LAYERS
                .iter()
                .map(|&(frequency, amplitude)| (SimplexNoise::without_offset(&mut frozen_random), frequency, amplitude))
                .collect(),
            biome_info: SimplexNoise::without_offset(&mut LegacyRandom::new(BIOME_INFO_SEED)),
        }
    })
}

pub fn melts_iceberg_slightly(biome: Biome, [x, y, z]: [i32; 3], sea_level: i32) -> bool {
    temperature(biome, [x, y, z], sea_level) > ICEBERG_MELT_ABOVE
}

pub fn warm_enough_to_rain(biome: Biome, [x, y, z]: [i32; 3], sea_level: i32) -> bool {
    let ground = ground_temperature(biome, [x, z]);
    let above = y - (sea_level + SNOW_LEVEL_ABOVE_SEA);
    if above <= 0 {
        return ground >= RAIN_FROM;
    }
    let is_warm = |noise: f32| cooled(ground, noise, y, sea_level) >= RAIN_FROM;
    is_warm(NOISE_REACH) || is_warm(-NOISE_REACH) && is_warm(height_noise(x, z))
}

pub fn biome_info_noise(x: f64, z: f64) -> f32 {
    noises().biome_info.get_2d(x, z)
}

pub fn temperature(biome: Biome, [x, y, z]: [i32; 3], sea_level: i32) -> f32 {
    let ground = ground_temperature(biome, [x, z]);
    if y <= sea_level + SNOW_LEVEL_ABOVE_SEA {
        return ground;
    }
    cooled(ground, height_noise(x, z), y, sea_level)
}

fn ground_temperature(biome: Biome, [x, z]: [i32; 2]) -> f32 {
    let climate = biome_def(biome);
    if climate.frozen { frozen_temperature(x, z, climate.temperature) } else { climate.temperature }
}

fn height_noise(x: i32, z: i32) -> f32 {
    noises().temperature.get_2d(f64::from(x as f32 / 8.0), f64::from(z as f32 / 8.0)) * 8.0
}

fn cooled(ground: f32, noise: f32, y: i32, sea_level: i32) -> f32 {
    ground - (noise + y as f32 - (sea_level + SNOW_LEVEL_ABOVE_SEA) as f32) * 0.05 / 40.0
}

fn frozen_temperature(x: i32, z: i32, base: f32) -> f32 {
    let noises = noises();
    let mut large = 0.0f32;
    for (noise, frequency, amplitude) in &noises.frozen {
        large += amplitude * noise.get_2d(f64::from(x) * 0.05 * frequency, f64::from(z) * 0.05 * frequency);
    }
    let large = f64::from(large * 7.0);
    let edge = f64::from(noises.biome_info.get_2d(f64::from(x) * 0.2, f64::from(z) * 0.2));
    if large + edge < 0.3 {
        let small = noises.biome_info.get_2d(f64::from(x) * 0.09, f64::from(z) * 0.09);
        if f64::from(small) < 0.8 {
            return FROZEN_TEMPERATURE;
        }
    }
    base
}
