//! What Better End's blocks, and its libraries' block classes, survive on and turn into beside their neighbours.

pub(super) mod placement;
mod shape;
mod survive;

pub use shape::{BetterEnd, cactus_bottom, pedestal_holds_items, stacked_pedestal};
pub use survive::{BetterEndSurvive, is_cube_leaves, is_decoration_support, terrain_survives};
pub(super) use shape::update_shape;
pub(super) use survive::{can_survive, is_ground};
