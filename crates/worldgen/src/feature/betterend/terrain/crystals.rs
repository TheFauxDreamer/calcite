use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::{Fill, set};
use super::super::ground::{is_end_stone, is_water_block, ray, replaceable_or_plant};
use super::super::maths::{HORIZONTAL, between, float_between, floor, length_2d, random_flat_vector};
use super::super::sdf::Sdf;
use super::super::zone::Zone;
use super::named;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, offset, tag, with, with_flag};
use crate::feature::level::FeatureLevel;
use crate::feature::traits::{FluidKind, fluid};

const FULL_FLUID: u8 = 8;

pub fn big_aurora_crystal<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3]) -> bool {
    if random.next_int_bounded(7) != 0 || y + 1 >= level.height(HeightmapKind::WorldSurface, x, z) {
        return false;
    }
    let highest = y + ray(level, [x, y, z], Direction::Up, 16);
    let lowest = y - ray(level, [x, y, z], Direction::Down, 16);
    if highest - lowest < 10 {
        return false;
    }
    let position = [x, between(lowest, highest, random), z];
    let crystal = named("betterend:aurora_crystal");
    let height = between(5, 25, random) as f32;
    let prism = Sdf::hex_prism(float_between(1.7, 3.0, random), height, crystal);
    let axis = random_flat_vector(random);
    let leaves = tag("wunder:vegetation/leaves");
    Fill::<L::Random>::new(prism.rotate(axis, random.next_float()))
        .replacing(|state| is_end_stone(state) || replaceable_or_plant(state) || leaves.contains(state.block()))
        .within(Zone::of(level))
        .from(level, random, position);
    set(level, random, position, crystal);
    true
}

/// `BuddingSmaragdantCrystalBlock.canShardGrowAtState`.
fn shard_fits(state: BlockState) -> bool {
    state.is_air() || is_water_block(state) && fluid(state).amount == FULL_FLUID
}

pub fn smaragdant_crystal<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if !is_end_stone(level.block(below(origin))) {
        return false;
    }
    for _ in 0..between(15, 30, random) {
        let dx = floor(random.next_gaussian() * 2.0 + 0.5);
        let dz = floor(random.next_gaussian() * 2.0 + 0.5);
        let height = floor(f64::from(1.5 - length_2d(dx as f32, dz as f32))) + random.next_int_bounded(3);
        if height <= 0 {
            continue;
        }
        let mut position = offset(origin, dx, 5, dz);
        for _ in 0..10 {
            if !level.block(position).is_air() {
                break;
            }
            position = below(position);
        }
        if is_end_stone(level.block(position)) && level.block(above(position)).is_air() && !level.has_structure_references(position) {
            pillar(level, random, position, height);
        }
    }
    true
}

fn pillar<L: FeatureLevel>(level: &mut L, random: &mut L::Random, mut position: [i32; 3], height: i32) {
    let shard = named("betterend:smaragdant_crystal_shard");
    for index in 0..=height {
        if index > 0 && !shard_fits(level.block(position)) {
            return;
        }
        if index == 0 && random.next_int_bounded(3) == 0 {
            set(level, random, position, named("betterend:budding_smaragdant_crystal"));
            for direction in HORIZONTAL {
                let side = direction.relative(position);
                let state = level.block(side);
                if shard_fits(state) && random.next_boolean() {
                    let wet = fluid(state).is_source_of(FluidKind::Water);
                    set(level, random, side, with(with_flag(shard, "waterlogged", wet), "facing", direction.name()));
                }
            }
        } else {
            set(level, random, position, named("betterend:smaragdant_crystal"));
        }
        position = above(position);
    }
    let wet = !level.fluid(position).is_empty();
    set(level, random, position, with_flag(shard, "waterlogged", wet));
}
