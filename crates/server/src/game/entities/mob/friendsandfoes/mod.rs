//! Friends & Foes' mobs, for a modpack build that has the mod. Each module names the F&F class it ports.

use calcite_data::BlockState;
use calcite_protocol::play::EntityValue;

use crate::game::entities::entity::{Behavior, Entity};
use crate::game::play::body::Footstep;

pub mod barnacle;
pub mod barnacle_brain;
pub mod bee_pollination;
pub mod crab;
pub mod crab_brain;
pub mod eggs;
pub mod fnf;
pub mod glare;
pub mod glare_brain;
pub mod moobloom;
mod movement;
pub mod penguin;
pub mod penguin_brain;
pub mod rascal;
pub mod rascal_brain;
pub mod tuff_golem;
pub mod tuff_golem_brain;

/// Whether the entity is one of the mod's mobs behind `MobKind::Fnf`.
pub fn is_fnf(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(mob.kind, super::MobKind::Fnf(_)))
}

/// `travel` of a mob of the mod that overrides it.
pub fn travel(
    entity: &mut Entity,
    around: (&crate::game::entities::Entities, &[calcite_ai::PlayerGlimpse]),
    place: &crate::game::play::body::Place,
    physique: &crate::game::play::body::Physique,
    motion: ([f32; 3], f32),
) -> bool {
    penguin::travel(entity, place, physique, motion) || glare::travel(entity, place, physique, motion) || barnacle::travel(entity, around, place, physique, motion)
}

/// A mob of the mod whose `getTarget` is its brain's attack target: the barnacle.
pub fn targets_from_brain(kind: usize) -> bool {
    barnacle::kind() == Some(kind)
}

/// `playStepSound`, which each of them plays its own way.
pub fn step(entity: &mut Entity, (state, above): (BlockState, BlockState), position: [f64; 3]) -> Option<Footstep> {
    if crab::is_crab(entity) {
        crab::step(entity, state, position)
    } else if penguin::is_penguin(entity) {
        penguin::step(entity, state, position)
    } else if tuff_golem::is_tuff_golem(entity) {
        tuff_golem::step(entity, state, above, position)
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

/// `canMate`, where a mob of the mod asks more: a glare mates only tamed, with a tamed glare that stands.
pub fn may_mate(ctx: &super::view::MobCtx<'_>, partner: i32) -> bool {
    if ctx.fnf.glare.is_none() {
        return true;
    }
    let Some(other) = ctx.store.get(partner) else {
        return false;
    };
    ctx.fnf_tame() && super::fauna::is_tame(&other.data) && !super::fauna::in_sitting_pose(&other.data)
}

/// What a mob of the mod does as it breeds, before vanilla's part: a glare's `getBreedOffspring` resets its own
/// cooldowns, drawn from its random.
pub fn before_breeding(ctx: &mut super::view::MobCtx<'_>) {
    if ctx.fnf.glare.is_some() {
        glare_brain::reset_cooldowns(ctx);
    }
}

/// `MovementUtil.stopMovement`, for a mob whose turn is not now.
pub fn stop_movement(mob: &mut super::view::MobCtx<'_>) {
    mob.fnf_stop_movement(false);
}

/// `hurtServer` of a mob of the mod that overrides it: whether it was hurt, where it decides that itself.
pub fn hurt(entity: &mut Entity, source: &crate::game::play::DamageSource, effects: &mut Vec<crate::game::entities::tick::Effect>) -> Option<bool> {
    glare::hurt_prelude(entity);
    tuff_golem::hurt(entity, source, effects).or_else(|| rascal::hurt(entity, source, effects))
}

/// The mob's own `getSpeed`, for this tick's navigation, as it is now under water or not.
pub fn override_speed(entity: &mut Entity) {
    let under_water = entity.under_water();
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let super::MobKind::Fnf(fnf) = &mob.kind
    {
        let holding = mob.equipment.get(calcite_items::EquipmentSlot::MainHand).is_some();
        mob.living.speed_override = fnf.speed(mob.baby(), under_water, holding);
    }
}

/// Friends & Foes' own advancement criteria, which its mobs fire for a player.
pub enum FnfCriterion {
    /// `COMPLETE_HIDE_AND_SEEK_GAME`, with the reward thrown.
    HideAndSeek(calcite_items::ItemStack),
    /// `TAME_GLARE`.
    TameGlare,
}

/// What a Friends & Foes mob keeps beyond its animal, lent to its brain.
#[derive(Default)]
pub struct FnfParts<'a> {
    pub crab: Option<&'a mut crab::CrabState>,
    pub rascal: Option<&'a mut rascal::RascalState>,
    pub glare: Option<&'a mut glare::GlareState>,
    pub pet: Option<&'a mut super::fauna::Pet>,
    pub tuff_golem: Option<&'a mut tuff_golem::TuffGolemState>,
    pub barnacle: Option<&'a mut barnacle::BarnacleState>,
}
