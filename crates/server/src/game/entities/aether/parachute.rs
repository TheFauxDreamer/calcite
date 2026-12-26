//! `Parachute`: carries whoever opened it down slowly, and breaks when it lands or is left.

use calcite_data::attribute_ids::GRAVITY;
use calcite_protocol::play;

use super::super::dismount::{Alighting, Dismounted, can_dismount_to};
use super::super::entity::{Behavior, Entity};
use super::super::tick::{Effect, motion_effects};
use super::super::{ENTITY_DIE, create_entity, game_event};
use super::AetherEntity;
use crate::game::Game;
use crate::game::mounting::Mount;
use crate::game::play::body::Place;
use crate::messages::ConnectionId;
use crate::world::World;

pub const COLD_PARACHUTE: &str = "aether:cold_parachute";
pub const GOLDEN_PARACHUTE: &str = "aether:golden_parachute";
/// `getPassengerRidingPosition`: on top of the parachute, which is a block high, and 0.6 above that.
pub const SEAT: [f64; 3] = [0.0, 1.6, 0.0];
const PUFF_EVENT: u8 = 70;
const VERTICAL_DRAG: f64 = 0.98;
const HORIZONTAL_DRAG: f64 = 0.91_f32 as f64;
const FALL_OF_GRAVITY: f64 = -3.125;
const LEAST_FALL_SPEED: f64 = -0.25;
const SLOW_FALL: f64 = -0.5;
const PITCH_SHARE: f32 = 0.5;
const DISMOUNT_HEIGHT: f64 = 0.5;
const BLOCKED_HEIGHT: f64 = 1.0;
const BLOCKED_REACH: f64 = 0.5;
/// The horizontal directions by the quarter turns of a yaw: south, west, north, east.
const FACINGS: [[f64; 2]; 4] = [[0.0, 1.0], [-1.0, 0.0], [0.0, -1.0], [1.0, 0.0]];

#[derive(Default)]
pub struct Parachute {
    /// The living first passenger as the parachute's turn starts.
    rider: Option<Rider>,
}

#[derive(Clone, Copy)]
pub struct Rider {
    rotation: [f32; 2],
    gravity: f64,
}

/// A parachute a player opens: which, and how the player moves.
pub struct Opening {
    pub kind: &'static str,
    pub delta: [f64; 3],
}

pub fn is_parachute(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Aether(aether) if matches!(**aether, AetherEntity::Parachute(_)))
}

/// `getControllingPassenger`.
pub fn rider(entity: &Entity) -> Option<i32> {
    entity.passengers.first().copied().filter(|_| is_parachute(entity))
}

fn puff(entity: &Entity) -> Effect {
    Effect::ToTrackers(play::entity_event(entity.id, PUFF_EVENT))
}

pub fn tick(entity: &mut Entity, state: Option<Rider>, place: &Place, effects: &mut Vec<Effect>) {
    entity.base_tick(&place.world.levels[place.level], effects);
    let Some(rider) = state.filter(|_| !entity.passengers.is_empty()) else {
        die(entity, effects);
        return;
    };
    if entity.body.delta[1] > SLOW_FALL && entity.body.fall_distance > 1.0 {
        entity.body.fall_distance = 1.0;
    }
    let [yaw, pitch] = rider.rotation;
    entity.body.rotation = [yaw % 360.0, pitch * PITCH_SHARE % 360.0];
    let (physique, delta) = (entity.physique(0.0, 0.0).emitting_all(), entity.body.delta);
    entity.body.move_by(place, &physique, delta);
    effects.extend(motion_effects(entity));
    let [x, y, z] = entity.body.delta;
    let y = if entity.no_gravity() { y } else { y - rider.gravity } * VERTICAL_DRAG;
    let fall_speed = (rider.gravity * FALL_OF_GRAVITY).max(LEAST_FALL_SPEED);
    entity.body.delta = [x * HORIZONTAL_DRAG, y.max(fall_speed), z * HORIZONTAL_DRAG];
    effects.push(puff(entity));
    if entity.body.on_ground || entity.wetness.contact.is_in_any() || entity.body.vertical_collision_below {
        effects.push(Effect::Eject);
        die(entity, effects);
    }
}

fn die(entity: &Entity, effects: &mut Vec<Effect>) {
    effects.extend([puff(entity), Effect::Discard, game_event(entity, ENTITY_DIE)]);
}

/// `getDismountLocationForPassenger`: half a block up, or behind the parachute if there is no room.
pub fn dismount_location<P: Copy>(world: &World, level: usize, vehicle: &Entity, rider: &Alighting<P>) -> Dismounted<P> {
    let [x, y, z] = vehicle.body.position;
    let position = [x, y + DISMOUNT_HEIGHT, z];
    let size = rider.poses.first().map_or(rider.size, |(_, size)| *size);
    if can_dismount_to(world, level, &rider.context, size.area(position)) {
        return Dismounted { position, pose: None };
    }
    let quarter = ((f64::from(vehicle.body.rotation[0]) / 90.0 + 0.5).floor() as i32 & 3) as usize;
    let [step_x, step_z] = FACINGS[quarter];
    Dismounted { position: [x - step_x * BLOCKED_REACH, y + BLOCKED_HEIGHT, z - step_z * BLOCKED_REACH], pose: None }
}

impl Game {
    pub(in crate::game) fn begin_parachute_tick(&mut self, level: usize, id: i32) {
        let store = &self.entities[level];
        let Some(first) = store.get(id).filter(|entity| is_parachute(entity)).map(|entity| entity.passengers.first().copied()) else {
            return;
        };
        let connection = first.and_then(|first| store.player_connection(first));
        let rider = match connection {
            Some(connection) => self.player_mut(connection).map(|player| {
                player.forgive_floating();
                Rider { rotation: player.rotation(), gravity: player.gravity() }
            }),
            None => first.and_then(|first| self.entities[level].unmoved_mut(first)).and_then(|entity| {
                let rotation = entity.body.rotation;
                let Behavior::Mob(mob) = &mut entity.behavior else {
                    return None;
                };
                mob.living.attributes.ensure(GRAVITY);
                Some(Rider { rotation, gravity: mob.living.attributes.value(GRAVITY) })
            }),
        };
        if let Some(entity) = self.entities[level].unmoved_mut(id)
            && let Behavior::Aether(aether) = &mut entity.behavior
            && let AetherEntity::Parachute(parachute) = &mut **aether
        {
            parachute.rider = rider;
        }
    }

    /// The parachute appears under the player, who gets on it.
    pub(in crate::game) fn open_parachute(&mut self, level: usize, id: ConnectionId, opening: &Opening) {
        let Some([x, y, z]) = self.player(id).map(|player| player.position()) else {
            return;
        };
        let Some(mut parachute) = calcite_data::entity_type_id(opening.kind).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        parachute.body.set_position([x, y - 1.0, z]);
        parachute.body.delta = opening.delta;
        let vehicle = parachute.id;
        if self.player(id).is_some_and(|player| player.vehicle().is_some()) {
            self.stop_player_riding(id);
        }
        self.spawn_entity(level, parachute);
        self.start_player_riding(id, vehicle, Mount::Use);
        self.send_to_entity_trackers(level, vehicle, &play::entity_event(vehicle, PUFF_EVENT));
    }
}

impl Parachute {
    pub fn rider(&self) -> Option<Rider> {
        self.rider
    }
}
