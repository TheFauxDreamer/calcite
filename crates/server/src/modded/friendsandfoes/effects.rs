//! `FriendsAndFoesStatusEffects`: the reach effect, as long as the config says when the server starts, and a first-tier
//! power of the beacon (`registerBeaconEffects`).

use std::sync::LazyLock;

const MOB_EFFECTS: &str = "minecraft:mob_effect";
const REACH: &str = "friendsandfoes:reach";

fn reach() -> Option<usize> {
    static REACH_EFFECT: LazyLock<Option<usize>> = LazyLock::new(|| calcite_data::entry_id(MOB_EFFECTS, REACH).map(|id| id as usize));
    *REACH_EFFECT
}

/// `ReachStatusEffect`: its block interaction range modifier is `reachingStatusEffectModifier`, not what the
/// extraction's config said.
pub fn modifier_amount(effect: usize) -> Option<f64> {
    (super::present() && reach() == Some(effect)).then(|| f64::from(super::config::config().reaching_status_effect_modifier))
}

/// The beacon tier, from 0, of an effect F&F adds to the beacon: reach, at the first.
pub fn beacon_tier(effect: usize) -> Option<usize> {
    (super::present() && reach() == Some(effect)).then_some(0)
}
