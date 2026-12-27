//! Seats. A synced compound says who sits where by uuid; seat 0 is the pilot's.

use calcite_java::mth::{self, RAD_TO_DEG, wrap_degrees};
use calcite_java::uuid::uuid_to_string;
use calcite_math::JavaFloat;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::{INPUT, SEATS, own, own_mut, seats_value, state, vehicle, width_across};
use crate::game::entities::boat::escape_vector;
use crate::game::entities::dismount::{Alighting, Dismounted, can_dismount_to};
use crate::game::entities::entity::Entity;
use crate::modded::aircraft::Model;
use crate::modded::aircraft::data::{Posture, Seat};
use crate::modded::aircraft::matrix::{Matrix4, Quaternion};
use crate::physics::block_floor_height;
use crate::world::World;

pub(super) const GUNNER_SEAT: usize = 1;
const MAX_TURN: f32 = 105.0;
const MAX_GUNNER_TURN: f32 = 45.0;
const MAX_GUNNER_PITCH: f32 = 30.0;
const SIDEWAYS: [f32; 2] = [90.0, 270.0];
const CROWDED: usize = 2;
const INPUT_TIMEOUT: i64 = 30;
const DISMOUNT_TURN: f32 = 90.0;

/// Someone aboard, as the aircraft knows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rider {
    pub id: i32,
    pub uuid: u128,
    pub player: bool,
    pub living: bool,
}

/// Which way a rider faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub y_rot: f32,
    pub x_rot: f32,
    pub body: f32,
    pub head: f32,
}

/// `getPassengerSpace`.
pub fn capacity(entity: &Entity) -> usize {
    vehicle(entity).capacity()
}

fn assigned(seats: &Compound, uuid: u128) -> Option<i32> {
    seats.get(&uuid_to_string(uuid)).and_then(Tag::int_value)
}

fn rider(entity: &Entity, id: i32) -> Option<&Rider> {
    own(entity).riders.iter().find(|rider| rider.id == id)
}

/// `getSeatIndex`.
fn seat_of(entity: &Entity, id: i32) -> Option<usize> {
    let rider = rider(entity, id)?;
    assigned(&own(entity).seats, rider.uuid).and_then(|seat| usize::try_from(seat).ok()).filter(|seat| *seat < capacity(entity))
}

/// `getPassengerInSeat`.
pub fn passenger_in(entity: &Entity, seat: usize) -> Option<&Rider> {
    entity.passengers.iter().find(|id| seat_of(entity, **id) == Some(seat)).and_then(|id| rider(entity, *id))
}

/// `getControllingPassenger`: the living one in seat 0.
pub fn pilot(entity: &Entity) -> Option<&Rider> {
    state(entity)?;
    passenger_in(entity, 0).filter(|rider| rider.living)
}

fn first_seat(player: bool) -> usize {
    usize::from(!player)
}

/// `findFreeSeat`: players try the pilot's seat first and others last.
fn free_seat(player: bool, taken: &[i32], capacity: usize) -> Option<usize> {
    let free = |seat: &usize| !taken.contains(&(*seat as i32));
    (first_seat(player)..capacity).find(free).or_else(|| Some(0).filter(|seat| capacity > 0 && free(seat)))
}

/// `canAddPassenger`.
pub fn can_board(entity: &Entity, player: bool) -> bool {
    let capacity = capacity(entity);
    entity.passengers.len() < capacity && !entity.eye_in_water() && (first_seat(player)..capacity).any(|seat| passenger_in(entity, seat).is_none())
}

pub(super) fn set_seats(entity: &mut Entity, seats: Compound) {
    let value = seats_value(entity.kind, &seats);
    own_mut(entity).seats = seats;
    entity.data.set(SEATS, value);
}

fn take_seat(seats: &mut Compound, uuid: u128, seat: usize) {
    seats.insert(uuid_to_string(uuid), Tag::Int(seat as i32));
}

/// What `addPassenger` does after the passenger is aboard.
pub fn boarded(entity: &mut Entity, rider: Rider) {
    if state(entity).is_none() {
        return;
    }
    let riders = &mut own_mut(entity).riders;
    riders.retain(|known| known.id != rider.id);
    riders.push(rider);
    if seat_of(entity, rider.id).is_some() {
        return;
    }
    let mut seats = own(entity).seats.clone();
    let taken: Vec<i32> = seats.iter().map(|(_, seat)| seat.int_value().unwrap_or(-1)).collect();
    match free_seat(rider.player, &taken, capacity(entity)) {
        Some(seat) => {
            take_seat(&mut seats, rider.uuid, seat);
            set_seats(entity, seats);
        }
        None => own_mut(entity).reconcile = true,
    }
}

/// What `removePassenger` does once the passenger is gone.
pub fn left(entity: &mut Entity, id: i32) {
    if state(entity).is_none() {
        return;
    }
    let Some(gone) = rider(entity, id).copied() else {
        return;
    };
    own_mut(entity).riders.retain(|rider| rider.id != id);
    let mut seats = own(entity).seats.clone();
    seats.remove(&uuid_to_string(gone.uuid));
    set_seats(entity, seats);
    check_input_pilot(entity);
}

/// The seats of an aircraft whose riders got off before it was copied to another dimension.
pub fn forget_seats(entity: &mut Entity) {
    if state(entity).is_some() {
        set_seats(entity, Compound::new());
    }
}

/// `reconcilePassengerSeats`, before a tick that needs it.
pub fn reconcile(entity: &mut Entity) {
    let capacity = capacity(entity);
    let aircraft = own_mut(entity);
    if !std::mem::take(&mut aircraft.reconcile) && aircraft.seated_capacity == Some(capacity) {
        return;
    }
    aircraft.seated_capacity = Some(capacity);
    let mut seats = Compound::new();
    let mut taken = Vec::new();
    let aboard: Vec<Rider> = entity.passengers.iter().filter_map(|id| rider(entity, *id).copied()).collect();
    for rider in &aboard {
        if let Some(seat) = seat_of(entity, rider.id).filter(|seat| !taken.contains(&(*seat as i32))) {
            taken.push(seat as i32);
            take_seat(&mut seats, rider.uuid, seat);
        }
    }
    for rider in &aboard {
        if assigned(&seats, rider.uuid).is_some() {
            continue;
        }
        if let Some(seat) = free_seat(rider.player, &taken, capacity) {
            taken.push(seat as i32);
            take_seat(&mut seats, rider.uuid, seat);
        }
    }
    set_seats(entity, seats);
}

/// `changeSeat`: the seat the player had, and whoever sat in the one they took.
pub fn change_seat(entity: &mut Entity, id: i32, target: i32) -> Option<(usize, Option<Rider>)> {
    let target = usize::try_from(target).ok().filter(|target| *target < capacity(entity))?;
    let current = seat_of(entity, id).filter(|current| *current != target)?;
    let mover = *rider(entity, id)?;
    let occupant = passenger_in(entity, target).copied();
    let mut seats = own(entity).seats.clone();
    take_seat(&mut seats, mover.uuid, target);
    if let Some(occupant) = occupant {
        take_seat(&mut seats, occupant.uuid, current);
    }
    set_seats(entity, seats);
    check_input_pilot(entity);
    Some((current, occupant))
}

/// `receivePilotInput`, from the pilot.
pub fn receive_input(entity: &mut Entity, uuid: u128, input: [f32; 3], game_time: i64) {
    own_mut(entity).input = Some((uuid, game_time));
    for (slot, value) in INPUT.into_iter().zip(input) {
        entity.data.set(slot, EntityValue::Float(value.java_clamp(-1.0, 1.0)));
    }
}

fn check_input_pilot(entity: &mut Entity) {
    let pilot = pilot(entity).filter(|pilot| pilot.player).map(|pilot| pilot.uuid);
    if own(entity).input.is_some_and(|(uuid, _)| pilot != Some(uuid)) {
        clear_input(entity);
    }
}

/// `validatePilotInput`: input counts while its sender flies the aircraft, for a second and a half.
pub fn validate_input(entity: &mut Entity, game_time: i64) {
    check_input_pilot(entity);
    if own(entity).input.is_some_and(|(_, received)| game_time - received >= INPUT_TIMEOUT) {
        clear_input(entity);
    }
}

fn clear_input(entity: &mut Entity) {
    if own_mut(entity).input.take().is_some() {
        for slot in INPUT {
            entity.data.set(slot, EntityValue::Float(0.0));
        }
    }
}

/// `getPassengerPosition`, for the layout with as many seats as the highest one in use.
fn position_in(entity: &Entity, id: i32) -> Option<Seat> {
    let layout = entity.passengers.iter().filter_map(|id| seat_of(entity, *id)).map(|seat| seat + 1).max()?;
    vehicle(entity).seat(layout, seat_of(entity, id)?).cloned()
}

/// How a rider sits.
pub fn posture(entity: &Entity, id: i32) -> Option<Posture> {
    position_in(entity, id).map(|seat| seat.posture)
}

fn gunner(entity: &Entity, id: i32) -> bool {
    own(entity).model == Model::Warship && passenger_in(entity, GUNNER_SEAT).is_some_and(|gunner| gunner.id == id)
}

/// `boneOffset`.
fn swung(position: [f32; 3], rotation: [f32; 3], origin: [f32; 3]) -> [f32; 3] {
    let turned = Quaternion::from_xyz(rotation).transform([0, 1, 2].map(|axis| position[axis] - origin[axis]));
    [0, 1, 2].map(|axis| turned[axis] + origin[axis])
}

/// Where the gunner sits as the warship's turret turns.
pub fn gunner_position(entity: &Entity) -> [f32; 3] {
    let [yaw, pitch] = own(entity).turret.map(|turret| turret.smooth_now() / 180.0 * std::f32::consts::PI);
    let turned = swung([0.0, 0.5, 2.5], [0.0, -yaw, 0.0], [0.0, 0.5, 2.0]);
    swung(turned, [pitch, 0.0, 0.0], [0.0, 0.5, 0.9])
}

/// Where a rider sits. `hold` is the rider's own attachment point.
pub fn rider_position(entity: &Entity, id: i32, hold: [f64; 3]) -> Option<[f64; 3]> {
    let seat = if gunner(entity, id) { gunner_position(entity) } else { position_in(entity, id)?.position };
    let at = [0, 1, 2].map(|axis| seat[axis] - hold[axis] as f32);
    Some(transform(entity).transform(at).map(f64::from))
}

/// `getVehicleTransform`. The server's own aircraft never roll.
pub fn transform(entity: &Entity) -> Matrix4 {
    let [yaw, pitch] = entity.body.rotation;
    Matrix4::of_vehicle(entity.body.position, [yaw, pitch, 0.0])
}

/// How a rider faces after `positionRider`.
pub fn turn_rider(entity: &Entity, id: i32, animal: bool, before: Turn) -> Option<Turn> {
    let aircraft = state(entity)?;
    let [yaw, pitch] = entity.body.rotation;
    if gunner(entity, id) {
        let off = wrap_degrees(before.y_rot - yaw);
        let y_rot = before.y_rot + off.java_clamp(-MAX_GUNNER_TURN, MAX_GUNNER_TURN) - off;
        let raised = wrap_degrees(before.x_rot - pitch);
        let x_rot = before.x_rot + raised.java_clamp(-MAX_GUNNER_PITCH, MAX_GUNNER_PITCH) - raised;
        return Some(Turn { y_rot, x_rot: crate::game::entities::entity::pitch(x_rot), body: yaw + aircraft.turret[0].smooth_now(), head: y_rot });
    }
    let seat = position_in(entity, id)?;
    let mut turn = before;
    if aircraft.model != Model::Quadrocopter {
        turn.y_rot += yaw - aircraft.old_yaw;
        turn.head += yaw - aircraft.old_yaw;
    }
    let seat_yaw = seat.yaw * RAD_TO_DEG;
    turn.body = yaw + seat_yaw;
    if seat_yaw == 0.0 {
        let off = wrap_degrees(turn.y_rot - yaw);
        turn.y_rot = turn.y_rot + off.java_clamp(-MAX_TURN, MAX_TURN) - off;
        turn.head = turn.y_rot;
    }
    if animal && entity.passengers.len() > CROWDED {
        let sideways = SIDEWAYS[usize::from(id % 2 != 0)];
        turn.body += sideways;
        turn.head += sideways;
    }
    Some(turn)
}

/// `getDismountLocationForPassenger`, before it falls back to the top of the aircraft. The mod cuts the exit's
/// coordinates off instead of flooring them.
pub fn dismount_location<P: Copy>(world: &World, level: usize, entity: &Entity, rider: &Alighting<P>) -> Option<Dismounted<P>> {
    let turn = if own(entity).model == Model::BambooHopper { 0.0 } else { DISMOUNT_TURN };
    let [dx, _, dz] = escape_vector(f64::from(width_across(entity.size())), f64::from(width_across(rider.size)), entity.body.rotation[0] + turn);
    let [x, y, z] = entity.body.position;
    let (exit_x, exit_z) = (x + dx, z + dz);
    let exit = [exit_x as i32, y as i32, exit_z as i32];
    let floor = [exit[0], exit[1] - 1, exit[2]];
    if world.levels[level].fluid(floor).kind().is_water() {
        return None;
    }
    let heights = [exit, floor].map(|block| (block, block_floor_height(world, level, block)));
    let places: Vec<[f64; 3]> = heights.into_iter().filter(|(_, height)| !height.is_infinite() && *height < 1.0).map(|(block, height)| [exit_x, f64::from(block[1]) + height, exit_z]).collect();
    rider.poses.iter().find_map(|&(pose, size)| {
        let place = places.iter().find(|place| can_dismount_to(world, level, &rider.context, size.area(**place)))?;
        Some(Dismounted { position: *place, pose: Some(pose) })
    })
}

/// The direction a rotorcraft moves in: its yaw alone, whatever its pitch.
pub(super) fn level_direction(yaw: f32, right: bool) -> [f32; 3] {
    let radians = std::f32::consts::PI / 180.0;
    let (away, along) = (f64::from(-yaw * radians), f64::from(yaw * radians));
    let [x, z] = if right { [mth::cos(away), mth::sin(along)] } else { [mth::sin(away), mth::cos(along)] };
    let scale = 1.0 / (x * x + (0.0 * 0.0 + z * z)).sqrt();
    [x * scale, 0.0 * scale, z * scale]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_take_the_pilots_seat_first_and_others_last() {
        assert_eq!(free_seat(true, &[], 3), Some(0));
        assert_eq!(free_seat(false, &[], 3), Some(1));
        assert_eq!(free_seat(false, &[1, 2], 3), Some(0));
        assert_eq!(free_seat(true, &[0], 3), Some(1));
        assert_eq!(free_seat(false, &[], 1), Some(0));
        assert_eq!(free_seat(true, &[0, 1], 2), None);
        assert_eq!(free_seat(true, &[], 0), None);
    }

    #[test]
    fn rotorcraft_move_the_way_they_face() {
        let [x, _, z] = level_direction(90.0, false);
        assert!((x + 1.0).abs() < 1.0e-4 && z.abs() < 1.0e-4);
    }
}
