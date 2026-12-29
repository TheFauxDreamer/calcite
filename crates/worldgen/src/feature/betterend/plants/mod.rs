//! Better End's plants (`org.betterx.betterend.world.features`), and what grows of them later.

mod cactus;
mod hanging;
mod scatter;
mod seeds;
mod small;
mod walls;

pub use cactus::{place as neon_cactus, random_tick as neon_cactus_random_tick};
pub use hanging::{hanging_plants, vines};
pub use scatter::{
    blue_vines, double_plants, end_lilies, end_lotuses, end_lotus_leaves, filaluxes, glowing_pillars, hydraluxes, lanceleaves, menger_sponges, single_plants,
    underwater_plants,
};
pub use seeds::{end_lotus_drawn, grow_adult, lotus_shape};
pub use small::{cave_pumpkin, large_amaranita, lumecorn, silk_moth_nest, single_block};
pub use walls::wall_plants;

use super::fill::set;
use super::ground::ray;
