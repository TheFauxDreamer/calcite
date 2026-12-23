//! Friends & Foes' barnacle (`BarnacleEntity`): a brain-driven `Monster` of the deep ocean. It hides in kelp and
//! seagrass on the sea floor, keeps away from axolotls and pufferfish, hunts fish and squid, and grabs a player in the
//! water with its tentacle, or the boat they ride, to drag them down and bite.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_ai::brain::{GlobalPos, Memory, MemoryKind};
use calcite_ai::{LookStyle, MoveStyle, SmoothSwimming};
use calcite_data::data_serializers::OPTIONAL_UNSIGNED_INT;
use calcite_data::{BlockState, entity_data_layout, entity_type_id};
use calcite_pathfinding::{NavigationKind, PathType};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::hurt::{Place as HurtPlace, hurt as hurt_mob};
use super::super::living::health;
use super::super::navigation::Navigation;
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::{Footstep, Physique, Place};
use crate::game::spawning::SpawnView;

pub const BARNACLE: &str = "friendsandfoes:barnacle";
const OWNER: &str = "BarnacleEntity";
const POSE: &str = "ENTITY_POSE";
const TENTACLE_TARGET: &str = "TENTACLE_TARGET_ID";
const NO_TENTACLE_TARGET: i32 = 0;
const AMBIENT_SOUND: &str = "friendsandfoes:entity.barnacle.ambient";
const HURT_SOUND: &str = "friendsandfoes:entity.barnacle.hurt";
const DEATH_SOUND: &str = "friendsandfoes:entity.barnacle.death";
const ATTACK_SOUND: &str = "friendsandfoes:entity.barnacle.attack";
/// `playAmbientSound`, `playHurtSound` and `playAttackSound`: half volume, at pitches from F&F's own unseeded random.
const VOLUME: f32 = 0.5;
const VOICE_PITCH: (f32, f32) = (1.25, 1.45);
const ATTACK_PITCH: (f32, f32) = (1.45, 1.55);
/// `getAmbientSoundInterval`.
pub const AMBIENT_INTERVAL: i32 = 160;
/// `xpReward`.
pub const EXPERIENCE: i32 = 10;
/// `getMaxHeadXRot` and `getMaxHeadYRot`: it turns its whole body, never its head.
pub const MAX_HEAD_ROT: i32 = 1;
const LOOK_FROM_CENTER: i32 = 20;
const SMOOTH_SWIMMING: SmoothSwimming =
    SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water_speed_modifier: 0.1, outside_water_speed_modifier: 0.5, apply_gravity: false };
/// `travel` under water: its own drag, and a slow sink while it neither targets nor holds anything.
const WATER_DRAG: f64 = 0.9;
const SINK: f64 = 0.005;
/// `baseTick`: out of water it loses a breath a tick and drowns at -20; in water it has 300.
const WATER_AIR: i32 = 300;
const DROWNED_AIR: i32 = -20;
const DROWN_DAMAGE: f32 = 2.0;
/// `ATTACK_ANIMATION_DURATION`: `AnimationMath.toLengthInTicks(0.3333F)`, `ceil(0.3333 * 20) + 1`.
pub const ATTACK_ANIMATION_TICKS: i32 = 8;
/// `getMouthPosition`: from the middle of its body, a little past its edge toward what it holds.
const BODY_CENTER: f64 = 0.5625;
const MOUTH_REACH: f64 = 1.03125;
/// `Vec3.normalize`: shorter than this, a vector has no direction.
const NO_LENGTH: f64 = 1.0e-5f32 as f64;
/// `getWalkTargetValue`.
const HIDING_SPOT_VALUE: f32 = 20.0;
const WATER_VALUE: f32 = 10.0;
/// `BarnacleBrain`: cooldowns, in ticks.
pub const TENTACLE_COOLDOWN: (i32, i32) = (400, 800);
pub const TENTACLE_RETRY_COOLDOWN: (i32, i32) = (60, 120);
pub const HIDING_SPOT_COOLDOWN: (i32, i32) = (200, 1200);
pub const HIDING_SPOT_BLOCKS: &str = "friendsandfoes:barnacle_hiding_spot_blocks";
pub const PREY: &str = "friendsandfoes:barnacle_prey";
pub const AVOID_TARGETS: &str = "friendsandfoes:barnacle_avoid_targets";
const BLOCK_REGISTRY: &str = "minecraft:block";

pub const TENTACLE_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::BarnacleTentacleAttackCooldown);
pub const HIDING_SPOT: Memory<GlobalPos> = Memory::of(MemoryKind::BarnacleHidingSpotPos);
pub const HIDING_SPOT_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::BarnacleHidingSpotLocatingCooldown);

/// `FriendsAndFoesEntityPose`, as the barnacle uses it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pose {
    Idle = 0,
    TentacleAttack = 14,
    Attack = 15,
}

impl Pose {
    fn of(id: i32) -> Pose {
        match id {
            14 => Pose::TentacleAttack,
            15 => Pose::Attack,
            _ => Pose::Idle,
        }
    }
}

#[derive(Default)]
pub struct Barnacle {
    pub state: BarnacleState,
}

/// What the barnacle keeps beyond its synched data, which its brain reads too.
#[derive(Default)]
pub struct BarnacleState {
    /// `attackAnimationTicks`: how much longer its bite shows, after which it is idle again.
    pub attack_animation_ticks: i32,
}

/// The constructor: free to path through water, the axolotl's smooth swimming at its own turn, a look control that
/// turns its body, and a navigation bound to water.
pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::WaterBound { allow_breaching: false }, &mob.living);
    mob.navigation.malus.set(PathType::Water, 0.0);
    mob.controls.movement.style = MoveStyle::SmoothSwimming(SMOOTH_SWIMMING);
    mob.controls.look.style = LookStyle::SmoothSwimming { max_y_rot_from_center: LOOK_FROM_CENTER };
}

pub fn kind() -> Option<usize> {
    entity_type_id(BARNACLE)
}

/// A slot of the barnacle's entity data, found by name, as a modpack build numbers its own.
fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the barnacle slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a barnacle exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the barnacle has {field} in its entity data")) as u8
    })
}

fn serializer(field: &str) -> i32 {
    let kind = kind().expect("a barnacle exists where one is asked about");
    i32::from(entity_data_layout(kind)[usize::from(slot(field))].serializer)
}

pub fn pose_slot() -> u8 {
    slot(POSE)
}

pub fn tentacle_slot() -> u8 {
    slot(TENTACLE_TARGET)
}

pub fn pose_value(pose: Pose) -> (u8, EntityValue) {
    (slot(POSE), EntityValue::Id(serializer(POSE), pose as i32))
}

pub fn pose_of(value: &EntityValue) -> Option<Pose> {
    match value {
        EntityValue::Id(_, id) => Some(Pose::of(*id)),
        _ => None,
    }
}

/// `TENTACLE_TARGET_ID`: the id of what its tentacle holds, as an optional unsigned int, one more than the id.
pub fn tentacle_target_of(value: &EntityValue) -> Option<i32> {
    match value {
        EntityValue::Id(_, id) if *id != NO_TENTACLE_TARGET => Some(id - 1),
        _ => None,
    }
}

pub fn tentacle_target(data: &SynchedData) -> Option<i32> {
    tentacle_target_of(data.get(slot(TENTACLE_TARGET)))
}

pub fn tentacle_value(target: Option<i32>) -> (u8, EntityValue) {
    (slot(TENTACLE_TARGET), EntityValue::Id(i32::from(OPTIONAL_UNSIGNED_INT), target.map_or(NO_TENTACLE_TARGET, |id| id + 1)))
}

pub fn is_barnacle(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(&mob.kind, MobKind::Fnf(fnf) if fnf.is_barnacle()))
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Death => Some(sound_id(DEATH_SOUND)),
        _ => None,
    }
}

/// A pitch from F&F's own unseeded `java.util.Random`, which no server can match.
fn unseeded_pitch((low, high): (f32, f32)) -> f32 {
    let mut random = LegacyRandom::new(calcite_random::unique_seed());
    low + random.next_float() * (high - low)
}

fn sound_at(data: &SynchedData, position: [f64; 3], sound: &str, pitch: (f32, f32)) -> Option<Effect> {
    if data.boolean(SILENT) {
        return None;
    }
    let step = Footstep { sound: sound_id(sound).into(), volume: VOLUME, pitch: unseeded_pitch(pitch), position };
    Some(Effect::Sound(step, super::super::monster::HOSTILE))
}

/// `playAmbientSound`: quiet, at an unseeded pitch, heard 32 blocks away whatever its volume.
pub fn ambient_sound(data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    sound_at(data, position, AMBIENT_SOUND, VOICE_PITCH)
}

/// `playHurtSound`: quiet, at an unseeded pitch; it puts off the next ambient sound as any mob's does.
pub fn hurt_sound(data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    sound_at(data, position, HURT_SOUND, VOICE_PITCH)
}

/// `playAttackSound`, after a bite that hurt: quiet, at an unseeded pitch.
pub fn attack_sound(entity: &Entity) -> Option<(Footstep, i32)> {
    if !is_barnacle(entity) || entity.data.boolean(SILENT) {
        return None;
    }
    let step = Footstep { sound: sound_id(ATTACK_SOUND).into(), volume: VOLUME, pitch: unseeded_pitch(ATTACK_PITCH), position: entity.body.position };
    Some((step, super::super::monster::HOSTILE))
}

/// `BarnacleEntity.tick`, before the entity's own: a barnacle the config turns off goes.
pub fn tick_start(entity: &Entity, effects: &mut Vec<Effect>) {
    if is_barnacle(entity) && !crate::modded::friendsandfoes::config::config().enable_barnacle {
        effects.push(Effect::Discard);
    }
}

/// `baseTick`, after the rest: in water it has all its breath; out of it, it loses a breath a tick from what it had
/// before the tick, and drowns once it runs out.
pub fn handle_air_supply(entity: &mut Entity, before: i32, place: &HurtPlace, effects: &mut Vec<Effect>) {
    if !is_barnacle(entity) {
        return;
    }
    let alive = !entity.removed && health(&entity.data) > 0.0;
    if !alive || entity.in_water() {
        entity.data.set_air(WATER_AIR);
        return;
    }
    entity.data.set_air(before - 1);
    if entity.data.air() == DROWNED_AIR {
        entity.data.set_air(0);
        hurt_mob(entity, &DamageSource::of(calcite_data::damage_type_ids::DROWN.get()), DROWN_DAMAGE, place, effects);
    }
}

/// `travel` under water: it swims at its own speed with its own drag, and sinks slowly while it neither targets nor
/// holds anything. `getTarget` is its brain's attack target, as a mob may attack it (`asValidTarget`): one that just
/// died no longer counts.
pub fn travel(
    entity: &mut Entity,
    around: (&crate::game::entities::Entities, &[calcite_ai::PlayerGlimpse]),
    place: &Place,
    physique: &Physique,
    (input, speed): ([f32; 3], f32),
) -> bool {
    if !is_barnacle(entity) || !entity.in_water() {
        return false;
    }
    let targeting = super::super::hostility::checked_target(entity, around, place.world.difficulty).is_some();
    let busy = targeting || tentacle_target(&entity.data).is_some();
    let body = &mut entity.body;
    body.move_relative(speed, input);
    let delta = body.delta;
    body.move_by(place, physique, delta);
    body.delta = body.delta.map(|axis| axis * WATER_DRAG);
    if !busy {
        body.delta[1] -= SINK;
    }
    true
}

/// `getWalkTargetValue`: kelp and seagrass most, then any water, else a monster's dislike of light.
pub fn walk_target_value(level: &dyn SpawnView, block: [i32; 3]) -> f32 {
    let state = level.block(block);
    if in_block_tag(HIDING_SPOT_BLOCKS, state) {
        HIDING_SPOT_VALUE
    } else if state.fluid().is_water() {
        WATER_VALUE
    } else {
        super::super::monster::walk_target_value(level, block)
    }
}

fn in_block_tag(tag: &str, state: BlockState) -> bool {
    calcite_data::tagged(BLOCK_REGISTRY, tag, u32::from(state.block().id()))
}

/// `isHidingSpot`: kelp or seagrass on the sea floor, with water above it and none below.
pub fn is_hiding_spot(block: impl Fn([i32; 3]) -> BlockState, [x, y, z]: [i32; 3]) -> bool {
    in_block_tag(HIDING_SPOT_BLOCKS, block([x, y, z])) && block([x, y + 1, z]).fluid().is_water() && !block([x, y - 1, z]).fluid().is_water()
}

/// `hurtServer`, once hurt: a hit while its tentacle holds something makes it let go for 20 to 40 seconds, by its own
/// random. Its anger at the attacker comes from its brain, after.
pub fn hurt(entity: &mut Entity) {
    if !is_barnacle(entity) || tentacle_target(&entity.data).is_none() {
        return;
    }
    let cooldown = entity.random.next_int_between_inclusive(TENTACLE_COOLDOWN.0, TENTACLE_COOLDOWN.1);
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let Some(thinker) = mob.thinker.as_mut()
    {
        thinker.mind.memories.set(TENTACLE_COOLDOWN_MEMORY, cooldown);
    }
}

/// `getTentacleHoldPosition`: a boat by its feet, anything else by its middle.
pub fn hold_position(position: [f64; 3], height: f32, boat: bool) -> [f64; 3] {
    let [x, y, z] = position;
    if boat { position } else { [x, y + f64::from(height) * 0.5, z] }
}

/// `Vec3.normalize`.
pub fn normalized([x, y, z]: [f64; 3]) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length < NO_LENGTH { [0.0; 3] } else { [x / length, y / length, z / length] }
}

pub fn length([x, y, z]: [f64; 3]) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

/// `getMouthPosition`: toward what its tentacle holds, or the way its body faces if it holds nothing (or holds it at
/// its very middle).
pub fn mouth_position(position: [f64; 3], y_body_rot: f32, held: Option<[f64; 3]>) -> [f64; 3] {
    let [x, y, z] = position;
    let center = [x, y + BODY_CENTER, z];
    let mut direction = held.map_or([0.0; 3], |held| normalized([held[0] - center[0], held[1] - center[1], held[2] - center[2]]));
    if direction == [0.0; 3] {
        let yaw = y_body_rot * calcite_java::mth::DEG_TO_RAD;
        direction = [f64::from(-calcite_java::mth::sin(f64::from(yaw))), 0.0, f64::from(calcite_java::mth::cos(f64::from(yaw)))];
    }
    [center[0] + direction[0] * MOUTH_REACH, center[1] + direction[1] * MOUTH_REACH, center[2] + direction[2] * MOUTH_REACH]
}

/// What a barnacle's tentacle does to something else, which the game applies after its tick.
#[derive(Clone, Copy, Debug)]
pub enum Tentacle {
    /// `pull`: what it holds moves this way; a boat keeps it for the end of its own tick.
    Pull { held: i32, motion: [f64; 3] },
    /// The drag's squeeze: `hurt(mobAttack(barnacle), amount)`, nothing more, from where the barnacle was when its
    /// brain squeezed, as Java hurts at once.
    Squeeze { held: i32, amount: f32, from: [f64; 3] },
    /// `stop`: a boat it held no longer has a pull waiting.
    Release { boat: i32 },
}

/// `AbstractBoatMixin.applyTentaclePull`, at the end of the boat's tick: a waiting pull becomes its motion, sent to
/// those who see it, once.
pub fn apply_tentacle_pull(boat: &mut Entity) {
    let Some(pull) = crate::game::entities::boat::state_mut(boat).and_then(|state| state.tentacle_pull.take()) else {
        return;
    };
    boat.body.delta = pull;
    boat.sync_velocity = true;
}
