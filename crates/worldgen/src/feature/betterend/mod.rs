//! What Better End's blocks, and its libraries' block classes, survive on and turn into beside their neighbours.

mod defs;
mod fill;
mod ground;
mod maths;
pub(super) mod placement;
mod plants;
mod sdf;
mod shape;
mod spline;
mod surface;
mod survive;
mod terrain;
mod trees;
mod zone;

pub use defs::{BetterEndDef, grow_feature};
pub use plants::{grow_adult, neon_cactus_random_tick};
pub use shape::{BetterEnd, cactus_bottom, pedestal_holds_items, stacked_pedestal};
pub use terrain::{CoatDef, IceStarDef, OreLayerDef, StalactiteClusterDef, StalactiteDef};
pub use survive::{BetterEndSurvive, is_cube_leaves, is_decoration_support, terrain_survives};
pub(super) use shape::update_shape;
pub(super) use survive::{can_survive, is_ground};
