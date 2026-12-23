//! Friends & Foes 5.0.9, with Beekeeper Hut and Flowery Mooblooms, for a modpack build that has them: what the mods do
//! inside the game, where a mod against the mod API cannot reach. Each part names the F&F classes it ports.

pub mod biomes;
pub mod config;
pub mod effects;
pub mod moobloom_variants;
pub mod recipes;
pub mod stronghold;
pub mod villages;

use std::sync::LazyLock;

/// Whether this build has Friends & Foes.
pub fn present() -> bool {
    static PRESENT: LazyLock<bool> = LazyLock::new(|| calcite_data::entity_type_id("friendsandfoes:crab").is_some());
    *PRESENT
}

/// `FriendsAndFoesSoundEvents`: the barnacle's ambient sound is heard 32 blocks away, whatever its volume.
pub fn install_sounds() {
    crate::game::fix_sound_range("friendsandfoes:entity.barnacle.ambient", 32.0);
}
