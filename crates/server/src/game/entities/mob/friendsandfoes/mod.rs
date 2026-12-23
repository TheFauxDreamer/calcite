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
pub mod ice_chunk;
pub mod iceologer;
pub mod illusioner;
pub mod moobloom;
mod movement;
pub mod penguin;
pub mod penguin_brain;
pub mod random;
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

/// F&F's `RaidMixin`, around `joinRaid`: its iceologer and illusioner join no raid while the config keeps them out.
pub fn kept_out_of_raids(kind: usize) -> bool {
    let config = crate::modded::friendsandfoes::config::config;
    if calcite_data::entity_type_id(iceologer::ICEOLOGER) == Some(kind) {
        let config = config();
        return !(config.enable_iceologer && config.enable_iceologer_in_raids);
    }
    if calcite_data::entity_type_id(ILLUSIONER) == Some(kind) {
        let config = config();
        return !(config.enable_illusioner && config.enable_illusioner_in_raids);
    }
    false
}

/// F&F's `VillagerHostilesSensorMixin`: villagers fear its illusioner and iceologer within 12 blocks, as vanilla's
/// illusioner.
pub fn villager_hostiles() -> impl Iterator<Item = (u32, f32)> {
    [ILLUSIONER, iceologer::ICEOLOGER].into_iter().filter_map(|name| calcite_data::entity_type_id(name)).map(|kind| (kind as u32, 12.0))
}

/// F&F's own illusioner, which replaces vanilla's.
pub const ILLUSIONER: &str = "friendsandfoes:illusioner";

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
pub fn hurt(entity: &mut Entity, source: &crate::game::play::DamageSource, place: &super::Place, effects: &mut Vec<crate::game::entities::tick::Effect>) -> Option<bool> {
    glare::hurt_prelude(entity);
    let ground = illusioner::Ground { world: place.world, level: place.level, store: place.store };
    tuff_golem::hurt(entity, source, effects).or_else(|| rascal::hurt(entity, source, effects)).or_else(|| illusioner::hurt(entity, source, &ground, effects))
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

/// A Friends & Foes entity that is no mob, behind one arm of `Behavior`.
pub enum FnfEntity {
    IceChunk(ice_chunk::IceChunk),
}

impl FnfEntity {
    pub fn of_type(name: &str) -> bool {
        name == ice_chunk::ICE_CHUNK
    }

    pub fn save(&self, data: &crate::game::entities::data::SynchedData, put: &mut impl FnMut(&str, calcite_nbt::Tag)) {
        match self {
            FnfEntity::IceChunk(chunk) => chunk.save(data, put),
        }
    }

    pub fn load(&mut self, input: &mut crate::game::value_input::Input, data: &mut crate::game::entities::data::SynchedData) {
        match self {
            FnfEntity::IceChunk(chunk) => chunk.load(input, data),
        }
    }

    /// The owner it names, as `traceable_owner` wants it.
    pub fn owner(&self) -> Option<u128> {
        match self {
            FnfEntity::IceChunk(chunk) => chunk.owner,
        }
    }
}

/// What a Friends & Foes entity does to others, which the game applies after its tick.
pub enum FnfEffect {
    /// An iceologer's `SummonIceChunkGoal`: an ice chunk over the target, its owner the caster.
    SummonIceChunk { target: i32 },
    /// An iceologer's `SlowTargetGoal`: `setTicksFrozen`, if the target is alive and can freeze.
    Freeze { target: i32, ticks: i32 },
    /// An ice chunk landing.
    IceChunkHit(ice_chunk::Hit),
    /// One of the illusions an illusioner leaves.
    Illusion(illusioner::IllusionAt),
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
