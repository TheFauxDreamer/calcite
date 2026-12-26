//! What an aircraft's tick does before and after its own part, `VehicleEntity.tick` and `EngineVehicle.tick`.

use calcite_java::mth::wrap_degrees;
use calcite_items::ItemStack;
use calcite_math::JavaFloat;
use calcite_random::RandomSource;

use crate::game::Game;
use crate::game::entities::aircraft::{self, Crew, FuelState, TARGET_FUEL};
use crate::game::entities::pushing::Pushee;
use crate::game::entities::{Entity, mob};
use crate::game::mounting::Mount;
use crate::modded::aircraft::Model;
use crate::modded::aircraft::boarding::may_board;
use crate::modded::aircraft::config::config;
use crate::modded::aircraft::data::{SlotKind, Stat};
use crate::modded::aircraft::fuel;
use crate::modded::aircraft::messages::inventory_update;

const OVERWORLD: usize = 0;
const SEARCH: [f64; 3] = [0.2_f32 as f64, -0.01_f32 as f64, 0.2_f32 as f64];
const DROWNING_TICKS: i32 = 200;
const REGENERATED: f32 = 0.05;
const PEDALLING: f32 = 0.025;
const GUNNER_SEAT: usize = 1;
const TURRET_YAW: f32 = 75.0;
const TURRET_PITCH: f32 = 30.0;
const DISTANCE: &str = "immersive_aircraft:distance_total";
const TIME: &str = "immersive_aircraft:time_in_aircraft";
const FUEL_BURNED: &str = "immersive_aircraft:fuel_burned";

/// What an aircraft's fuel says to its pilot, `[low, out, none]`.
const FUEL_NOTES: [&str; 3] = ["immersive_aircraft.fuel.low", "immersive_aircraft.fuel.out", "immersive_aircraft.fuel.none"];
const FAT_NOTES: [&str; 3] = ["immersive_aircraft.fat.low", "immersive_aircraft.fat.out", "immersive_aircraft.fat.none"];

impl Game {
    fn aircraft_crew(&self, level: usize, entity: &Entity) -> Crew {
        let store = &self.entities[level];
        let player = |id: i32| store.player_connection(id).and_then(|connection| self.player(connection));
        let mut crew = Crew::default();
        if let Some(pilot) = aircraft::pilot(entity) {
            match player(pilot.id) {
                Some(player) => (crew.creative, crew.food, crew.pilot_head) = (player.is_creative(), player.food_level(), player.head_rotation()),
                None => crew.pilot_head = store.get(pilot.id).map_or(0.0, Entity::y_head_rot),
            }
        }
        crew.gunner = aircraft::passenger_in(entity, GUNNER_SEAT).and_then(|gunner| match player(gunner.id) {
            Some(player) => Some([player.head_rotation(), player.rotation()[1]]),
            None => store.get(gunner.id).map(|gunner| [gunner.y_head_rot(), gunner.body.rotation[1]]),
        });
        crew
    }

    /// Refreshes what an aircraft knows of its crew, before anything asks its engine.
    pub(in crate::game) fn update_aircraft_crew(&mut self, level: usize, id: i32) {
        let Some(crew) = self.entities[level].get(id).filter(|entity| aircraft::state(entity).is_some()).map(|entity| self.aircraft_crew(level, entity)) else {
            return;
        };
        if let Some(aircraft) = self.entities[level].get_mut(id).and_then(aircraft::state_mut) {
            aircraft.crew = crew;
        }
    }

    pub(in crate::game) fn begin_aircraft_tick(&mut self, level: usize, id: i32) {
        if self.entities[level].get(id).and_then(aircraft::state).is_none() {
            return;
        }
        self.adopt_viewed_cargo(level, id);
        self.sync_aircraft_slot(level, id);
        self.update_aircraft_crew(level, id);
        if let Some(entity) = self.entities[level].get_mut(id) {
            aircraft::mount_weapons(entity);
        }
        let game_time = self.shared.world.levels[level].game_time();
        if let Some(entity) = self.entities[level].get_mut(id) {
            aircraft::reconcile(entity);
            aircraft::validate_input(entity, game_time);
        }
    }

    /// `SparseSimpleInventory.tick`: one slot a tick, told to the whole level when its item is another.
    fn sync_aircraft_slot(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let last = aircraft::vehicle(entity).last_sync_index();
        let ticks = entity.tick_count.wrapping_add(1);
        let Some(aircraft) = aircraft::state_mut(entity).filter(|_| last != 0) else {
            return;
        };
        let slot = ticks.rem_euclid(last as i32) as usize;
        let stack = aircraft.cargo.items.get(slot).cloned().flatten().filter(|stack| !stack.is_empty());
        let item = stack.as_ref().map(|stack| stack.item);
        match aircraft.told.get_mut(slot) {
            Some(told) if *told != item => *told = item,
            _ => return,
        }
        let packet = inventory_update(id, slot, stack.as_ref());
        self.send_to_level(level, &packet, |player| player.open_chest_vehicle_id() != Some(id));
    }

    /// Takes over what a menu or a hopper did to the aircraft's inventory while the menu has it.
    pub(in crate::game) fn adopt_viewed_cargo(&mut self, level: usize, id: i32) {
        let Some(chest) = self.shared.world.levels[level].entity_chest(id) else {
            return;
        };
        if let Some(aircraft) = self.entities[level].get_mut(id).and_then(aircraft::state_mut)
            && aircraft.cargo.items != chest.items
        {
            aircraft.cargo.items.clone_from(&chest.items);
        }
    }

    /// Lets whoever has the aircraft's menu open see what it changed in its own inventory.
    pub(in crate::game) fn share_aircraft_cargo(&mut self, level: usize, id: i32) {
        let Some(aircraft) = self.entities[level].get(id).and_then(aircraft::state) else {
            return;
        };
        if let Some(chest) = self.shared.world.levels[level].entity_chest_mut(id)
            && chest.items != aircraft.cargo.items
        {
            chest.items.clone_from(&aircraft.cargo.items);
        }
    }

    pub(in crate::game) fn finish_aircraft_tick(&mut self, level: usize, id: i32, players: &[Pushee]) {
        if !self.entities[level].get(id).is_some_and(|entity| !entity.removed && aircraft::state(entity).is_some()) {
            self.share_aircraft_cargo(level, id);
            return;
        }
        self.board_touching(level, id, players);
        self.tick_aircraft_health(level, id);
        self.run_aircraft_engine(level, id);
        self.share_aircraft_cargo(level, id);
    }

    /// Whatever touches an aircraft no player flies gets aboard, if the config lets it.
    fn board_touching(&mut self, level: usize, id: i32, players: &[Pushee]) {
        let Some(vehicle) = self.entities[level].get(id).filter(|vehicle| aircraft::flown_by_server(vehicle)) else {
            return;
        };
        let width = vehicle.size().width;
        let area = vehicle.bounding_box().inflate(SEARCH);
        let found = {
            let crowd = self.crowd(level, players);
            crowd.pushable_by(&crowd.pusher(vehicle), &area)
        };
        for other in found {
            let carries = self.entities[level].get(other.id).is_some_and(|entity| entity.passengers.contains(&id));
            if carries || other.passenger || other.width >= width || !other.living || !may_board(other.kind) {
                continue;
            }
            match self.entities[level].player_connection(other.id) {
                Some(connection) => _ = self.start_player_riding(connection, id, Mount::Use),
                None => self.start_riding_entity(level, other.id, id),
            }
        }
    }

    fn tick_aircraft_health(&mut self, level: usize, id: i32) {
        let game_time = self.shared.world.levels[level].game_time();
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        if entity.in_water() && entity.eye_in_water() && aircraft::state(entity).is_some_and(|aircraft| aircraft.drowning < DROWNING_TICKS) {
            // The bubbles are the client's, but the server rolls for them.
            for _ in 0..aircraft::shapes(entity).len() * 3 {
                entity.random.next_double();
            }
            if let Some(aircraft) = aircraft::state_mut(entity) {
                aircraft.drowning += 1;
            }
        }
        let every = i64::from(config().regenerate_every);
        if every > 0 && game_time % every == 0 {
            let durability = aircraft::Properties::of(entity).get(Stat::Durability);
            aircraft::repair(entity, REGENERATED / durability);
        }
        let pilot = aircraft::pilot(entity).filter(|pilot| pilot.player).map(|pilot| pilot.uuid);
        let [x, y, z] = aircraft::speed(entity);
        if let Some(pilot) = pilot {
            let distance = (x * x + y * y + z * z).sqrt() * 100.0;
            self.award_named(pilot, DISTANCE, (distance + 0.5).floor() as i32);
            self.award_named(pilot, TIME, 1);
        }
    }

    fn run_aircraft_engine(&mut self, level: usize, id: i32) {
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        aircraft::spin(&mut entity);
        aircraft::consume_fuel(&mut entity);
        let pilot = aircraft::pilot(&entity).filter(|pilot| pilot.player).copied();
        let mut burned = Vec::new();
        let mut note = None;
        if entity.passengers.is_empty() {
            set_fuel_state(&mut entity, FuelState::Never);
        } else {
            burned = refuel(&mut entity, &mut self.shared.world.levels[OVERWORLD]);
            if pilot.is_some() {
                note = fuel_note(&mut entity);
            }
        }
        // `handleWarnings` asks for the power each tick, which tells the clients about the fuel.
        aircraft::engine_power(&mut entity);
        let model = aircraft::state(&entity).map(|aircraft| aircraft.model);
        let pedalled = pilot.filter(|_| model == Some(Model::Gyrodyne)).map(|pilot| (pilot.id, aircraft::fuel_consumption(&entity) * PEDALLING));
        if model == Some(Model::Warship) {
            turn_turret(&mut entity);
        }
        self.entities[level].restore(entity);
        if let Some(pilot) = pilot {
            for time in burned {
                self.award_named(pilot.uuid, FUEL_BURNED, time);
            }
            if let Some(note) = note {
                self.overlay_to(pilot.uuid, note);
            }
        }
        if let Some((pilot, consumption)) = pedalled
            && let Some(connection) = self.entities[level].player_connection(pilot)
            && let Some(player) = self.player_mut(connection)
        {
            player.exhaust(consumption);
        }
    }
}

fn set_fuel_state(entity: &mut Entity, state: FuelState) {
    if let Some(aircraft) = aircraft::state_mut(entity) {
        aircraft.fuel_state = state;
    }
}

/// `refuel`: each boiler burns what is in its slot until it is hot enough. Returns how long each piece burns.
fn refuel(entity: &mut Entity, overworld: &mut crate::world::Level) -> Vec<i32> {
    let slots: Vec<usize> = aircraft::vehicle(entity).slots_of(&SlotKind::Boiler).collect();
    let Some(aircraft) = aircraft::state_mut(entity) else {
        return Vec::new();
    };
    let mut burned = Vec::new();
    for (tank, slot) in aircraft.fuel.iter_mut().zip(slots) {
        while *tank <= TARGET_FUEL {
            let time = aircraft.cargo.items.get_mut(slot).map_or(0, |held: &mut Option<ItemStack>| fuel::burn(overworld, held));
            if time <= 0 {
                break;
            }
            *tank += time;
            burned.push(time);
        }
    }
    burned
}

/// What to tell the pilot about the fuel, once each time it changes.
fn fuel_note(entity: &mut Entity) -> Option<&'static str> {
    let aircraft = aircraft::state(entity)?;
    let [low, out, none] = if aircraft.model == Model::Gyrodyne { FAT_NOTES } else { FUEL_NOTES };
    let before = aircraft.fuel_state;
    let running = aircraft::utilization(entity) > 0.0;
    let (state, note) = if running && aircraft::fuel_low(entity) {
        (FuelState::Low, low)
    } else if running {
        (FuelState::Fueled, "")
    } else {
        (FuelState::Empty, if before == FuelState::Fueled { out } else { none })
    };
    set_fuel_state(entity, state);
    (state != before && !note.is_empty()).then_some(note)
}

/// The warship's turret follows whoever sits at it.
fn turn_turret(entity: &mut Entity) {
    let yaw = entity.body.rotation[0];
    let Some(aircraft) = aircraft::state_mut(entity) else {
        return;
    };
    let [turret_yaw, turret_pitch] = &mut aircraft.turret;
    let [head, pitch] = aircraft.crew.gunner.unwrap_or([yaw, 0.0]);
    turret_yaw.update(wrap_degrees(head - yaw).java_clamp(-TURRET_YAW, TURRET_YAW));
    turret_pitch.update(pitch.java_clamp(-TURRET_PITCH, TURRET_PITCH));
}
