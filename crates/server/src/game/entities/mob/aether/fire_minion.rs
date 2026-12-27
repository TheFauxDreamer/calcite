//! `FireMinion`: what the Sun Spirit calls to its side.

use calcite_ai::{HurtByTargetGoal, MeleeAttackGoal, MoveTowardsRestrictionGoal, NearestAttackableTargetGoal, Prey, RandomLookAroundGoal, RandomStrollGoal};

use super::super::MobState;
use super::moa::ContinuousMelee;
use crate::game::play::DamageSource;

pub const FIRE_MINION: &str = "aether:fire_minion";
const SUN_SPIRIT: &str = "aether:sun_spirit";
const SNOWBALL: &str = "minecraft:snowball";
const SPEED: f64 = 1.5;
const SNOWBALL_BONUS: f32 = 3.0;

pub fn constructed(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(3, Box::new(ContinuousMelee { melee: MeleeAttackGoal::new(SPEED, true), speed: SPEED }));
    goals.add_goal(4, Box::new(MoveTowardsRestrictionGoal::new(1.0)));
    goals.add_goal(5, Box::new(RandomStrollGoal::falling(1.0)));
    goals.add_goal(6, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::new()));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
}

fn named(kind: usize, name: &str) -> bool {
    calcite_data::entity_types()[kind].name == name
}

/// How much more a snowball hurts it.
pub fn extra_damage(source: &DamageSource) -> f32 {
    if source.direct.as_ref().is_some_and(|direct| named(direct.kind, SNOWBALL)) { SNOWBALL_BONUS } else { 0.0 }
}

/// Its master can't hurt it.
pub fn spared(source: &DamageSource) -> bool {
    source.causing.as_ref().is_some_and(|causing| named(causing.kind, SUN_SPIRIT))
}
