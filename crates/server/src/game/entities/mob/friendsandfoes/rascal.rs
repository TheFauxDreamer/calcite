//! Friends & Foes' rascal (`RascalEntity`): a brain-driven `AgeableMob` in mineshafts that plays hide and seek. Found
//! three times by the same game, it throws the player a reward and leaves; a player's blows only annoy it, three of
//! them and it vanishes.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_ai::brain::{Memory, MemoryKind};
use calcite_data::{entity_data_layout, entity_type_id};
use calcite_pathfinding::PathType;
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::ageable::Ageable;
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::{Footstep, StepSound};

pub const RASCAL: &str = "friendsandfoes:rascal";
const OWNER: &str = "RascalEntity";
const POSE: &str = "ENTITY_POSE";
const CAUGHT_COUNT: &str = "CAUGHT_COUNT";
const DAMAGE_COUNT: &str = "DAMAGE_COUNT";
const AMBIENT_SOUND: &str = "friendsandfoes:entity.rascal.ambient";
const HURT_SOUND: &str = "friendsandfoes:entity.rascal.hurt";
const DEATH_SOUND: &str = "minecraft:entity.generic.death";
pub const NOD_SOUND: &str = "friendsandfoes:entity.rascal.nod";
pub const REWARD_SOUND: &str = "friendsandfoes:entity.rascal.reward";
pub const DISAPPEAR_SOUND: &str = "friendsandfoes:entity.rascal.disappear";
const REAPPEAR_SOUND: &str = "friendsandfoes:entity.rascal.reappear";
/// Every sound of the rascal's own takes its pitch from F&F's unseeded `java.util.Random`.
const VOICE_PITCH: (f32, f32) = (1.15, 1.3);
const VANISH_PITCH: (f32, f32) = (1.5, 1.6);
const AMBIENT_VOLUME: f32 = 1.5;
const VANISH_VOLUME: f32 = 2.0;
/// `hurtServer`: a third blow from a player and it vanishes.
const DAMAGE_TO_VANISH: i32 = 3;
/// `shouldGiveReward`: the third time it is caught.
pub const CAUGHT_TO_REWARD: i32 = 3;
const PARTICLE_COUNT: usize = 16;
const PARTICLE_SPEED: f32 = 0.1;
const PARTICLE_SPREAD: f64 = 0.02;
const PARTICLE_RISE: f64 = 0.5;
/// `RascalBrain`: ten seconds before it may nod again, and ten of running from whoever found it.
pub const NOD_COOLDOWN: (i32, i32) = (200, 200);
pub const AVOID_TICKS: (i32, i32) = (200, 200);

pub const NOD_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::RascalNodCooldown);

/// `FriendsAndFoesEntityPose`, as the rascal uses it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Idle = 0,
    Nod = 6,
    GiveReward = 7,
}

pub struct Rascal {
    pub ageable: Ageable,
    pub state: RascalState,
}

impl Default for Rascal {
    fn default() -> Rascal {
        Rascal { ageable: Ageable::default(), state: RascalState { ambient_sounds: true, ..RascalState::default() } }
    }
}

/// What the rascal keeps beyond its synched data, which its brain reads too.
#[derive(Default)]
pub struct RascalState {
    /// `ambientSounds`, off while it waits for the player who found it.
    pub ambient_sounds: bool,
    /// `isHidden`: it runs from a player.
    pub hidden: bool,
    /// Whether it has a custom name, which ends the game for it.
    pub named: bool,
}

/// The constructor: rails and water cost it nothing.
pub fn constructed(mob: &mut MobState) {
    for path_type in [PathType::Rail, PathType::UnpassableRail, PathType::Water, PathType::WaterBorder] {
        mob.navigation.malus.set(path_type, 0.0);
    }
}

pub fn kind() -> Option<usize> {
    entity_type_id(RASCAL)
}

/// A slot of the rascal's entity data, found by name, as a modpack build numbers its own.
fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the rascal slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a rascal exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the rascal has {field} in its entity data")) as u8
    })
}

fn serializer(field: &str) -> i32 {
    let kind = kind().expect("a rascal exists where one is asked about");
    i32::from(entity_data_layout(kind)[usize::from(slot(field))].serializer)
}

pub fn pose_value(pose: Pose) -> (u8, EntityValue) {
    (slot(POSE), EntityValue::Id(serializer(POSE), pose as i32))
}

pub fn pose_slot() -> u8 {
    slot(POSE)
}

pub fn caught_slot() -> u8 {
    slot(CAUGHT_COUNT)
}

fn damage_count(data: &SynchedData) -> i32 {
    data.int(slot(DAMAGE_COUNT))
}

pub fn is_rascal(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(&mob.kind, MobKind::Fnf(fnf) if fnf.is_rascal()))
}

fn rascal_state(entity: &Entity) -> Option<&RascalState> {
    match &entity.behavior {
        Behavior::Mob(mob) => match &mob.kind {
            MobKind::Fnf(fnf) => fnf.rascal_state(),
            _ => None,
        },
        _ => None,
    }
}

fn rascal_state_mut(entity: &mut Entity) -> Option<&mut RascalState> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Fnf(fnf) => fnf.rascal_state_mut(),
            _ => None,
        },
        _ => None,
    }
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Death => Some(sound_id(DEATH_SOUND)),
        _ => None,
    }
}

/// A pitch from F&F's own unseeded `java.util.Random`, which no server can match.
pub fn unseeded_pitch((low, high): (f32, f32)) -> f32 {
    let mut random = LegacyRandom::new(calcite_random::unique_seed());
    low + random.next_float() * (high - low)
}

fn own_sound_at(data: &SynchedData, position: [f64; 3], sound: &str, volume: f32, pitch: (f32, f32)) -> Option<Effect> {
    if data.boolean(SILENT) {
        return None;
    }
    let step = Footstep { sound: sound_id(sound).into(), volume, pitch: unseeded_pitch(pitch), position };
    Some(Effect::Sound(step, crate::game::sounds::NEUTRAL))
}

fn own_sound(entity: &Entity, sound: &str, volume: f32, pitch: (f32, f32)) -> Option<Effect> {
    own_sound_at(&entity.data, entity.body.position, sound, volume, pitch)
}

/// `playAmbientSound`: louder than most, and silent while it hides or waits.
pub fn ambient_sound_of(state: &RascalState, data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    if state.hidden || !state.ambient_sounds {
        return None;
    }
    own_sound_at(data, position, AMBIENT_SOUND, AMBIENT_VOLUME, VOICE_PITCH)
}

/// `playHurtSound`'s sound; the hurt it comes from puts off the next ambient sound.
pub fn hurt_sound_of(data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    own_sound_at(data, position, HURT_SOUND, 1.0, VOICE_PITCH)
}

/// `playHurtSound`, which also puts off its next ambient sound.
pub fn hurt_sound(entity: &mut Entity) -> Option<Effect> {
    let sound = own_sound(entity, HURT_SOUND, 1.0, VOICE_PITCH);
    super::super::tick::reset_ambient_sound_time(entity);
    sound
}

/// `playStepSound`: none while it hides.
pub fn step_sound(state: &RascalState) -> StepSound {
    if state.hidden { StepSound::Silent } else { StepSound::Block }
}

/// `ParticleSpawner.spawnParticles`: sixteen of them about it, each placed and pushed by its random.
pub fn particles(entity: &mut Entity, particle: &str) -> Vec<Effect> {
    let size = entity.size();
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    (0..PARTICLE_COUNT)
        .map(|_| {
            let [x, y, z] = entity.body.position;
            let random = &mut entity.random;
            let at = [x + width * (2.0 * random.next_double() - 1.0), y + height * random.next_double() + PARTICLE_RISE, z + width * (2.0 * random.next_double() - 1.0)];
            let spread = [random.next_gaussian() * PARTICLE_SPREAD, random.next_gaussian() * PARTICLE_SPREAD, random.next_gaussian() * PARTICLE_SPREAD];
            Effect::particles(particle, at, 1, spread.map(|axis| axis as f32), PARTICLE_SPEED)
        })
        .collect()
}

/// `hurtServer`: a blow from a player only annoys a rascal without a name, and the third makes it vanish.
pub fn hurt(entity: &mut Entity, source: &DamageSource, effects: &mut Vec<Effect>) -> Option<bool> {
    if !is_rascal(entity) {
        return None;
    }
    let by_player = source.causing.as_ref().is_some_and(|culprit| culprit.player);
    if !by_player || entity.custom_name.is_some() {
        return None;
    }
    effects.extend(hurt_sound(entity));
    effects.extend(particles(entity, "minecraft:angry_villager"));
    let count = damage_count(&entity.data) + 1;
    entity.data.set(slot(DAMAGE_COUNT), EntityValue::Int(count));
    if count >= DAMAGE_TO_VANISH {
        effects.extend(own_sound(entity, DISAPPEAR_SOUND, VANISH_VOLUME, VANISH_PITCH));
        effects.extend(particles(entity, "minecraft:cloud"));
        effects.push(Effect::Discard);
    }
    Some(false)
}

/// The rascal's part of `finalizeSpawn`, after the rest: idle, and ten seconds before it may first nod.
pub fn finalize_spawn(entity: &mut Entity) {
    let (slot, pose) = pose_value(Pose::Idle);
    entity.data.set(slot, pose);
    let cooldown = entity.random.next_int_between_inclusive(NOD_COOLDOWN.0, NOD_COOLDOWN.1);
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let Some(thinker) = mob.thinker.as_mut()
    {
        thinker.mind.memories.set(NOD_COOLDOWN_MEMORY, cooldown);
    }
}

/// `RascalEntity.tick`, before the entity's own: gone if the config turns it off, and back into sight with a sound as
/// its invisibility wears off while it hides.
pub fn tick_start(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_rascal(entity) {
        return;
    }
    if !crate::modded::friendsandfoes::config::config().enable_rascal {
        effects.push(Effect::Discard);
    }
    let named = entity.custom_name.is_some();
    if let Some(state) = rascal_state_mut(entity) {
        state.named = named;
    }
    let hidden = rascal_state(entity).is_some_and(|state| state.hidden);
    let fading = match &entity.behavior {
        Behavior::Mob(mob) => mob.living.effects.get(calcite_data::effect_ids::INVISIBILITY).is_some_and(|effect| effect.duration == 1),
        _ => false,
    };
    if hidden && fading {
        effects.extend(own_sound(entity, REAPPEAR_SOUND, VANISH_VOLUME, VANISH_PITCH));
    }
}
