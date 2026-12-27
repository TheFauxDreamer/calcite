use calcite_data::{entity_is, tags};

use super::Entities;
use super::entity::Entity;
use super::{aircraft, boat, mob};

const MOB: &str = "Mob";
const ENTITY_TAGS: &str = "minecraft:entity_type";
const NON_CONTROLLING_RIDER: &str = "minecraft:non_controlling_rider";

pub fn controlling_player(entity: &Entity, hands_of: impl Fn(i32) -> Option<[u32; 2]>) -> Option<i32> {
    let is_player = |id: i32| hands_of(id).is_some();
    boat::controller(entity)
        .or_else(|| aircraft::pilot(entity).map(|pilot| pilot.id))
        .filter(|id| is_player(*id))
        .or_else(|| super::aether::parachute::rider(entity).filter(|id| is_player(*id)))
        .or_else(|| mob::steering_passenger(entity, &hands_of))
        .or_else(|| mob::saddle_controller(entity, is_player))
        .or_else(|| mob::happy_ghast_controller(entity, is_player))
}

pub fn controlling_passenger(entity: &Entity, store: &Entities, hands_of: impl Fn(i32) -> Option<[u32; 2]>) -> Option<i32> {
    controlling_player(entity, hands_of).or_else(|| controlling_mob(entity, store))
}

pub fn controlling_mob(entity: &Entity, store: &Entities) -> Option<i32> {
    if aircraft::state(entity).is_some() {
        return aircraft::pilot(entity).filter(|pilot| !pilot.player).map(|pilot| pilot.id);
    }
    let first = *entity.passengers.first()?;
    steers(entity, store.get(first)?).then_some(first)
}

pub fn steers(vehicle: &Entity, rider: &Entity) -> bool {
    if mob::aether::mount::mount(vehicle).is_some() {
        return mob::aether::mount::controller(vehicle) == Some(rider.id) && mob::state(rider).is_some();
    }
    vehicle.passengers.first() == Some(&rider.id)
        && entity_is(vehicle.kind, MOB)
        && mob::state(vehicle).is_some_and(|_| !mob::no_ai(&vehicle.data))
        && entity_is(rider.kind, MOB)
        && mob::state(rider).is_some()
        && can_control_vehicle(rider.kind)
}

fn can_control_vehicle(kind: usize) -> bool {
    !tags().get(ENTITY_TAGS, NON_CONTROLLING_RIDER).is_some_and(|types| types.contains(&(kind as u32)))
}
