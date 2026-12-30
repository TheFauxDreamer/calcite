use std::cell::RefCell;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::{Fill, Info};
use super::super::ground::{is_end_stone, is_leaves, known, on_surface, replaceable_or_plant};
use super::super::maths::{between, float_between, floor};
use super::super::sdf::Sdf;
use super::super::surface::{sample_top, top_material, under_material};
use super::super::trees::tenanea_bush;
use super::super::zone::Zone;
use super::bumps;
use crate::biome::biome;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, offset, tag};
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

const LOWEST: i32 = 10;
const HIGH_GROUND: i32 = 57;
/// One in so many blocks at the top may have a bush.
const BUSH_CHANCE: i32 = 16;

fn replaced(state: BlockState) -> bool {
    is_end_stone(state) || is_leaves(state) || tag("minecraft:leaves").contains(state.block()) || replaceable_or_plant(state)
}

fn grow<'a>(spire: Sdf<'a>, index: i32, random: &mut impl RandomSource) -> Sdf<'a> {
    let smallest = index as f32 * 1.3 + 2.5;
    let radius = float_between(smallest, smallest + 1.5, random);
    let raised = spire.translate(0.0, radius + random.next_float() * 0.25 * radius, 0.0);
    Sdf::sphere(radius, known().end_stone).smooth_union(radius * 0.5, raised)
}

fn tip<'a>(random: &mut impl RandomSource) -> Sdf<'a> {
    Sdf::sphere(between(2, 3, random) as f32, known().end_stone)
}

fn roughened<'a>(spire: Sdf<'a>, random: &mut impl RandomSource) -> Sdf<'a> {
    let noise = OpenSimplexNoise::new(random.next_long());
    spire.displace(move |at| bumps(&noise, at) as f32)
}

/// Covers a spire's stone, which is as thick as its biome's ground.
fn covered(info: &Info<'_>, top: impl FnOnce() -> BlockState) -> BlockState {
    if info.above().is_air() {
        top()
    } else if info.towards(Direction::Up, 3).is_air() {
        under_material(info.biome())
    } else {
        info.state()
    }
}

pub fn spire<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let position = on_surface(level, HeightmapKind::WorldSurfaceWg, origin);
    if position[1] < LOWEST || ![3, 6].iter().all(|depth| is_end_stone(level.block(offset(position, 0, -depth, 0)))) {
        return false;
    }
    let mut shape = tip(random);
    for index in 0..between(3, 7, random) {
        shape = grow(shape, index, random);
    }
    let shape = roughened(shape, random);
    let top = sample_top(level, below(position));
    Fill::<L::Random>::new(shape)
        .replacing(replaced)
        .within(Zone::of(level))
        .post(move |info, random| {
            covered(info, || {
                // The bushes this is drawn for never grow: Better End compares a biome with its own name for it.
                random.next_int_bounded(BUSH_CHANCE);
                top
            })
        })
        .from(level, random, position);
    true
}

pub fn floating_spire<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, _, z]: [i32; 3]) -> bool {
    let ground = level.height(HeightmapKind::WorldSurface, x, z);
    let y = if ground > HIGH_GROUND {
        floor(f64::from(between(ground, ground * 2, random) as f32 * 0.5 + 32.0))
    } else {
        between(64, 192, random)
    };
    let position = [x, y, z];
    let mut shape = tip(random);
    let count = between(3, 5, random);
    for index in (0..count).chain((1..count).rev()) {
        shape = grow(shape, index, random);
    }
    let shape = roughened(shape, random);
    let bushes = RefCell::new(Vec::new());
    Fill::<L::Random>::new(shape)
        .replacing(replaced)
        .within(Zone::of(level))
        .post(|info, random| {
            covered(info, || {
                if random.next_int_bounded(BUSH_CHANCE) == 0 {
                    bushes.borrow_mut().push(above(info.position()));
                }
                top_material(info.biome())
            })
        })
        .from(level, random, position);
    for bush in bushes.into_inner() {
        if level.biome(bush) == biome("betterend:blossoming_spires") {
            tenanea_bush(level, random, bush);
        }
    }
    true
}
