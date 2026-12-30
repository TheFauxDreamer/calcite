use std::sync::OnceLock;

use calcite_data::{Block, BlockState, Direction};
use calcite_random::{LegacyRandom, RandomSource};

use crate::feature::level::FeatureLevel;
use crate::definition::{NoiseDef, Normalization};
use crate::feature::defs::GeodeDef;
use crate::feature::traits::fluid;
use crate::noise::{NoiseScratch, NoiseStack, NormalNoise, VolumePoints, parity_base_amplitude};
use crate::volume::Volume;

const NOISE_OCTAVE: i32 = -4;

fn noise(seed: i64) -> NoiseStack {
    static DEF: OnceLock<NoiseDef> = OnceLock::new();
    let def = DEF.get_or_init(|| NoiseDef {
        name: "geode",
        first_octave: NOISE_OCTAVE,
        base_amplitude: parity_base_amplitude(NOISE_OCTAVE, 1),
        octave_count: 1,
        normalize: Normalization::Enabled,
        amplitudes: &[],
    });
    NormalNoise::new(def).create(&mut LegacyRandom::new(seed))
}

fn noise_around(seed: i64, origin: [i32; 3], [min, max]: [i32; 2]) -> (Volume, Vec<f32>) {
    let side = (max - min + 1).max(1);
    let volume = Volume::blocks([side; 3], origin.map(|at| at + min));
    let mut values = vec![0.0; volume.len()];
    noise(seed).add_to_volume(&mut values, &VolumePoints { volume: &volume, mask: None }, [1.0; 2], 1.0, &mut NoiseScratch::default());
    (volume, values)
}

fn water() -> Block {
    static WATER: OnceLock<Block> = OnceLock::new();
    *WATER.get_or_init(|| Block::from_name("minecraft:water").expect("water is a block"))
}

fn distance_squared(a: [i32; 3], b: [i32; 3]) -> f64 {
    let [dx, dy, dz] = [0, 1, 2].map(|axis| f64::from(a[axis]) - f64::from(b[axis]));
    dx * dx + dy * dy + dz * dz
}

fn inv_sqrt(value: f64) -> f64 {
    1.0 / value.sqrt()
}

pub fn place<L: FeatureLevel>(def: &GeodeDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let offset = |[dx, dy, dz]: [i32; 3]| [origin[0] + dx, origin[1] + dy, origin[2] + dz];
    let count = def.distribution_points.sample(random);
    let adjustment = f64::from(count) / f64::from(def.outer_wall_distance.max_inclusive());
    let inner_air = inv_sqrt(def.layers[0]);
    let innermost = inv_sqrt(def.layers[1] + adjustment);
    let inner_crust = inv_sqrt(def.layers[2] + adjustment);
    let outer_crust = inv_sqrt(def.layers[3] + adjustment);
    let crack_size = inv_sqrt(def.crack_size + random.next_double() / 2.0 + if count > 3 { adjustment } else { 0.0 });
    let crack = f64::from(random.next_float()) < def.crack_chance;
    let mut invalid = 0;
    let mut points = Vec::new();
    for _ in 0..count {
        let x = def.outer_wall_distance.sample(random);
        let y = def.outer_wall_distance.sample(random);
        let z = def.outer_wall_distance.sample(random);
        let position = offset([x, y, z]);
        let state = region.block(position);
        if state.is_air() || def.invalid.contains(state) {
            invalid += 1;
            if invalid > def.invalid_threshold {
                return false;
            }
        }
        points.push((position, def.point_offset.sample(random)));
    }
    let mut cracks = Vec::new();
    if crack {
        let corner = count * 2 + 1;
        let [cx, cz] = match random.next_int_bounded(4) {
            0 => [corner, 0],
            1 => [0, corner],
            2 => [corner, corner],
            _ => [0, 0],
        };
        cracks = [7, 5, 1].map(|y| offset([cx, y, cz])).to_vec();
    }
    let can_replace = |state: BlockState| !def.cannot_replace.contains(state);
    let (volume, noises) = noise_around(region.seed(), origin, [def.min_offset, def.max_offset]);
    let mut potential = Vec::new();
    for dz in def.min_offset..=def.max_offset {
        for dy in def.min_offset..=def.max_offset {
            for dx in def.min_offset..=def.max_offset {
                let position = offset([dx, dy, dz]);
                let noise_offset = f64::from(noises[volume.index(dx - def.min_offset, dy - def.min_offset, dz - def.min_offset)]) * def.noise_multiplier;
                let mut shell = 0.0;
                for &(point, point_offset) in &points {
                    shell += inv_sqrt(distance_squared(position, point) + f64::from(point_offset)) + noise_offset;
                }
                if shell < outer_crust {
                    continue;
                }
                if shell >= inner_air {
                    let state = def.providers[0].state(region, random, position);
                    region.safe_set_block(random, position, state, can_replace);
                    continue;
                }
                let mut crack_sum = 0.0;
                for &point in &cracks {
                    crack_sum += inv_sqrt(distance_squared(position, point) + f64::from(def.crack_point_offset)) + noise_offset;
                }
                if crack && crack_sum >= crack_size {
                    region.safe_set_block(random, position, BlockState::AIR, can_replace);
                    for direction in Direction::ALL {
                        let adjacent = direction.relative(position);
                        let adjacent_fluid = region.fluid(adjacent);
                        if !adjacent_fluid.is_empty() {
                            region.schedule_fluid_tick(adjacent, adjacent_fluid.kind, 0);
                        }
                    }
                } else if shell >= innermost {
                    let alternate = f64::from(random.next_float()) < def.alternate_layer_chance;
                    let layer = if alternate { &def.providers[2] } else { &def.providers[1] };
                    let state = layer.state(region, random, position);
                    region.safe_set_block(random, position, state, can_replace);
                    if (!def.placements_require_alternate || alternate)
                        && f64::from(random.next_float()) < def.potential_placements_chance
                    {
                        potential.push(position);
                    }
                } else if shell >= inner_crust {
                    let state = def.providers[3].state(region, random, position);
                    region.safe_set_block(random, position, state, can_replace);
                } else if shell >= outer_crust {
                    let state = def.providers[4].state(region, random, position);
                    region.safe_set_block(random, position, state, can_replace);
                }
            }
        }
    }
    for crystal in potential {
        let mut state = def.inner_placements[random.next_int_bounded(def.inner_placements.len() as i32) as usize].get();
        for direction in Direction::ALL {
            if let Some(facing) = state.block().property("facing")
                && facing.values().len() == 6
            {
                state = state.with_named("facing", direction.name()).expect("the facing has every direction");
            }
            let target = direction.relative(crystal);
            let target_state = region.block(target);
            if state.block().property("waterlogged").is_some() {
                let source = if fluid(target_state).is_source() { "true" } else { "false" };
                state = state.with_named("waterlogged", source).expect("the block can be waterlogged");
            }
            let water_full = target_state.block() == water() && fluid(target_state).amount == 8;
            if target_state.is_air() || water_full {
                region.safe_set_block(random, target, state, can_replace);
                break;
            }
        }
    }
    true
}
