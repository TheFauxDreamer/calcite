use std::sync::atomic::{AtomicBool, Ordering};

use calcite_data::{BlockState, Direction};

use super::super::fill::Fill;
use super::super::ground::ray;
use super::super::sdf::{Block, Sdf};
use super::super::surface::under_material;
use super::super::zone::Zone;
use super::named;
use crate::feature::blocks::{above, below, relative};
use crate::feature::level::FeatureLevel;
use crate::feature::traits::{can_be_replaced, is_liquid};
use crate::noise::OpenSimplexNoise;

/// Whether an island has been over water: Better End never sets the block for their tops back.
static GRAVEL_TOPS: AtomicBool = AtomicBool::new(false);

pub fn overworld_island<L: FeatureLevel>(level: &mut L, random: &mut L::Random, center: [i32; 3]) -> bool {
    let ground = relative(center, Direction::Down, ray(level, center, Direction::Down, 10) + 1);
    let under = if is_liquid(level.block(above(ground))) {
        GRAVEL_TOPS.store(true, Ordering::Relaxed);
        named("minecraft:stone")
    } else {
        under_material(level.biome(ground))
    };
    let top = named(if GRAVEL_TOPS.load(Ordering::Relaxed) { "minecraft:gravel" } else { "minecraft:grass_block" });
    let block = move |[_, y, _]: [i32; 3]| match y.cmp(&center[1]) {
        std::cmp::Ordering::Greater => BlockState::AIR,
        std::cmp::Ordering::Equal => top,
        std::cmp::Ordering::Less => under,
    };
    let noise = OpenSimplexNoise::new(level.seed());
    let island = Sdf::capped_cone(0.0, 6.0, 4.0, Block::At(std::rc::Rc::new(block))).translate(0.0, -2.0, 0.0).displace(move |at| {
        let [dx, dy, dz] = at.map(f32::abs);
        if dy < 2.0 && (dx < 3.0 || dz < 3.0) {
            return 0.0;
        }
        let [x, y, z] = std::array::from_fn(|axis| f64::from(center[axis] as f32 + at[axis]));
        noise.eval(x, y, z) as f32
    });
    Fill::<L::Random>::new(island)
        .replacing(|state| is_liquid(state) || can_be_replaced(state))
        .within(Zone::of(level))
        .from(level, random, below(center));
    true
}
