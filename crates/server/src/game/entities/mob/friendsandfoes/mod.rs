//! Friends & Foes' mobs, for a modpack build that has the mod. Each module names the F&F class it ports.

use calcite_data::BlockState;
use calcite_protocol::play::EntityValue;

use crate::game::entities::entity::{Behavior, Entity};
use crate::game::play::body::Footstep;

pub mod bee_pollination;
pub mod crab;
pub mod crab_brain;
pub mod eggs;
pub mod fnf;
pub mod moobloom;
mod movement;
pub mod penguin;
pub mod penguin_brain;
pub mod rascal;
pub mod rascal_brain;

/// Whether the entity is one of the mod's mobs behind `MobKind::Fnf`.
pub fn is_fnf(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(mob.kind, super::MobKind::Fnf(_)))
}

/// `playStepSound`, which each of them plays its own way.
pub fn step(entity: &mut Entity, state: BlockState, position: [f64; 3]) -> Option<Footstep> {
    if crab::is_crab(entity) {
        crab::step(entity, state, position)
    } else if penguin::is_penguin(entity) {
        penguin::step(entity, state, position)
    } else {
        None
    }
}

/// The entity data that gives a mob of this type an egg to lay, for those that breed into one.
pub fn egg_value(kind: usize) -> Option<(u8, EntityValue)> {
    if Some(kind) == crab::kind() {
        Some(crab::has_egg_value(true))
    } else if Some(kind) == penguin::kind() {
        Some(penguin::has_egg_value(true))
    } else {
        None
    }
}

/// `hurtServer` of a mob of the mod that overrides it: whether it was hurt, where it decides that itself.
pub fn hurt(entity: &mut Entity, source: &crate::game::play::DamageSource, effects: &mut Vec<crate::game::entities::tick::Effect>) -> Option<bool> {
    rascal::hurt(entity, source, effects)
}

/// The mob's own `getSpeed`, for this tick's navigation, as it is now under water or not.
pub fn override_speed(entity: &mut Entity) {
    let under_water = entity.under_water();
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let super::MobKind::Fnf(fnf) = &mob.kind
    {
        mob.living.speed_override = fnf.speed(mob.baby(), under_water);
    }
}

/// Friends & Foes' own advancement criteria, which its mobs fire for a player.
pub enum FnfCriterion {
    /// `COMPLETE_HIDE_AND_SEEK_GAME`, with the reward thrown.
    HideAndSeek(calcite_items::ItemStack),
}

/// What a Friends & Foes mob keeps beyond its animal, lent to its brain.
#[derive(Default)]
pub struct FnfParts<'a> {
    pub crab: Option<&'a mut crab::CrabState>,
    pub rascal: Option<&'a mut rascal::RascalState>,
}
