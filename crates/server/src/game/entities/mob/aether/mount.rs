//! `MountableMob` and `MountableAnimal`: the Aether's animals that a player saddles, rides and makes jump.

use calcite_data::attribute_ids::{MOVEMENT_SPEED, STEP_HEIGHT};
use calcite_items::EquipmentSlot;
use calcite_nbt::Compound;
use calcite_protocol::play::EntityValue;

use super::super::view::MobCtx;
use super::super::wearing::is_saddled;
use super::super::{MobKind, MobState, mob_mut, stack_of, state};
use super::Aether;
use crate::game::Game;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::play::attributes::Attributes;
use crate::messages::ConnectionId;

const MOUNTED_STEP: &str = "aether:mounted_step_height_increase";
const DEFAULT_STEP: &str = "aether:default_step_height_increase";
const MOUNTED_STEP_INCREASE: f64 = 0.4;
const DEFAULT_STEP_INCREASE: f64 = -0.1;
const ADD_VALUE: u8 = 0;
const STEERING_SHARE: f32 = 0.625;
const RIDDEN_AIR_SHARE: f32 = 0.25;
const AIR_SPEED: f32 = 0.02;
const RIDER_PITCH: f32 = 0.5;
const SIDEWAYS_SHARE: f32 = 0.5;
const BACKWARDS_SHARE: f32 = 0.25;
const FULL_TURN: f32 = 360.0;
const SADDLE: &str = "minecraft:saddle";

/// The synced slots of `MountableAnimal`, after an animal's own.
const PLAYER_JUMPED: u8 = 18;
const MOUNT_JUMPING: u8 = 19;
const PLAYER_CROUCHED: u8 = 20;
const ON_GROUND: u8 = 21;

/// The living first passenger, as the mount's turn starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rider {
    pub id: i32,
    pub player: Option<u128>,
    /// Whether a player rides, and whether they hold their jump key (`AetherPlayerAttachment.isJumping`).
    pub jumping: Option<bool>,
    pub rotation: [f32; 2],
    pub sideways: f32,
    pub forwards: f32,
    /// Whether they wear what makes a swet take them for a friend.
    pub friendly: bool,
}

#[derive(Default)]
pub struct Mount {
    pub rider: Option<Rider>,
}

pub fn mount(entity: &Entity) -> Option<&Mount> {
    super::aether(entity)?.mount()
}

/// `getControllingPassenger`: the living first passenger of a saddled mount, whoever it is.
pub fn controlling(entity: &Entity) -> Option<Rider> {
    mount(entity)?.rider.filter(|rider| entity.passengers.first() == Some(&rider.id) && obeys(entity))
}

/// Whether the mount lets its rider steer it: a saddled animal does, and a swet that takes them for a friend.
fn obeys(entity: &Entity) -> bool {
    match super::aether(entity) {
        Some(Aether::Swet(swet)) => swet.mount.rider.is_some_and(|rider| rider.friendly),
        _ => is_saddled(entity),
    }
}

/// Whether the mob is a `MountableAnimal`, which takes a saddle.
pub fn saddled_kind(entity: &Entity) -> bool {
    super::aether(entity).is_some_and(|aether| aether.mount().is_some() && aether.animal().is_some())
}

/// The slots of a mount's jumping: whether its rider jumps, and whether it does.
fn jump_slots(entity: &Entity) -> [u8; 2] {
    match super::aether(entity) {
        Some(Aether::Swet(_)) => super::swet::JUMP_SLOTS,
        _ => [PLAYER_JUMPED, MOUNT_JUMPING],
    }
}

/// The first passenger of a saddled mount, a player's id or a mob's.
pub fn controller(entity: &Entity) -> Option<i32> {
    mount(entity)?;
    entity.passengers.first().copied().filter(|_| obeys(entity))
}

pub fn set_on_ground(data: &mut SynchedData, on_ground: bool) {
    data.set(ON_GROUND, EntityValue::Bool(on_ground));
}

pub fn set_mount_jumping(data: &mut SynchedData, jumping: bool) {
    data.set(MOUNT_JUMPING, EntityValue::Bool(jumping));
}

/// `PlayerMixin.rideTickHead`: whether the player it carries sneaks, noted before that lets them off.
pub fn set_player_crouched(entity: &mut Entity, crouched: bool) {
    if saddled_kind(entity) {
        entity.data.set(PLAYER_CROUCHED, EntityValue::Bool(crouched));
    }
}

/// `dismountPrevention`: nobody sneaks out of the saddle in mid-air, or out of a swet that swallowed them.
pub fn holds_rider(entity: &Entity) -> bool {
    if super::swet::is_swet(entity) {
        return controlling(entity).is_none();
    }
    saddled_kind(entity) && !entity.body.on_ground && !entity.wetness.contact.is_in_any() && entity.vehicle.is_none()
}

pub fn player_crouched(data: &SynchedData) -> bool {
    data.boolean(PLAYER_CROUCHED)
}

/// `MountableAnimal.tick` before the animal's own: `MountableMob.tick`, then `riderTick`.
pub fn tick_start(entity: &mut Entity) {
    let Some(rider) = controlling(entity) else {
        return;
    };
    let can_jump = super::can_jump(entity);
    let [player_jumped, mount_jumping] = jump_slots(entity);
    if super::super::tick::alive(entity) {
        let data = &mut entity.data;
        if data.boolean(player_jumped) && !data.boolean(mount_jumping) && can_jump {
            data.set(mount_jumping, EntityValue::Bool(true));
            data.set(player_jumped, EntityValue::Bool(false));
        }
        if entity.body.on_ground {
            data.set(player_jumped, EntityValue::Bool(false));
            data.set(mount_jumping, EntityValue::Bool(false));
        }
    }
    if let Some(jumping) = rider.jumping {
        entity.data.set(player_jumped, EntityValue::Bool(jumping));
        if super::aether(entity).is_some_and(Aether::winged) {
            super::check_slow_fall(&mut entity.body);
        }
    }
}

/// `MountableAnimal.tick` after the animal's own.
pub fn tick_end(entity: &mut Entity) {
    if !saddled_kind(entity) {
        return;
    }
    if entity.body.on_ground {
        set_on_ground(&mut entity.data, true);
    }
    if entity.data.boolean(PLAYER_JUMPED) {
        set_on_ground(&mut entity.data, false);
    }
}

/// The step height of a mount: higher while it is ridden, lower while it isn't.
pub fn set_step_height(attributes: &mut Attributes, mounted: bool) {
    let (gone, here, amount) = if mounted { (DEFAULT_STEP, MOUNTED_STEP, MOUNTED_STEP_INCREASE) } else { (MOUNTED_STEP, DEFAULT_STEP, DEFAULT_STEP_INCREASE) };
    attributes.remove_modifier(STEP_HEIGHT, gone);
    if attributes.modifier(STEP_HEIGHT, here).is_none() {
        attributes.add_or_update_transient_modifier(STEP_HEIGHT, here, amount, ADD_VALUE);
    }
}

pub fn steering_speed(entity: &Entity) -> f32 {
    let Some(mob) = state(entity) else {
        return 0.0;
    };
    if let Some(Aether::Moa(_)) = super::aether(entity) {
        return super::moa::speed(entity);
    }
    let share = super::aether(entity).and_then(Aether::steering_share).unwrap_or(STEERING_SHARE);
    mob.living.attributes.value(MOVEMENT_SPEED) as f32 * share
}

/// `MountableAnimal.getFlyingSpeed`.
pub fn air_speed(entity: &Entity) -> f32 {
    if controlling(entity).is_some() { steering_speed(entity) * RIDDEN_AIR_SHARE } else { AIR_SPEED }
}

/// `MountableMob.travel` up to the move itself, on the server: that is with a mob in the saddle or nobody, for a
/// player's client moves its mount. Gives the input of a mount that is ridden.
pub fn before_travel(entity: &mut Entity) -> Option<[f32; 3]> {
    mount(entity)?;
    if let Some(Aether::Moa(_)) = super::aether(entity)
        && let Some(input) = super::moa::sitting_travel(entity)
    {
        return Some(input);
    }
    let rider = controlling(entity).filter(|rider| rider.jumping.is_none());
    set_step_height(&mut mob_mut(&mut entity.behavior).living.attributes, rider.is_some());
    let rider = rider?;
    let speed = steering_speed(entity);
    let yaw = rider.rotation[0] % FULL_TURN;
    entity.body.rotation = [yaw, rider.rotation[1] * RIDER_PITCH % FULL_TURN];
    entity.body.head = yaw;
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.y_rot_o = yaw;
    living.y_body_rot = yaw;
    living.speed = speed;
    let forwards = if rider.forwards <= 0.0 { rider.forwards * BACKWARDS_SHARE } else { rider.forwards };
    Some([rider.sideways * SIDEWAYS_SHARE, living.yya, forwards])
}

/// `readAdditionalSaveData`: mounts were once saved with a flag for the saddle.
pub fn load_old_saddle(mob: &mut MobState, tag: &Compound) {
    let mounts = matches!(&mob.kind, MobKind::Aether(aether) if aether.mount().is_some() && aether.animal().is_some());
    if mounts && tag.boolean("Saddled").unwrap_or(false) && mob.equipment.get(EquipmentSlot::Saddle).is_none() {
        mob.equipment.set(EquipmentSlot::Saddle, Some(stack_of(SADDLE)));
    }
}

impl MobCtx<'_> {
    /// `getMaxFallDistance` of an Aether mob that has its own.
    pub(in super::super) fn aether_fall_distance(&self) -> Option<i32> {
        super::max_fall_distance(self.kind, self.data, self.me.body.on_ground)
    }
}

impl Game {
    /// What a mount's turn takes from its rider, before the mount ticks.
    pub(in crate::game) fn begin_mount_tick(&mut self, level: usize, id: i32) {
        self.begin_minion_tick(level, id);
        self.note_rider(level, id);
        let store = &self.entities[level];
        let steers = store.get(id).filter(|entity| super::aether(entity).is_some() && super::super::tick::alive(entity)).and_then(controller);
        if let Some(connection) = steers.and_then(|rider| store.player_connection(rider))
            && let Some(player) = self.player_mut(connection)
        {
            player.forgive_floating();
        }
    }

    /// What a mob knows of whoever rides it, as things are now.
    pub(in crate::game) fn note_rider(&mut self, level: usize, id: i32) {
        let store = &self.entities[level];
        let Some(first) = store.get(id).filter(|entity| super::aether(entity).is_some()).map(|entity| entity.passengers.first().copied()) else {
            return;
        };
        let connection = first.and_then(|first| store.player_connection(first));
        let rider = match (first, connection) {
            (Some(rider), Some(connection)) => self.player(connection).map(|player| {
                let jumping = player.aether().is_some_and(|aether| aether.jumping);
                Rider { id: rider, player: Some(player.uuid()), jumping: Some(jumping), rotation: player.rotation(), sideways: 0.0, forwards: 0.0, friendly: player.pacifies_swets() }
            }),
            (Some(rider), None) => store.get(rider).and_then(|entity| {
                let mob = state(entity)?;
                let (living, friendly) = (&mob.living, super::worn::pacifies_swets(mob));
                Some(Rider { id: rider, player: None, jumping: None, rotation: entity.body.rotation, sideways: living.xxa, forwards: living.zza, friendly })
            }),
            (None, _) => None,
        };
        if let Some(kept) = self.entities[level].unmoved_mut(id).and_then(super::aether_mut).and_then(Aether::rider_mut) {
            *kept = rider;
        }
    }

    /// `StepHeightPacket`: a client says its mount climbs as a ridden one.
    pub(in crate::game) fn raise_mount_step(&mut self, id: ConnectionId, data: &[u8]) {
        let (Ok(entity), Some(level)) = (calcite_protocol::Reader::new(data).i32(), self.player(id).map(|player| player.level_index())) else {
            return;
        };
        if let Some(entity) = self.entities[level].unmoved_mut(entity).filter(|entity| mount(entity).is_some()) {
            set_step_height(&mut mob_mut(&mut entity.behavior).living.attributes, true);
        }
    }
}
