//! Friends & Foes' penguin (`PenguinEntity`): an amphibious, brain-driven `Animal` that flaps its wings at players,
//! swims beside players' boats and speeds them up, keeps away from pufferfish and drowned, holds its breath for 36
//! seconds, and lays an egg on solid ground instead of having young.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_ai::brain::{GlobalPos, Memory, MemoryKind};
use calcite_ai::{LookStyle, MoveStyle, SmoothSwimming};
use calcite_data::{BlockState, entity_data_layout, entity_type_id};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::NavigationKind;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::ageable::{Animal, in_item_tag};
use super::super::navigation::Navigation;
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, Physique, Place};
use crate::physics::Dimensions;

pub const PENGUIN: &str = "friendsandfoes:penguin";
const OWNER: &str = "PenguinEntity";
const POSE: &str = "ENTITY_POSE";
const HAS_EGG: &str = "HAS_EGG";
const TEMPT_ITEMS: &str = "friendsandfoes:penguin_tempt_items";
const AMBIENT_SOUND: &str = "friendsandfoes:entity.penguin.ambient";
const HURT_SOUND: &str = "friendsandfoes:entity.penguin.hurt";
const DEATH_SOUND: &str = "friendsandfoes:entity.penguin.death";
const STEP_SOUND: &str = "friendsandfoes:entity.penguin.step";
pub const WING_FLAP_SOUND: &str = "friendsandfoes:entity.penguin.wing_flap";
pub const LAY_EGG_SOUND: &str = "friendsandfoes:entity.penguin.lay_egg";
pub const FEATHER: &str = "friendsandfoes:penguin_feather";
/// `playAmbientSound` speaks at half the usual volume.
pub const AMBIENT_VOLUME: f32 = 0.5;
const STEP_VOLUME: f32 = 0.1;
const STEP_PITCH_SPREAD: f32 = 0.2;
/// `nextStep`: a penguin steps every 0.275 blocks it walks.
pub const STRIDE: f32 = 0.275;
/// `getSpeed`, which ignores the move control's speed: faster under water, half as fast for a baby.
const SPEED: f32 = 0.2;
const UNDER_WATER_SPEED: f32 = 1.25;
const BABY_SPEED: f32 = 2.0;
const BABY_SCALE: f32 = 0.4;
/// `travel` under water: its own drag, and a slow sink while it has no target.
const WATER_DRAG: f64 = 0.9;
const SINK: f64 = 0.005;
/// `PenguinBrain.WING_FLAP_COOLDOWN`: 15 to 60 seconds.
const WING_FLAP_COOLDOWN: (i32, i32) = (300, 1200);
/// `playWingFlapSound`: a pitch from F&F's own unseeded `java.util.Random`, so no server can match another's.
const WING_FLAP_PITCH: (f32, f32) = (0.55, 0.6);
const LOOK_FROM_CENTER: i32 = 10;
const SMOOTH_SWIMMING: SmoothSwimming =
    SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water_speed_modifier: 0.1, outside_water_speed_modifier: 0.5, apply_gravity: false };

pub const HAS_EGG_MEMORY: Memory<bool> = Memory::of(MemoryKind::PenguinHasEgg);
pub const EGG_POS: Memory<GlobalPos> = Memory::of(MemoryKind::PenguinEggPos);
pub const WING_FLAP_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::PenguinWingFlapCooldown);

/// `FriendsAndFoesEntityPose`, as the penguin uses it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Idle = 0,
    WingFlap = 13,
}

#[derive(Default)]
pub struct Penguin {
    pub animal: Animal,
}

/// The constructor: an amphibious navigation, the axolotl's smooth swimming, and a look control that turns its head
/// smoothly.
pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Amphibious, &mob.living);
    mob.controls.movement.style = MoveStyle::SmoothSwimming(SMOOTH_SWIMMING);
    mob.controls.look.style = LookStyle::SmoothSwimming { max_y_rot_from_center: LOOK_FROM_CENTER };
}

pub fn kind() -> Option<usize> {
    entity_type_id(PENGUIN)
}

/// A slot of the penguin's entity data, found by name, as a modpack build numbers its own.
fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the penguin slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a penguin exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the penguin has {field} in its entity data")) as u8
    })
}

fn serializer(field: &str) -> i32 {
    let kind = kind().expect("a penguin exists where one is asked about");
    i32::from(entity_data_layout(kind)[usize::from(slot(field))].serializer)
}

pub fn pose_value(pose: Pose) -> (u8, EntityValue) {
    (slot(POSE), EntityValue::Id(serializer(POSE), pose as i32))
}

pub fn has_egg(data: &SynchedData) -> bool {
    data.boolean(slot(HAS_EGG))
}

pub fn has_egg_value(has: bool) -> (u8, EntityValue) {
    (slot(HAS_EGG), EntityValue::Bool(has))
}

pub fn pose_slot() -> u8 {
    slot(POSE)
}

/// `getAgeScale`.
pub fn dimensions(adult: Dimensions, baby: bool) -> Dimensions {
    if baby { adult.scaled(BABY_SCALE) } else { adult }
}

pub fn speed(baby: bool, under_water: bool) -> f32 {
    let mut speed = SPEED;
    if under_water {
        speed *= UNDER_WATER_SPEED;
    }
    if baby {
        speed /= BABY_SPEED;
    }
    speed
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, TEMPT_ITEMS)
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Ambient => Some(sound_id(AMBIENT_SOUND)),
        Voice::Hurt => Some(sound_id(HURT_SOUND)),
        Voice::Death => Some(sound_id(DEATH_SOUND)),
        _ => None,
    }
}

/// `playStepSound`: only on the ground and out of liquids, at a pitch drawn from the penguin's random.
pub fn step(entity: &mut Entity, state: BlockState, position: [f64; 3]) -> Option<Footstep> {
    if !entity.body.on_ground || state.is_liquid_block() {
        return None;
    }
    let pitch = 1.0 + entity.random.next_float() * STEP_PITCH_SPREAD;
    Some(Footstep { sound: sound_id(STEP_SOUND).into(), volume: STEP_VOLUME, pitch, position })
}

/// `playWingFlapSound`'s pitch, which F&F draws from a random of its own nobody seeds.
pub fn wing_flap_pitch() -> f32 {
    let unseeded = calcite_random::unique_seed();
    let mut random = calcite_random::LegacyRandom::new(unseeded);
    WING_FLAP_PITCH.0 + random.next_float() * (WING_FLAP_PITCH.1 - WING_FLAP_PITCH.0)
}

pub fn is_penguin(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(&mob.kind, MobKind::Fnf(fnf) if fnf.is_penguin()))
}

impl Penguin {
    pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put("HasEgg", Tag::Byte(i8::from(has_egg(data))));
    }

    pub fn load(tag: &Compound, data: &mut SynchedData) {
        data.set(slot(HAS_EGG), EntityValue::Bool(tag.boolean("HasEgg").unwrap_or(false)));
    }
}

/// The penguin's part of `finalizeSpawn`, after the rest: idle, a full breath, and 15 to 60 seconds, by its own random,
/// before it may first flap its wings.
pub fn finalize_spawn(entity: &mut Entity) {
    let (slot, pose) = pose_value(Pose::Idle);
    entity.data.set(slot, pose);
    let air = max_air(entity.kind);
    entity.data.set_air(air);
    let cooldown = wing_flap_cooldown(&mut entity.random);
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let Some(thinker) = mob.thinker.as_mut()
    {
        thinker.mind.memories.set(WING_FLAP_COOLDOWN_MEMORY, cooldown);
    }
}

pub fn wing_flap_cooldown(random: &mut impl RandomSource) -> i32 {
    random.next_int_between_inclusive(WING_FLAP_COOLDOWN.0, WING_FLAP_COOLDOWN.1)
}

/// `getMaxAirSupply`, which Java's entity data starts from.
pub fn max_air(kind: usize) -> i32 {
    match entity_data_layout(kind)[usize::from(calcite_data::entity_data_ids::ENTITY_DATA_AIR_SUPPLY_ID)].default {
        calcite_data::DataDefault::Int(air) => air,
        _ => unreachable!("the air supply is an int"),
    }
}

/// `PenguinEntity.tick`, before the entity's own: a penguin the config turns off goes.
pub fn tick_start(entity: &Entity, effects: &mut Vec<Effect>) {
    if is_penguin(entity) && !crate::modded::friendsandfoes::config::config().enable_penguin {
        effects.push(Effect::Discard);
    }
}

/// `travel` under water: it swims at its own speed with its own drag, and sinks slowly unless it has a target.
pub fn travel(entity: &mut Entity, place: &Place, physique: &Physique, (input, speed): ([f32; 3], f32)) -> bool {
    if !is_penguin(entity) || !entity.under_water() {
        return false;
    }
    let targeting = match &entity.behavior {
        Behavior::Mob(mob) => mob.target.is_some(),
        _ => false,
    };
    let body = &mut entity.body;
    body.move_relative(speed, input);
    let delta = body.delta;
    body.move_by(place, physique, delta);
    body.delta = body.delta.map(|axis| axis * WATER_DRAG);
    if !targeting {
        body.delta[1] -= SINK;
    }
    true
}
