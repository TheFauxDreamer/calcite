//! Better End 26.401.4, for a modpack build that has it: what the mod does inside the game, where a mod against the mod
//! API cannot reach. Its blocks are in `world/modded/betterend`. Each part names the classes it ports.

pub mod biome_modifications;
pub mod config;
pub mod end_generator;
pub mod end_tags;
pub mod landmarks;
pub mod portals;
pub mod pottable;
mod world_config;

use std::sync::LazyLock;

/// Whether this build has Better End.
pub fn present() -> bool {
    static PRESENT: LazyLock<bool> = LazyLock::new(|| calcite_data::Block::from_name("betterend:infusion_pedestal").is_some());
    *PRESENT
}
