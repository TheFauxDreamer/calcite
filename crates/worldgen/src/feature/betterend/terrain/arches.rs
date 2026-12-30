use std::f32::consts::FRAC_PI_2;

use calcite_data::BlockState;
use calcite_math::java_clamp;
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::{is_end_stone, on_surface};
use super::super::maths::{TAU, Vec3, between, float_between, random_flat_vector};
use super::super::sdf::Sdf;
use super::{bumps, named};
use crate::chunk::HeightmapKind;
use crate::feature::blocks::offset;
use crate::feature::defs::ProviderDef;
use crate::feature::level::FeatureLevel;
use crate::material::wover::umbra_depth;
use crate::noise::OpenSimplexNoise;

const UMBRA_GROUND: [&str; 5] =
    ["betterend:pallidium_full", "betterend:pallidium_heavy", "betterend:pallidium_thin", "betterend:pallidium_tiny", "betterend:umbralith"];
const WIDEST: f32 = 47.0;
const LARGEST_ARCH: f32 = 23.0;
const X_AXIS: Vec3 = [1.0, 0.0, 0.0];

/// The middle of the chunk, on its ground, if that is thick enough to hold an arch.
fn foot<L: FeatureLevel>(level: &L, [x, _, z]: [i32; 3]) -> Option<[i32; 3]> {
    let position = on_surface(level, HeightmapKind::WorldSurfaceWg, [x & -16 | 7, 0, z & -16 | 7]);
    is_end_stone(level.block(offset(position, 0, -5, 0))).then_some(position)
}

/// Fills in what of an arch is in a box around its foot.
fn fill_box<L: FeatureLevel>(fill: Fill<'_, L::Random>, level: &mut L, random: &mut L::Random, position: [i32; 3], side: f32) {
    let half = f64::from(if side > WIDEST { WIDEST } else { side }) / 2.0;
    let center = position.map(|axis| f64::from(axis) + 0.5);
    fill.area(level, random, position, center.map(|axis| axis - half), center.map(|axis| axis + half));
}

pub fn arch<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], stone: &ProviderDef) -> bool {
    let stone = stone.state(level, random, origin).block().default_state();
    let Some(position) = foot(level, origin) else {
        return false;
    };
    let big = float_between(10.0, 20.0, random);
    let small = float_between(3.0, 7.0, random);
    let small = if small + big > LARGEST_ARCH { LARGEST_ARCH - big } else { small };
    let shape = Sdf::torus(big, small, stone).rotate(random_flat_vector(random), FRAC_PI_2);
    let noise = OpenSimplexNoise::new(random.next_long());
    let shape = shape.displace(move |at| bumps(&noise, at) as f32 - small * (1.0 - at[1] / big).abs());
    let ground: [BlockState; 5] = UMBRA_GROUND.map(named);
    let fill = Fill::<L::Random>::new(shape).post(move |info, _| {
        if !info.above().is_air() {
            return info.state();
        }
        let [x, _, z] = info.position();
        ground[umbra_depth(x, z) as usize]
    });
    fill_box(fill, level, random, position, (big + small + 3.0) * 2.0);
    true
}

pub fn thin_arch<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], stone: &ProviderDef) -> bool {
    let stone = stone.state(level, random, origin).block().default_state();
    let Some(position) = foot(level, origin) else {
        return false;
    };
    let big = float_between(15.0, 20.0, random);
    let variation = big * 0.3;
    let count = between(2, 4, random);
    let mut shape: Option<Sdf> = None;
    for index in 0..count {
        let small = float_between(0.6, 1.3, random);
        let arch = Sdf::torus(big - random.next_float() * variation, small, stone);
        let angle = (index as f32 - count as f32 * 0.5) * 0.3 + random.next_float() * 0.05 + FRAC_PI_2;
        let arch = arch.rotate(X_AXIS, angle);
        shape = Some(match shape {
            Some(shape) => shape.union(arch),
            None => arch,
        });
    }
    let shape = shape.expect("a thin arch has at least two parts");
    let axis = random_flat_vector(random);
    let shape = shape.rotate(axis, random.next_float() * TAU);
    let noise = OpenSimplexNoise::new(random.next_long());
    let shape = shape
        .map_position(move |at| {
            let [x, y, z] = at.map(|axis| f64::from(axis) * 0.02);
            let bend = [noise.eval_2d(y, z), noise.eval_2d(x, z), noise.eval_2d(x, y)];
            std::array::from_fn(|axis| at[axis] + bend[axis] as f32 * 10.0)
        })
        .displace(move |at| java_clamp((at[1] / big - 0.5) * 3.0, -10.0, 0.0));
    fill_box(Fill::<L::Random>::new(shape), level, random, position, (big + 2.5) * 2.0);
    true
}
