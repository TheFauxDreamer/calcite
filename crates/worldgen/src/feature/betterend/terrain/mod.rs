//! Better End's rocks, lakes and caves (`org.betterx.betterend.world.features.terrain`).

mod arches;
mod coat;
mod crystals;
mod desert_lake;
mod fixer;
mod geyser;
mod ice_star;
mod island;
mod obsidian;
mod ore_layer;
mod pond;
mod spires;
mod stalactites;
mod sulphur;

use calcite_data::BlockState;

pub use arches::{arch, thin_arch};
pub use coat::{CoatDef, coat};
pub use crystals::{big_aurora_crystal, smaragdant_crystal};
pub use desert_lake::desert_lake;
pub use fixer::fix_blocks;
pub use geyser::geyser;
pub use ice_star::{IceStar, IceStarDef, ice_star};
pub use island::overworld_island;
pub use obsidian::{fallen_pillar, obsidian_boulder, obsidian_pillar_basement};
pub use ore_layer::{OreLayerDef, ore_layer};
pub use pond::pond_with_waterfall;
pub use spires::{floating_spire, spire};
pub use stalactites::{StalactiteClusterDef, StalactiteDef, stalactite, stalactite_cluster};
pub use sulphur::{deposit, is_deposit, sulphur_hill, sulphuric_lake, surface_vent};

use super::ground::{is_end_stone, replaceable_or_plant};
use super::maths::Vec3;
use crate::feature::blocks::block;
use crate::noise::OpenSimplexNoise;

fn named(name: &str) -> BlockState {
    block(name).default_state()
}

fn stone_or_plant(state: BlockState) -> bool {
    is_end_stone(state) || replaceable_or_plant(state)
}

/// How the arches and the spires are roughened.
fn bumps(noise: &OpenSimplexNoise, at: Vec3) -> f64 {
    let [x, y, z] = at.map(f64::from);
    noise.eval(x * 0.1, y * 0.1, z * 0.1).abs() * 3.0 + noise.eval(x * 0.3, y * 0.3 + 100.0, z * 0.3).abs() * f64::from(1.3f32)
}

/// Noise at a shape's own positions, all of them scaled alike.
fn scaled(noise: &OpenSimplexNoise, at: Vec3, scale: f64) -> f64 {
    let [x, y, z] = at.map(|axis| f64::from(axis) * scale);
    noise.eval(x, y, z)
}
