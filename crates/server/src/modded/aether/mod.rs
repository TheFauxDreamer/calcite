//! The Aether 1.5.11, for a modpack build that has it: what the mod does inside the game, where a mod against the mod
//! API cannot reach. Each part names the Aether classes it ports. docs/AETHER-PLAN.md has the plan.

pub mod config;
pub mod damage;
pub mod data;
pub mod effects;
pub mod loot;
pub mod moa_types;
pub mod player;
pub mod time;

use std::sync::LazyLock;

/// Whether this build has The Aether.
pub fn present() -> bool {
    static PRESENT: LazyLock<bool> = LazyLock::new(|| calcite_data::entity_type_id("aether:moa").is_some());
    *PRESENT
}

const FAST: f64 = 1.0;
const CAPPED_FRICTION: f32 = 0.99;

/// `FrictionCapped`: how slippery a block is to something that moves over it. Quicksoil speeds nothing up past a block a
/// tick.
pub fn friction(state: calcite_data::BlockState, [x, _, z]: [f64; 3]) -> f32 {
    static CAPPED: LazyLock<Vec<calcite_data::Block>> =
        LazyLock::new(|| ["quicksoil", "quicksoil_glass", "quicksoil_glass_pane"].iter().filter_map(|name| calcite_data::Block::from_name(&format!("aether:{name}"))).collect());
    if (x.abs() > FAST || z.abs() > FAST) && CAPPED.contains(&state.block()) { CAPPED_FRICTION } else { state.friction() }
}

/// The payload channels it receives on: its own in the order `Aether.registerPackets` registers them, then the one of
/// Nitrogen, its library, which Fabric starts after it and every mod between the two by name.
pub const OWN_CHANNELS: usize = 20;
pub const CHANNELS: [&str; 21] = [
    "aether:aerbunny_puff",
    "aether:clear_held_item",
    "aether:launch_hammer_projectile",
    "aether:check_for_lore_entry",
    "aether:set_npc_interaction_action",
    "aether:open_accessories",
    "aether:toggle_accessory_visibility",
    "aether:clear_accessories",
    "aether:open_vanilla_inventory",
    "aether:apply_developer_glow_server",
    "aether:remove_developer_glow_server",
    "aether:add_halo_server",
    "aether:remove_halo_server",
    "aether:apply_moa_skin_server",
    "aether:remove_moa_skin_server",
    "aether:sync_step_height",
    "aether:update_sun_altar",
    "aether:sync_aether_player_attachment",
    "aether:sync_aether_time_attachment",
    "aether:sync_phoenix_arrow_attachment",
    "nitrogen_internals:trigger_patreon_info_update",
];

/// Whether worlds that don't know one of the mod's optional data packs enable it, as its config says.
pub fn adds_pack(id: &str) -> Option<bool> {
    match id {
        "builtin/aether_temporary_freezing" => Some(config::config().add_temporary_freezing_automatically),
        "builtin/aether_ruined_portal" => Some(config::config().add_ruined_portal_automatically),
        _ => None,
    }
}

/// What the mod sets up as it initialises, before the world's packs load.
pub fn install() {
    config::load(std::path::Path::new("."));
    crate::players::sun_altar::load();
    let config = config::config();
    calcite_worldgen::feature::aether::set_worldgen_config(calcite_worldgen::feature::aether::WorldgenConfig {
        tall_grass: config.generate_tall_grass,
        holiday_tree_always: config.generate_holiday_tree_always,
        holiday_tree_seasonally: config.generate_holiday_tree_seasonally,
    });
    calcite_physics::set_berry_bush_passable(config.berry_bush_consistency);
    calcite_loot::set_config_flags(config::flag);
}
