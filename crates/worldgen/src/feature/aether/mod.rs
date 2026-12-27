//! The Aether's placement modifiers, tree parts and features.

pub(crate) mod kinds;
pub(crate) mod placement;
pub(crate) mod trees;

use std::sync::RwLock;

/// The server config entries world generation reads, by their config path.
pub struct WorldgenConfig {
    pub tall_grass: bool,
    pub holiday_tree_always: bool,
    pub holiday_tree_seasonally: bool,
}

static CONFIG: RwLock<WorldgenConfig> = RwLock::new(WorldgenConfig { tall_grass: true, holiday_tree_always: false, holiday_tree_seasonally: true });

pub fn set_worldgen_config(config: WorldgenConfig) {
    *CONFIG.write().expect("nothing panics holding the Aether's worldgen config") = config;
}

/// `BlockLogicUtil.isOutOfBounds`.
pub fn is_out_of_bounds([x, _, z]: [i32; 3], [center_x, center_z]: [i32; 2]) -> bool {
    ((x >> 4) - center_x).abs() > 1 || ((z >> 4) - center_z).abs() > 1
}
