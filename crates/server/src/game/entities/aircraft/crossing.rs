//! What an aircraft keeps as it flies into another dimension by itself. The mod keeps none of it: there an aircraft only
//! crosses through portals, and comes out with its engine off and its riders seated anew.

use calcite_nbt::Compound;
use calcite_protocol::play::EntityValue;

use super::seats::set_seats;
use super::{ENGINE, FuelState, Interpolated, float, own, own_mut, state};
use crate::game::entities::entity::Entity;

pub struct Underway {
    pub speed: [f64; 3],
    throttle: f32,
    power: Interpolated,
    fuel_state: FuelState,
    seats: Compound,
}

/// How this aircraft is flying now, if it is one, by what the server knows itself.
pub fn underway(entity: &Entity) -> Option<Underway> {
    let aircraft = state(entity)?;
    Some(Underway {
        speed: entity.body.delta,
        throttle: float(&entity.data, ENGINE),
        power: aircraft.power,
        fuel_state: aircraft.fuel_state,
        seats: aircraft.seats.clone(),
    })
}

/// Flies on as before, once everyone is aboard again.
pub fn resume(entity: &mut Entity, underway: Underway) {
    if state(entity).is_none() {
        return;
    }
    entity.data.set(ENGINE, EntityValue::Float(underway.throttle));
    let aircraft = own_mut(entity);
    aircraft.power = underway.power;
    aircraft.fuel_state = underway.fuel_state;
    let aboard: Vec<String> = own(entity).seats.iter().map(|(uuid, _)| uuid.to_string()).collect();
    let mut seats = Compound::new();
    for (uuid, seat) in underway.seats.iter().filter(|(uuid, _)| aboard.contains(&uuid.to_string())) {
        seats.insert(uuid.to_string(), seat.clone());
    }
    if seats.len() == aboard.len() {
        set_seats(entity, seats);
    }
}
