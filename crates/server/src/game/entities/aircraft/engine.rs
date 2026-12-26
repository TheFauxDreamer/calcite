//! The engine: its throttle, its boilers and how much of its power the fuel gives.

use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::{ENGINE, LOW_ON_FUEL, Properties, UTILIZATION, float, own, own_mut, pilot};
use crate::game::entities::entity::Entity;
use crate::modded::aircraft::Model;
use crate::modded::aircraft::config::config;
use crate::modded::aircraft::data::Stat;

pub const TARGET_FUEL: i32 = 1000;
const LOW_FUEL: i32 = 900;
const LOW_POWER: f32 = 0.75;
const PEDALLING_FOOD: i32 = 5;
const REACTION: f32 = 20.0;
const AIRSHIP_REACTION: f32 = 50.0;
const WARSHIP_REACTION: f32 = 100.0;
const DROWNED_POWER: f32 = 0.1;

/// What the pilot was last told about the fuel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FuelState {
    Never,
    Empty,
    Fueled,
    Low,
}

/// `getEngineTarget`: the throttle.
pub fn engine_target(entity: &Entity) -> f32 {
    float(&entity.data, ENGINE)
}

/// A creative pilot flies without fuel, unless the config says otherwise.
fn free_fuel(entity: &Entity) -> bool {
    !config().burn_fuel_in_creative && pilot(entity).is_some_and(|pilot| pilot.player) && own(entity).crew.creative
}

/// `isFuelLow`, which tells the clients too.
pub fn fuel_low(entity: &mut Entity) -> bool {
    if own(entity).model == Model::Gyrodyne || free_fuel(entity) {
        return false;
    }
    let low = own(entity).fuel.iter().all(|fuel| *fuel <= LOW_FUEL);
    entity.data.set(LOW_ON_FUEL, EntityValue::Bool(low));
    low
}

/// `getFuelUtilization`: how much of its power the engine has, from the boilers that burn. A gyrodyne is pedalled.
pub fn utilization(entity: &mut Entity) -> f32 {
    if own(entity).model == Model::Gyrodyne {
        let fed = pilot(entity).is_none_or(|pilot| !pilot.player) || own(entity).crew.food > PEDALLING_FOOD;
        return if fed { 1.0 } else { 0.0 };
    }
    if config().fuel_consumption == 0.0 || free_fuel(entity) || own(entity).fuel.is_empty() {
        return 1.0;
    }
    let running = own(entity).fuel.iter().filter(|fuel| **fuel > 0).count();
    let share = running as f32 / own(entity).fuel.len() as f32;
    let utilization = share * if fuel_low(entity) { LOW_POWER } else { 1.0 };
    entity.data.set(UTILIZATION, EntityValue::Float(utilization));
    utilization
}

/// `getEnginePower`.
pub fn engine_power(entity: &mut Entity) -> f32 {
    let utilization = utilization(entity);
    (f64::from(own(entity).power.smooth()) * f64::from(utilization).sqrt()) as f32
}

/// `setEngineTarget`: an engine without fuel can only be turned off.
pub fn set_engine_target(entity: &mut Entity, target: f32) {
    if utilization(entity) > 0.0 || target == 0.0 {
        entity.data.set(ENGINE, EntityValue::Float(target));
    }
}

/// `getFuelConsumption`.
pub fn fuel_consumption(entity: &Entity) -> f32 {
    engine_target(entity) * Properties::of(entity).get(Stat::Fuel) * config().fuel_consumption
}

pub fn consume_fuel(entity: &mut Entity) {
    if own(entity).fuel.is_empty() {
        return;
    }
    let mut consumption = fuel_consumption(entity);
    while consumption > 0.0 && (consumption >= 1.0 || entity.random.next_float() < consumption) {
        for fuel in own_mut(entity).fuel.iter_mut().filter(|fuel| **fuel > 0) {
            *fuel -= 1;
        }
        consumption -= 1.0;
    }
}

/// The start of `EngineVehicle.tick`'s own part: the engine follows its throttle, and stops without anyone aboard.
pub fn spin(entity: &mut Entity) {
    let reaction = match own(entity).model {
        Model::Airship | Model::CargoAirship => AIRSHIP_REACTION,
        Model::Warship => WARSHIP_REACTION,
        _ => REACTION,
    };
    let acceleration = Properties::of(entity).get(Stat::Acceleration);
    let drowned = entity.in_water() && own(entity).model != Model::BambooHopper;
    let target = engine_target(entity) * if drowned { DROWNED_POWER } else { 1.0 };
    let power = &mut own_mut(entity).power;
    power.set_steps(reaction / acceleration);
    power.update(target);
    if entity.passengers.is_empty() && engine_target(entity) > 0.0 {
        set_engine_target(entity, 0.0);
    }
}
