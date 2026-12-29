//! What Better End's blocks, and its libraries' block classes, survive on and turn into beside their neighbours.

mod defs;
pub mod fill;
pub mod ground;
pub mod maths;
pub(super) mod placement;
mod plants;
pub mod sdf;
mod shape;
mod spline;
pub mod surface;
mod survive;
mod terrain;
mod trees;
pub mod zone;

pub use defs::{BetterEndDef, grow_feature};
pub use plants::{end_lotus_drawn, lotus_shape, grow_adult, neon_cactus_random_tick};
pub use shape::{BetterEnd, cactus_bottom, pedestal_holds_items, stacked_pedestal};
pub use terrain::{CoatDef, IceStar, IceStarDef, deposit, fix_blocks, is_deposit, OreLayerDef, StalactiteClusterDef, StalactiteDef};
pub use survive::{BetterEndSurvive, double_plant_stays, is_cube_leaves, is_decoration_support, terrain_survives};
pub use trees::giant_mossy_glowshroom;
pub(super) use shape::update_shape;
pub(super) use survive::{can_survive, is_ground};
