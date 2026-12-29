use calcite_data::BlockState;

use super::super::fill::Fill;
use super::super::ground::known;
use super::super::maths::{between, floor};
use super::super::sdf::Sdf;
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

pub struct OreLayerDef {
    pub state: BlockState,
    pub radius: f32,
    pub min_y: i32,
    pub max_y: i32,
}

pub fn ore_layer<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], def: &OreLayerDef) -> bool {
    let radius = def.radius * 0.5;
    let reach = floor(f64::from(radius + 1.0));
    let (from, to) = ((reach - 16).max(0), (31 - reach).min(15));
    let x = between(from, to, random) + origin[0];
    let z = between(from, to, random) + origin[2];
    let y = between(def.min_y, def.max_y, random);
    let noise = OpenSimplexNoise::new(level.seed());
    let layer = Sdf::sphere(radius, def.state).scale3(1.0, 0.2, 1.0).map_position(move |[x, y, z]| {
        let along = |at: f32, axis: usize| f64::from(at + origin[axis] as f32) * 0.1;
        [x, y + noise.eval_2d(along(x, 0), along(z, 2)) as f32 * 8.0, z]
    });
    Fill::<L::Random>::new(layer).replacing(|state| state.block() == known().end_stone.block()).from(level, random, [x, y, z]);
    true
}
