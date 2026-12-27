use crate::outbox::Outbox;
use calcite_protocol::Component;
use calcite_protocol::play::{self, MoveVehicle};


use super::PlayListener;
use super::movement::{invalid, maximum_flying_ticks};
use crate::game::entities::controlling::controlling_player;
use crate::game::entities::{Entities, aircraft, boat, mob};
use crate::game::{Shared, translatable};
use crate::log;

const VEHICLE_RESET_TICKS: i32 = 20;

#[derive(Default)]
pub struct VehicleWatch {
    last_vehicle: Option<i32>,
    first_good: [f64; 3],
    last_good: [f64; 3],
    floating: bool,
    above_ground_ticks: i32,
}

impl PlayListener {
    pub fn controlled_vehicle(&self, store: &Entities) -> Option<i32> {
        let vehicle = store.root_vehicle(self.vehicle?);
        self.controls(store, vehicle).then_some(vehicle)
    }

    pub fn uncontrolled_vehicle(&self, store: &Entities) -> Option<(i32, Option<i32>)> {
        let vehicle = self.vehicle.filter(|&vehicle| !self.controls(store, vehicle))?;
        Some((vehicle, store.get(vehicle).and_then(|carrier| boat::controller(carrier).or_else(|| aircraft::pilot(carrier).map(|pilot| pilot.id)))))
    }

    pub fn own_known_movement(&self) -> [f64; 3] {
        self.movement.own_known_movement()
    }

    pub fn set_vehicle_movement(&mut self, movement: Option<[f64; 3]>) {
        self.movement.set_vehicle_movement(movement);
    }

    fn controls(&self, store: &Entities, vehicle: i32) -> bool {
        let (id, hands) = (self.entity_id, self.hand_items());
        store.get(vehicle).is_some_and(|carrier| {
            controlling_player(carrier, |passenger| (passenger == id).then_some(hands)) == Some(id)
        })
    }

    pub fn watched_vehicle(&self) -> Option<i32> {
        self.vehicle_watch.last_vehicle
    }

    /// Neither the player nor the vehicle has been in the air for any time.
    pub(in crate::game) fn forgive_floating(&mut self) {
        self.movement.reset_flying_ticks();
        self.vehicle_watch.above_ground_ticks = 0;
    }

    pub fn vehicle_goods(&self) -> ([f64; 3], [f64; 3]) {
        (self.vehicle_watch.first_good, self.vehicle_watch.last_good)
    }

    pub fn vehicle_moved(&mut self, position: [f64; 3], (delta, floating): ([f64; 3], bool), active: bool, now: u64) {
        if active {
            self.last_action = now;
        }
        self.movement.note_known_movement(delta);
        self.vehicle_watch.floating = floating;
        self.vehicle_watch.last_good = position;
    }

    pub fn reset_uncontrolled_vehicle(&mut self, store: &Entities, request: &MoveVehicle) -> Option<Vec<u8>> {
        let vehicle = store.get(store.root_vehicle(self.vehicle?))?;
        let ticks = self.movement.connection_ticks();
        let far = (0..3).map(|axis| (vehicle.body.position[axis] - request.position[axis]).powi(2)).sum::<f64>() > 1.0;
        if ticks - self.vehicle_reset_at <= VEHICLE_RESET_TICKS && !far {
            return None;
        }
        log::warn(&format!(
            "{} was expected to be controlling vehicle translation{{key='entity.{}', args=[]}} but was not. Resetting vehicle position.",
            self.profile.name,
            vehicle.definition().name.replace(':', ".")
        ));
        self.vehicle_reset_at = ticks;
        Some(play::vehicle_position(vehicle.body.position, vehicle.body.rotation))
    }

    pub(super) fn vehicle_move_wanted(&mut self, request: &MoveVehicle, shared: &Shared, commands: &Outbox) -> Result<bool, Component> {
        if invalid(request.position, request.rotation) {
            return Err(translatable("multiplayer.disconnect.invalid_vehicle_movement"));
        }
        let awaiting = self.situated(shared, commands, |movement, situation| movement.update_awaiting_teleport(situation));
        Ok(!awaiting && self.movement.client_loaded())
    }

    pub(super) fn watch_vehicle(&mut self, store: &Entities) -> Option<Component> {
        let controlled = self.controlled_vehicle(store).and_then(|vehicle| store.get(vehicle));
        let watch = &mut self.vehicle_watch;
        let Some(vehicle) = controlled else {
            *watch = VehicleWatch::default();
            return None;
        };
        watch.last_vehicle = Some(vehicle.id);
        watch.first_good = vehicle.body.position;
        watch.last_good = vehicle.body.position;
        if !watch.floating {
            watch.above_ground_ticks = 0;
            return None;
        }
        watch.above_ground_ticks += 1;
        let gravity = if aircraft::state(vehicle).is_some() {
            0.0
        } else if boat::state(vehicle).is_some() { boat::gravity(vehicle) } else { mob::gravity(vehicle) };
        if watch.above_ground_ticks <= maximum_flying_ticks(gravity) {
            return None;
        }
        log::warn(&format!("{} was kicked for floating a vehicle too long!", self.profile.name));
        Some(translatable("multiplayer.disconnect.flying"))
    }
}
