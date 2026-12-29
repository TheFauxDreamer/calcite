use std::f32::consts::PI;

use calcite_data::BlockState;
use calcite_math::{acos, cos, sin};
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::maths::{Vec3, between, dot, float_between, length, length_squared};
use super::super::sdf::Sdf;
use super::super::zone::Zone;
use super::named;
use crate::feature::level::FeatureLevel;

const UP: Vec3 = [0.0, 1.0, 0.0];

pub struct IceStarDef {
    pub min_size: f32,
    pub max_size: f32,
    pub min_count: i32,
    pub max_count: i32,
}

pub fn ice_star<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], def: &IceStarDef) -> bool {
    let star = IceStar::draw(random, def);
    let start = |axis: usize| origin[axis] >> 4 << 4;
    let x = start(0) + random.next_int_bounded(16);
    let y = between(32, 128, random);
    let center = [x, y, start(2) + random.next_int_bounded(16)];
    if let Some(star) = star {
        star.fill(center).within(Zone::of(level)).from(level, random, center);
    }
    true
}

/// A ball of spikes, icier the deeper in.
pub struct IceStar {
    shape: Sdf<'static>,
    layers: [(f32, BlockState); 3],
    spread: f32,
}

impl IceStar {
    /// None without a single spike.
    pub fn draw(random: &mut impl RandomSource, def: &IceStarDef) -> Option<IceStar> {
        let size = float_between(def.min_size, def.max_size, random);
        let count = between(def.min_count, def.max_count, random);
        let spike = Sdf::capped_cone(3.0 + (size - 5.0) * 0.2, 0.0, size, named("betterend:dense_snow")).translate(0.0, size - 0.5, 0.0);
        let shape = points(count).into_iter().map(|point| aim(&spike, point)).reduce(Sdf::union)?;
        let layers = [
            (size * 0.7, named("betterend:ancient_emerald_ice")),
            (size * 0.9, named("betterend:dense_emerald_ice")),
            (if size < 7.0 { size * 5.0 } else { size * 1.3 }, named("betterend:emerald_ice")),
        ];
        Some(IceStar { shape, layers, spread: size * 0.3 })
    }

    pub fn fill<R: RandomSource>(self, center: [i32; 3]) -> Fill<'static, R> {
        let IceStar { shape, layers, spread } = self;
        Fill::new(shape.clone()).post(move |info, random: &mut R| {
            let position = info.position();
            let at: Vec3 = std::array::from_fn(|axis| (position[axis] - center[axis]) as f32);
            let distance = length(at) + shape.distance(at, random) * 0.4 + random.next_float() * spread;
            layers.iter().find(|(radius, _)| distance < *radius).map_or(info.state(), |&(_, ice)| ice)
        })
    }
}

/// Points spread evenly over a sphere, along a spiral.
fn points(count: i32) -> Vec<Vec3> {
    let turn = (std::f64::consts::PI * (3.0 - 5.0f64.sqrt())) as f32;
    let last = (count - 1) as f32;
    let point = |index: i32| {
        let y = 1.0 - index as f32 / last * 2.0;
        let radius = f64::from(1.0 - y * y).sqrt() as f32;
        let angle = f64::from(turn * index as f32);
        [cos(angle) as f32 * radius, y, sin(angle) as f32 * radius]
    };
    (0..count).map(point).collect()
}

fn aim<'a>(spike: &Sdf<'a>, point: Vec3) -> Sdf<'a> {
    let point = normalize(point);
    let sizes = length_squared(UP) * length_squared(point);
    let angle = acos(f64::from(dot(UP, point)) / f64::from(sizes).sqrt()) as f32;
    if angle > 0.01 && angle < 3.14 {
        spike.clone().rotate(normalize(cross(UP, point)), angle)
    } else if angle > 1.0 {
        spike.clone().rotate(UP, PI)
    } else {
        spike.clone()
    }
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(vector: Vec3) -> Vec3 {
    let length = length(vector);
    if length > 0.0 { vector.map(|axis| axis / length) } else { vector }
}
