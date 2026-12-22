//! Friends & Foes' tuff golem (`TuffGolemEntity`): a small golem built from a carved pumpkin on wool on tuff. It holds
//! up whatever it is handed, can be dyed, glued in place with honeycomb and unglued with an axe, and goes home now and
//! then to sleep for five to ten minutes.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_ai::brain::{Memory, MemoryKind};
use calcite_data::{BlockState, data_serializers, entity_data_layout, entity_type_id};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::interact::{Held, Interacted, Interactor, Swing, held_is};
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::body::Footstep;

pub const TUFF_GOLEM: &str = "friendsandfoes:tuff_golem";
const OWNER: &str = "TuffGolemEntity";
const COLOR: &str = "COLOR";
const POSE: &str = "ENTITY_POSE";
const PREV_POSE: &str = "PREV_ENTITY_POSE";
const GLUED: &str = "IS_GLUED";
const GLUE_ON_SOUND: &str = "friendsandfoes:entity.tuff_golem.glue_on";
const GLUE_OFF_SOUND: &str = "friendsandfoes:entity.tuff_golem.glue_off";
const HOLD_ITEM_SOUND: &str = "friendsandfoes:entity.tuff_golem.hold_item";
const DROP_ITEM_SOUND: &str = "friendsandfoes:entity.tuff_golem.drop_item";
const REPAIR_SOUND: &str = "friendsandfoes:entity.tuff_golem.repair";
pub const WAKE_SOUND: &str = "friendsandfoes:entity.tuff_golem.wake";
pub const SLEEP_SOUND: &str = "friendsandfoes:entity.tuff_golem.sleep";
const HURT_SOUND: &str = "friendsandfoes:entity.tuff_golem.hurt";
const STEP_SOUND: &str = "friendsandfoes:entity.tuff_golem.step";
const DYE_USE_SOUND: &str = "minecraft:item.dye.use";
const TUFF: &str = "minecraft:tuff";
const HONEYCOMB: &str = "minecraft:honeycomb";
const AXES: &str = "minecraft:axes";
const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
const DYE: &str = "minecraft:dye";
const SPAWN_EGG_SUFFIX: &str = "_spawn_egg";
/// `tryToInteractMobWithTuff`.
const TUFF_HEAL: f32 = 5.0;
/// `INACTIVE_TICKS_AFTER_SPAWN`.
const INACTIVE_AFTER_SPAWN: i32 = 200;
/// `AnimationMath.toLengthInTicks` of 0.4583, 0.9167 and 1.375 seconds: `ceil(seconds * 20) + 1`.
const ITEM_ANIMATION: i32 = 11;
const SLEEP_ANIMATION: i32 = 20;
const WAKE_AND_ITEM_ANIMATION: i32 = 29;
/// `getSpeed`: slower while it holds something.
const SPEED: f32 = 0.225;
const SPEED_WITH_ITEM: f32 = 0.175;
/// `isAtHomePos` and `isCloseToHomePos` compare squared distances with these.
const AT_HOME: f64 = 0.1;
const HURT_VOLUME: f32 = 2.0;
const HURT_PITCH: (f32, f32) = (0.7, 0.15);
const ITEM_PITCH: (f32, f32) = (1.05, 0.05);
const REPAIR_PITCH_SPREAD: f32 = 0.2;
const STEP_PITCH: (f32, f32) = (0.75, 0.15);
const WAX_PARTICLES: usize = 7;
const WAX_SPEED: f32 = 1.0;
/// `TuffGolemBrain.SLEEP_COOLDOWN_PROVIDER`: five to almost seven minutes awake between sleeps.
pub const SLEEP_COOLDOWN: (i32, i32) = (6000, 8000);
pub const SLEEP_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::TuffGolemSleepCooldown);

/// `FriendsAndFoesEntityPose`, by its ids, and by the names its save writes.
const POSE_NAMES: [&str; 16] = [
    "IDLE",
    "SPIN_HEAD",
    "PRESS_BUTTON_UP",
    "PRESS_BUTTON_DOWN",
    "WAVE",
    "DANCE",
    "NOD",
    "GIVE_REWARD",
    "STANDING",
    "STANDING_WITH_ITEM",
    "SLEEPING",
    "SLEEPING_WITH_ITEM",
    "SHOCKWAVE",
    "WING_FLAP",
    "TENTACLE_ATTACK",
    "ATTACK",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pose(pub i32);

impl Pose {
    pub const STANDING: Pose = Pose(8);
    pub const STANDING_WITH_ITEM: Pose = Pose(9);
    pub const SLEEPING: Pose = Pose(10);
    pub const SLEEPING_WITH_ITEM: Pose = Pose(11);

    fn name(self) -> &'static str {
        POSE_NAMES.get(self.0 as usize).copied().unwrap_or(POSE_NAMES[0])
    }

    fn named(name: &str) -> Option<Pose> {
        POSE_NAMES.iter().position(|candidate| *candidate == name).map(|id| Pose(id as i32))
    }

    pub fn sleeping(self) -> bool {
        self == Pose::SLEEPING || self == Pose::SLEEPING_WITH_ITEM
    }

    fn holding(self) -> bool {
        self == Pose::STANDING_WITH_ITEM || self == Pose::SLEEPING_WITH_ITEM
    }
}

/// `TuffGolemEntity.Color`, by the names its entity data and save carry, in `DyeColor` order but red first.
const COLORS: [&str; 16] = [
    "red", "black", "blue", "brown", "cyan", "gray", "green", "light_blue", "light_gray", "lime", "magenta", "orange", "pink", "purple", "white", "yellow",
];
/// `DyeColor`'s order, which the `DYE` component and wool blocks name colors by.
const DYE_COLORS: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

fn color_named(name: &str) -> &'static str {
    COLORS.iter().copied().find(|color| *color == name).unwrap_or(COLORS[0])
}

/// `Color.fromWool`: the golem takes the wool's color.
pub fn color_of_wool(wool: BlockState) -> &'static str {
    let name = wool.block().name();
    DYE_COLORS.iter().copied().find(|color| name == format!("minecraft:{color}_wool")).map_or(COLORS[0], color_named)
}

/// `TuffGolemEntity.Home`: where it goes back to sleep, and which way it faces there.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Home {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f32,
}

impl Home {
    pub fn position(&self) -> [f64; 3] {
        [self.x, self.y, self.z]
    }
}

#[derive(Default)]
pub struct TuffGolem {
    pub state: TuffGolemState,
}

/// What the tuff golem keeps beyond its synched data, which its brain reads too.
#[derive(Default)]
pub struct TuffGolemState {
    pub home: Home,
    /// `inactiveTicksAfterSpawn`: a new golem stands still for ten seconds.
    pub inactive_ticks: i32,
    /// `poseAnimationTicks`: while a pose change plays, it neither moves nor takes or gives anything.
    pub pose_animation_ticks: i32,
}

impl TuffGolemState {
    pub fn in_pose_transition(&self) -> bool {
        self.pose_animation_ticks > 0
    }
}

pub fn kind() -> Option<usize> {
    entity_type_id(TUFF_GOLEM)
}

pub fn is_tuff_golem(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(&mob.kind, MobKind::Fnf(fnf) if fnf.is_tuff_golem()))
}

fn golem_mut(entity: &mut Entity) -> Option<&mut TuffGolem> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Fnf(fnf) => fnf.tuff_golem_mut(),
            _ => None,
        },
        _ => None,
    }
}

fn golem(entity: &Entity) -> Option<&TuffGolem> {
    match &entity.behavior {
        Behavior::Mob(mob) => match &mob.kind {
            MobKind::Fnf(fnf) => fnf.tuff_golem(),
            _ => None,
        },
        _ => None,
    }
}

/// A slot of the golem's entity data, found by name, as a modpack build numbers its own.
fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the tuff golem slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a tuff golem exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the tuff golem has {field} in its entity data")) as u8
    })
}

fn serializer(field: &str) -> i32 {
    let kind = kind().expect("a tuff golem exists where one is asked about");
    i32::from(entity_data_layout(kind)[usize::from(slot(field))].serializer)
}

fn pose_in(data: &SynchedData, field: &str) -> Pose {
    match data.get(slot(field)) {
        EntityValue::Id(_, id) => Pose(*id),
        _ => Pose::STANDING,
    }
}

pub fn pose(data: &SynchedData) -> Pose {
    pose_in(data, POSE)
}

pub fn prev_pose(data: &SynchedData) -> Pose {
    pose_in(data, PREV_POSE)
}

fn set_pose_in(data: &mut SynchedData, field: &str, pose: Pose) {
    data.set(slot(field), EntityValue::Id(serializer(field), pose.0));
}

/// `setEntityPoseWithoutPrevPose`.
pub fn set_pose_only(data: &mut SynchedData, pose: Pose) {
    set_pose_in(data, POSE, pose);
}

pub fn set_prev_pose(data: &mut SynchedData, pose: Pose) {
    set_pose_in(data, PREV_POSE, pose);
}

/// `setEntityPose`: the pose it was in becomes its last, and the change plays out before it may move again.
pub fn set_pose(data: &mut SynchedData, state: &mut TuffGolemState, new: Pose) {
    let (values, ticks) = pose_change(pose(data), new);
    for (slot, value) in values {
        data.set(slot, value);
    }
    state.pose_animation_ticks = ticks;
}

/// `setEntityPose` from `old` to `new`: the entity data it sets, last pose first, and how long the change plays.
pub fn pose_change(old: Pose, new: Pose) -> ([(u8, EntityValue); 2], i32) {
    let values = [(slot(PREV_POSE), EntityValue::Id(serializer(PREV_POSE), old.0)), (slot(POSE), EntityValue::Id(serializer(POSE), new.0))];
    (values, transition_ticks(old, new))
}

pub fn pose_slot() -> u8 {
    slot(POSE)
}

pub fn pose_of(value: &EntityValue) -> Option<Pose> {
    match value {
        EntityValue::Id(_, id) => Some(Pose(*id)),
        _ => None,
    }
}

/// `getTransitionAnimationDuration`, from the pose it was in to the one it takes.
fn transition_ticks(old: Pose, new: Pose) -> i32 {
    match (old, new) {
        (Pose::STANDING, Pose::STANDING_WITH_ITEM) | (Pose::STANDING_WITH_ITEM, Pose::STANDING) => ITEM_ANIMATION,
        (Pose::SLEEPING, Pose::STANDING_WITH_ITEM) | (Pose::SLEEPING_WITH_ITEM, Pose::STANDING) => WAKE_AND_ITEM_ANIMATION,
        (Pose::STANDING, Pose::SLEEPING)
        | (Pose::STANDING_WITH_ITEM, Pose::SLEEPING_WITH_ITEM)
        | (Pose::SLEEPING, Pose::STANDING)
        | (Pose::SLEEPING_WITH_ITEM, Pose::STANDING_WITH_ITEM) => SLEEP_ANIMATION,
        _ => 0,
    }
}

pub fn color(data: &SynchedData) -> &'static str {
    match data.get(slot(COLOR)) {
        EntityValue::Text(_, name) => color_named(name),
        _ => COLORS[0],
    }
}

pub fn set_color(data: &mut SynchedData, color: &str) {
    data.set(slot(COLOR), EntityValue::Text(i32::from(data_serializers::STRING), color_named(color).to_owned()));
}

pub fn glued(data: &SynchedData) -> bool {
    data.boolean(slot(GLUED))
}

fn set_glued(data: &mut SynchedData, glued: bool) {
    data.set(slot(GLUED), EntityValue::Bool(glued));
}

fn holding(mob: &MobState) -> bool {
    mob.equipment.get(EquipmentSlot::MainHand).is_some()
}

/// `getSpeed`.
pub fn speed(holding: bool) -> f32 {
    if holding { SPEED_WITH_ITEM } else { SPEED }
}

/// `setSpawnYaw`: its turn, its body's and its head's, now and last tick, all at once.
pub fn set_spawn_yaw(entity: &mut Entity, yaw: f32) {
    entity.body.rotation[0] = yaw;
    entity.body.head = yaw;
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.living.y_rot_o = yaw;
        mob.living.y_body_rot = yaw;
        mob.living.y_body_rot_o = yaw;
        mob.living.y_head_rot_o = yaw;
    }
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Hurt => Some(sound_id(HURT_SOUND)),
        _ => None,
    }
}

/// `Entity.playSound`, which the golem plays for itself, at its own sound source.
fn sound_at(data: &SynchedData, position: [f64; 3], sound: &str, volume: f32, pitch: f32) -> Option<Effect> {
    if data.boolean(SILENT) {
        return None;
    }
    let step = Footstep { sound: sound_id(sound).into(), volume, pitch, position };
    Some(Effect::Sound(step, crate::game::sounds::NEUTRAL))
}

fn sound(entity: &Entity, sound: &str, volume: f32, pitch: f32) -> Option<Effect> {
    sound_at(&entity.data, entity.body.position, sound, volume, pitch)
}

/// The pitch `1.05 + nextFloat() * 0.05` its item, sleep and wake sounds take, drawn whether or not it is silent.
fn item_pitch(random: &mut impl RandomSource) -> f32 {
    ITEM_PITCH.0 + random.next_float() * ITEM_PITCH.1
}

pub fn wake_sound(entity: &mut Entity) -> Option<Effect> {
    let pitch = item_pitch(&mut entity.random);
    sound(entity, WAKE_SOUND, 1.0, pitch)
}

/// `playHurtSound`: loud and low, from its random.
pub fn hurt_sound(data: &SynchedData, random: &mut impl RandomSource, position: [f64; 3]) -> Option<Effect> {
    let pitch = HURT_PITCH.0 + random.next_float() * HURT_PITCH.1;
    sound_at(data, position, HURT_SOUND, HURT_VOLUME, pitch)
}

/// `playStepSound`: not while it sleeps, nor on a liquid; as loud as the block it treads, or what grows on it.
pub fn step(entity: &mut Entity, state: BlockState, above: BlockState, position: [f64; 3]) -> Option<Footstep> {
    if pose(&entity.data).sleeping() || state.is_liquid_block() {
        return None;
    }
    let sounding = if above.has_inside_step_sound() { above } else { state };
    let pitch = STEP_PITCH.0 + entity.random.next_float() * STEP_PITCH.1;
    Some(Footstep { sound: sound_id(STEP_SOUND).into(), volume: sounding.sounds().volume, pitch, position })
}

/// `ParticleSpawner.spawnParticles`: a few about it, each placed and pushed by its random.
fn particles(entity: &mut Entity, particle: &str, count: usize, speed: f32) -> Vec<Effect> {
    let size = entity.size();
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    (0..count)
        .map(|_| {
            let [x, y, z] = entity.body.position;
            let random = &mut entity.random;
            let at = [x + width * (2.0 * random.next_double() - 1.0), y + height * random.next_double() + 0.5, z + width * (2.0 * random.next_double() - 1.0)];
            let spread = [random.next_gaussian() * 0.02, random.next_gaussian() * 0.02, random.next_gaussian() * 0.02];
            Effect::particles(particle, at, 1, spread.map(|axis| axis as f32), speed)
        })
        .collect()
}

/// `finalizeSpawn`: summoned by a mob or a command it faces a random quarter; it stands at home, awake for five to
/// seven minutes, and still for its first ten seconds.
pub fn finalize_spawn(entity: &mut Entity, random_yaw: bool) {
    if random_yaw {
        let yaw = 90.0 * entity.random.next_int_between_inclusive(0, 3) as f32;
        set_spawn_yaw(entity, yaw);
    }
    set_prev_pose(&mut entity.data, Pose::STANDING);
    set_pose_only(&mut entity.data, Pose::STANDING);
    let [x, y, z] = entity.body.position;
    let yaw = match &entity.behavior {
        Behavior::Mob(mob) => mob.living.y_body_rot,
        _ => 0.0,
    };
    let cooldown = entity.random.next_int_between_inclusive(SLEEP_COOLDOWN.0, SLEEP_COOLDOWN.1);
    if let Behavior::Mob(mob) = &mut entity.behavior {
        if let Some(thinker) = mob.thinker.as_mut() {
            thinker.mind.memories.set(SLEEP_COOLDOWN_MEMORY, cooldown);
        }
        if let MobKind::Fnf(fnf) = &mut mob.kind
            && let Some(golem) = fnf.tuff_golem_mut()
        {
            golem.state.home = Home { x, y, z, yaw };
            golem.state.inactive_ticks = INACTIVE_AFTER_SPAWN;
        }
    }
}

/// `TuffGolemEntity.tick`, before the entity's own: gone if the config turns it off, its timers run down, and its pose
/// follows its hand.
pub fn tick_start(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_tuff_golem(entity) {
        return;
    }
    if !crate::modded::friendsandfoes::config::config().enable_tuff_golem {
        effects.push(Effect::Discard);
    }
    let holding = super::super::state(entity).is_some_and(holding);
    let Entity { data, behavior, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        return;
    };
    let MobKind::Fnf(fnf) = &mut mob.kind else {
        return;
    };
    let Some(golem) = fnf.tuff_golem_mut() else {
        return;
    };
    let state = &mut golem.state;
    state.inactive_ticks = (state.inactive_ticks - 1).max(0);
    state.pose_animation_ticks = (state.pose_animation_ticks - 1).max(0);
    // `updateEntityPoseByHeldItem`.
    let current = pose(data);
    if holding != current.holding() {
        let next = match (holding, current.sleeping()) {
            (true, true) => Pose::SLEEPING_WITH_ITEM,
            (true, false) => Pose::STANDING_WITH_ITEM,
            (false, true) => Pose::SLEEPING,
            (false, false) => Pose::STANDING,
        };
        set_pose(data, state, next);
    }
}

/// `decreaseAirSupply`: it never runs short of air.
pub fn keeps_breath(entity: &Entity) -> bool {
    is_tuff_golem(entity)
}

/// `canBeLeashed`: not while it sleeps.
pub fn refuses_leash(entity: &Entity) -> bool {
    is_tuff_golem(entity) && pose(&entity.data).sleeping()
}

/// `hurtServer`: lightning and berry bushes cannot hurt it; anything else wakes it first.
pub fn hurt(entity: &mut Entity, source: &DamageSource, effects: &mut Vec<Effect>) -> Option<bool> {
    if !is_tuff_golem(entity) {
        return None;
    }
    let by_lightning = source.causing.as_ref().is_some_and(|causing| entity_type_id(LIGHTNING_BOLT).is_some_and(|kind| causing.kind == kind));
    let by_bush = source.kind == calcite_data::damage_type_ids::SWEET_BERRY_BUSH.get();
    if by_lightning || by_bush {
        return Some(false);
    }
    if pose(&entity.data).sleeping() {
        let holding = super::super::state(entity).is_some_and(holding);
        let next = if holding { Pose::STANDING_WITH_ITEM } else { Pose::STANDING };
        let Entity { data, behavior, .. } = entity;
        if let Behavior::Mob(mob) = behavior
            && let MobKind::Fnf(fnf) = &mut mob.kind
            && let Some(golem) = fnf.tuff_golem_mut()
            && pose(data) != next
        {
            set_pose(data, &mut golem.state, next);
        }
        effects.extend(wake_sound(entity));
    }
    None
}

/// `dropCustomDeathLoot`: after the usual, whatever it still holds falls.
pub fn drop_held(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_tuff_golem(entity) {
        return;
    }
    let Some(held) = super::super::state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::MainHand).cloned()) else {
        return;
    };
    effects.push(Effect::Drop(held));
    super::super::wearing::set_item_slot(entity, EquipmentSlot::MainHand, None, effects);
}

/// `mobInteract`: tuff mends it, dye colors it, honeycomb glues it and an axe frees it; anything else it takes to hold
/// up, giving back what it held.
pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !is_tuff_golem(entity) {
        return None;
    }
    let axe = super::super::ageable::in_item_tag(player.held.item, AXES);
    let mut effects = if held_is(player.held, TUFF) {
        repair(entity)
    } else if player.held.component(DYE).is_some() {
        dye(entity, player)
    } else if held_is(player.held, HONEYCOMB) {
        glue(entity)
    } else if axe {
        unglue(entity)
    } else {
        None
    };
    // Tuff, dye and honeycomb are used up; the axe is kept (F&F wears it only in creative, where it cannot wear).
    let mut held = if axe { Held::Kept } else { Held::Consumed };
    if effects.is_none() {
        (effects, held) = match take_or_give(entity, player) {
            Some((effects, held)) => (Some(effects), held),
            None => (None, Held::Kept),
        };
    }
    let mut effects = effects?;
    effects.push(super::glare::interact_event(entity));
    Some(Interacted { swing: Some(Swing::Predicted), held, effects })
}

/// `tryToInteractMobWithTuff`: hurt, it heals five.
fn repair(entity: &mut Entity) -> Option<Vec<Effect>> {
    let mob = super::super::state(entity)?;
    if super::super::living::health(&entity.data) >= mob.living.max_health() {
        return None;
    }
    super::super::afflictions::heal(entity, TUFF_HEAL);
    let pitch = 1.0 + (entity.random.next_float() - entity.random.next_float()) * REPAIR_PITCH_SPREAD;
    Some(sound(entity, REPAIR_SOUND, 1.0, pitch).into_iter().collect())
}

/// `tryToInteractMobWithDye`: a new color, not the one it has.
fn dye(entity: &mut Entity, player: &Interactor) -> Option<Vec<Effect>> {
    let index = match player.held.component(DYE) {
        Some(calcite_items::Value::Enum(dye)) => usize::from(*dye),
        _ => return None,
    };
    let used = color_named(DYE_COLORS.get(index)?);
    if color(&entity.data) == used {
        return None;
    }
    set_color(&mut entity.data, used);
    Some(sound(entity, DYE_USE_SOUND, 1.0, 1.0).into_iter().collect())
}

/// `tryToInteractMobWithHoneycomb`: glued, it stays as it is.
fn glue(entity: &mut Entity) -> Option<Vec<Effect>> {
    if glued(&entity.data) {
        return None;
    }
    set_glued(&mut entity.data, true);
    let mut effects: Vec<Effect> = sound(entity, GLUE_ON_SOUND, 1.0, 1.0).into_iter().collect();
    effects.extend(particles(entity, "minecraft:wax_on", WAX_PARTICLES, WAX_SPEED));
    Some(effects)
}

/// `tryToInteractMobWithAxe`: scraped free. F&F wears the axe only in creative, where it cannot wear.
fn unglue(entity: &mut Entity) -> Option<Vec<Effect>> {
    if !glued(&entity.data) {
        return None;
    }
    set_glued(&mut entity.data, false);
    let mut effects: Vec<Effect> = sound(entity, GLUE_OFF_SOUND, 1.0, 1.0).into_iter().collect();
    effects.extend(particles(entity, "minecraft:wax_off", WAX_PARTICLES, WAX_SPEED));
    Some(effects)
}

/// `tryToInteractMobWithItem`: holding something, it gives it back (to the ground, outside creative) and stands; else
/// it takes one of what the player holds and shows it. Mid-change it does nothing, but takes the interaction.
fn take_or_give(entity: &mut Entity, player: &Interactor) -> Option<(Vec<Effect>, Held)> {
    let holding = super::super::state(entity).is_some_and(holding);
    if (!holding && player.held.is_empty()) || is_spawn_egg(player.held) {
        return None;
    }
    if golem(entity).is_some_and(|golem| golem.state.in_pose_transition()) {
        return Some((Vec::new(), Held::Kept));
    }
    let mut effects = vec![Effect::FnfStopMovement];
    if holding {
        let was_sleeping = pose(&entity.data).sleeping();
        let held = super::super::state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::MainHand).cloned());
        if !player.creative && let Some(held) = held {
            effects.push(Effect::Drop(held));
        }
        super::super::wearing::set_item_slot(entity, EquipmentSlot::MainHand, None, &mut effects);
        start(entity, Pose::STANDING);
        let pitch = item_pitch(&mut entity.random);
        effects.extend(sound(entity, if was_sleeping { WAKE_SOUND } else { DROP_ITEM_SOUND }, 1.0, pitch));
        return Some((effects, Held::Kept));
    }
    let mut taken: ItemStack = player.held.clone();
    taken.count = 1;
    super::super::wearing::set_item_slot(entity, EquipmentSlot::MainHand, Some(taken), &mut effects);
    start(entity, Pose::STANDING_WITH_ITEM);
    let pitch = item_pitch(&mut entity.random);
    effects.extend(sound(entity, HOLD_ITEM_SOUND, 1.0, pitch));
    Some((effects, Held::Consumed))
}

/// `startStanding` and its kin: the pose, unless it is in it already.
pub fn start(entity: &mut Entity, pose_to: Pose) {
    let Entity { data, behavior, .. } = entity;
    if pose(data) == pose_to {
        return;
    }
    if let Behavior::Mob(mob) = behavior
        && let MobKind::Fnf(fnf) = &mut mob.kind
        && let Some(golem) = fnf.tuff_golem_mut()
    {
        set_pose(data, &mut golem.state, pose_to);
    }
}

impl TuffGolem {
    /// `addAdditionalSaveData`: its color, poses, glue and home. The home's yaw saved is the body's turn now.
    pub fn save(&self, data: &SynchedData, y_body_rot: f32, put: &mut impl FnMut(&str, Tag)) {
        put("Color", Tag::String(color(data).to_owned()));
        put("PrevPose", Tag::String(prev_pose(data).name().to_owned()));
        put("Pose", Tag::String(pose(data).name().to_owned()));
        put("IsGlued", Tag::Byte(i8::from(glued(data))));
        put("x", Tag::Double(self.state.home.x));
        put("y", Tag::Double(self.state.home.y));
        put("z", Tag::Double(self.state.home.z));
        put("yaw", Tag::Float(y_body_rot));
    }
}

/// `readAdditionalSaveData`, after the mob's own: its color, glue and home (where it stands now, if none is saved);
/// at home it faces home's way. A sleeping golem wakes with nowhere to walk and no cooldown left.
pub fn load(entity: &mut Entity, tag: &Compound) {
    if !is_tuff_golem(entity) {
        return;
    }
    set_color(&mut entity.data, tag.string("Color").unwrap_or(COLORS[0]));
    set_glued(&mut entity.data, tag.boolean("IsGlued").unwrap_or(false));
    let [x, y, z] = entity.body.position;
    let y_body_rot = super::super::state(entity).map_or(0.0, |mob| mob.living.y_body_rot);
    let home = Home {
        x: tag.double("x").unwrap_or(x),
        y: tag.double("y").unwrap_or(y),
        z: tag.double("z").unwrap_or(z),
        yaw: tag.float("yaw").unwrap_or(y_body_rot),
    };
    if let Some(golem) = golem_mut(entity) {
        golem.state.home = home;
    }
    if distance_sqr(entity.body.position, home.position()) < AT_HOME {
        set_spawn_yaw(entity, home.yaw);
    }
    if let Some(prev) = tag.string("PrevPose").and_then(Pose::named) {
        set_prev_pose(&mut entity.data, prev);
    }
    let Some(saved) = tag.string("Pose") else {
        return;
    };
    let holding = super::super::state(entity).is_some_and(holding);
    let loaded = Pose::named(saved).unwrap_or(if holding { Pose::STANDING_WITH_ITEM } else { Pose::STANDING });
    set_pose_only(&mut entity.data, loaded);
    if loaded.sleeping()
        && let Behavior::Mob(mob) = &mut entity.behavior
        && let Some(thinker) = mob.thinker.as_mut()
    {
        let memories = &mut thinker.mind.memories;
        memories.erase(MemoryKind::WalkTarget);
        memories.erase(MemoryKind::LookTarget);
        memories.erase(MemoryKind::TuffGolemSleepCooldown);
    }
}

/// `instanceof SpawnEggItem`: every egg, vanilla's and F&F's, is named for it.
fn is_spawn_egg(stack: &ItemStack) -> bool {
    !stack.is_empty() && calcite_data::registry("minecraft:item").and_then(|items| items.name_of(stack.item as usize)).is_some_and(|name| name.ends_with(SPAWN_EGG_SUFFIX))
}

pub fn distance_sqr(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]) * (a[axis] - b[axis])).sum()
}

/// `isAtHomePos`.
pub fn at_home_pos(position: [f64; 3], home: &Home) -> bool {
    distance_sqr(position, home.position()) < AT_HOME
}
