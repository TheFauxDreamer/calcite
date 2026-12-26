//! The Aether 1.5.11, for a modpack build that has it: what the mod does inside the game, where a mod against the mod
//! API cannot reach. Each part names the Aether classes it ports. docs/AETHER-PLAN.md has the plan.

pub mod config;
pub mod data;
pub mod loot;

use std::sync::LazyLock;

/// Whether this build has The Aether.
pub fn present() -> bool {
    static PRESENT: LazyLock<bool> = LazyLock::new(|| calcite_data::entity_type_id("aether:moa").is_some());
    *PRESENT
}

/// What the mod sets up as it initialises, before the world's packs load.
pub fn install() {
    config::load(std::path::Path::new("."));
    let config = config::config();
    calcite_worldgen::feature::aether::set_worldgen_config(calcite_worldgen::feature::aether::WorldgenConfig {
        tall_grass: config.generate_tall_grass,
        holiday_tree_always: config.generate_holiday_tree_always,
        holiday_tree_seasonally: config.generate_holiday_tree_seasonally,
    });
    calcite_physics::set_berry_bush_passable(config.berry_bush_consistency);
    calcite_loot::set_config_flags(config::flag);
}
