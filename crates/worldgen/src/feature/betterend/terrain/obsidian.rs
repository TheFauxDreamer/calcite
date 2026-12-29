use std::f32::consts::PI;

use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::{is_end_stone, on_surface};
use super::super::maths::{between, float_between, random_flat_vector};
use super::super::sdf::Sdf;
use super::super::zone::Zone;
use super::{named, scaled, stone_or_plant};
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{below, offset};
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

const OBSIDIAN: &str = "minecraft:obsidian";

/// Somewhere on the ground of the chunk.
pub(super) fn scattered<L: FeatureLevel>(level: &L, random: &mut L::Random, [x, y, z]: [i32; 3]) -> [i32; 3] {
    let x = x + random.next_int_bounded(16);
    on_surface(level, HeightmapKind::WorldSurface, [x, y, z + random.next_int_bounded(16)])
}

/// Fills a shape in with obsidian that is mostly mossy on top.
fn fill_mossy<L: FeatureLevel>(shape: Sdf<'_>, level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    let mossy = named("betterend:mossy_obsidian");
    Fill::<L::Random>::new(shape)
        .replacing(stone_or_plant)
        .within(Zone::of(level))
        .post(move |info, random| if info.above().is_air() && random.next_float() > 0.1 { mossy } else { info.state() })
        .from(level, random, position);
}

pub fn fallen_pillar<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let position = scattered(level, random, origin);
    if !is_end_stone(level.block(offset(position, 0, -5, 0))) || !level.block(position).is_air() {
        return false;
    }
    let height = float_between(20.0, 40.0, random);
    let radius = float_between(2.0, 4.0, random);
    let pillar = Sdf::capped_cone(radius, radius, height * 0.5, named(OBSIDIAN)).translate(0.0, radius * 0.5 - 2.0, 0.0);
    let noise = OpenSimplexNoise::new(random.next_long());
    let pillar = pillar.displace(move |at| (scaled(&noise, at, 0.3) * 0.5) as f32);
    let axis = random_flat_vector(random);
    let angle = random.next_gaussian() as f32 * 0.05 + PI;
    fill_mossy(pillar.rotate(axis, angle), level, random, position);
    true
}

pub fn obsidian_boulder<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let position = scattered(level, random, origin);
    if !is_end_stone(level.block(below(position))) {
        return false;
    }
    for _ in 0..between(1, 5, random) {
        let near = scattered(level, random, offset(position, -8, 0, -8));
        boulder(level, random, near);
    }
    true
}

fn boulder<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    if !is_end_stone(level.block(below(position))) {
        return;
    }
    let sphere = Sdf::sphere(float_between(1.0, 5.0, random), named(OBSIDIAN));
    let [x, y, z] = std::array::from_fn(|_| float_between(0.7, 1.3, random));
    let noise = OpenSimplexNoise::new(random.next_long());
    let boulder = sphere.scale3(x, y, z).displace(move |at| (scaled(&noise, at, 0.2) * 1.5) as f32);
    fill_mossy(boulder, level, random, position);
}

pub fn obsidian_pillar_basement<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let position = scattered(level, random, origin);
    if !is_end_stone(level.block(offset(position, 0, -5, 0))) {
        return false;
    }
    let height = float_between(10.0, 35.0, random);
    let radius = float_between(2.0, 5.0, random);
    let pillar = Sdf::capped_cone(radius, radius, height * 0.5, named(OBSIDIAN)).translate(0.0, height * 0.5 - 3.0, 0.0);
    let noise = OpenSimplexNoise::new(random.next_long());
    let cut = Sdf::flatland(named(OBSIDIAN)).displace(move |[x, _, z]| (noise.eval_2d(f64::from(x) * 0.2, f64::from(z) * 0.2) * 3.0) as f32);
    let axis = random_flat_vector(random);
    let cut = cut.rotate(axis, random.next_float() * 0.5 + PI).translate(0.0, height * 0.7 - 3.0, 0.0);
    let axis = random_flat_vector(random);
    let leaning = pillar.subtract(cut).rotate(axis, random.next_float() * 0.2);
    fill_mossy(leaning, level, random, position);
    true
}
