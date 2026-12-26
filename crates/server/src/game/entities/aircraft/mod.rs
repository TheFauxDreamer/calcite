//! Immersive Aircraft's seven aircraft, in a modpack build that has them. The player in seat 0 flies one from their own
//! client; the server flies it only while no player sits there.

mod damage;
mod engine;
mod flight;
mod interpolated;
mod seats;
mod shapes;
mod tick;

use std::sync::Arc;

use calcite_data::{ContainerKind, entity_data_layout};
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::data::SynchedData;
use super::entity::{Behavior, Entity};
use super::vehicle::Cargo;
use crate::game::component;
use crate::game::play::body::Physique;
use crate::game::value_input::Input;
use crate::modded::aircraft::data::{Registry, SlotKind, Stat, Vehicle, current};
use crate::modded::aircraft::{Model, model};
use crate::physics::Dimensions;

pub use damage::{hurt, repair};
pub use engine::{FuelState, TARGET_FUEL, consume_fuel, engine_power, engine_target, fuel_consumption, fuel_low, set_engine_target, spin, utilization};
pub use interpolated::Interpolated;
pub use seats::{Rider, Turn, boarded, can_board, capacity, change_seat, clear_input, dismount_location, forget_seats, left, passenger_in, pilot, posture, receive_input, reconcile, rider_position, seat_of, turn_rider, validate_input};
pub use shapes::{additional_shapes, reach_box, shapes};
pub use tick::{above_bubble_column, speed, tick};

const HEALTH: u8 = 11;
const SEATS: u8 = 12;
const INPUT: [u8; 3] = [13, 14, 15];
const BOOST: u8 = 16;
const DYE: u8 = 17;
const ENGINE: u8 = 18;
const UTILIZATION: u8 = 19;
const LOW_ON_FUEL: u8 = 20;
/// Lava hurts aircraft once in so many ticks.
pub const LAVA_PERIOD: i32 = 10;
const STEP_HEIGHT: f32 = 0.55;
const MOVEMENT_OFFSET: f32 = 0.500_001;
const TURRET_STEPS: f32 = 5.0;
const ENGINE_STEPS: f32 = 20.0;
const DYED_COLOR: &str = "minecraft:dyed_color";
const CUSTOM_NAME: &str = "minecraft:custom_name";

/// Who flies the aircraft, as far as its own tick needs to know; `Game` looks before each tick.
#[derive(Clone, Copy, Default)]
pub struct Crew {
    pub creative: bool,
    pub food: i32,
    pub pilot_head: f32,
    pub gunner: Option<[f32; 2]>,
}

/// A weapon in its slot. It is made anew when the stack in the slot changes, so what is left of its ammunition goes too.
#[derive(Clone, Default)]
pub struct Loaded {
    pub ammo: i32,
    pub ammo_stack: Option<ItemStack>,
}

pub struct AircraftState {
    pub model: Model,
    pub cargo: Box<Cargo>,
    pub crew: Crew,
    pub fuel: Vec<i32>,
    pub fuel_state: FuelState,
    pub power: Interpolated,
    pub turret: [Interpolated; 2],
    pub turret_weapon: Loaded,
    /// The weapon in each weapon slot, one per mount, with the stack it was made for.
    pub weapons: Vec<(usize, ItemStack, Vec<Loaded>)>,
    /// The item each slot was last told to the clients to hold.
    pub told: Vec<Option<u32>>,
    pub destroyed: bool,
    pub drowning: i32,
    /// `yRotO`.
    pub old_yaw: f32,
    riders: Vec<Rider>,
    seats: Compound,
    reconcile: bool,
    seated_capacity: Option<usize>,
    input: Option<(u128, i64)>,
    marks: [[f64; 3]; 2],
    glide_y: f64,
    fire_cooldown: i32,
}

pub fn is_aircraft(kind: usize) -> bool {
    model(kind).is_some()
}

pub fn create(id: i32, kind: usize) -> Option<Entity> {
    let model = model(kind)?;
    let vehicle = current().vehicle(kind);
    let state = AircraftState {
        model,
        cargo: Box::new(Cargo::new(vehicle.slots.len())),
        crew: Crew::default(),
        fuel: vec![0; vehicle.slots_of(&SlotKind::Boiler).count()],
        fuel_state: FuelState::Never,
        power: Interpolated::new(ENGINE_STEPS),
        turret: [Interpolated::new(TURRET_STEPS); 2],
        turret_weapon: Loaded::default(),
        weapons: Vec::new(),
        told: vec![None; vehicle.slots.len()],
        destroyed: false,
        drowning: 0,
        old_yaw: 0.0,
        riders: Vec::new(),
        seats: Compound::new(),
        reconcile: false,
        seated_capacity: None,
        input: None,
        marks: [[0.0; 3]; 2],
        glide_y: 0.0,
        fire_cooldown: 0,
    };
    Some(Entity::new(id, kind, Behavior::Aircraft(Box::new(state)), SynchedData::of_type(kind)?))
}

pub fn state(entity: &Entity) -> Option<&AircraftState> {
    match &entity.behavior {
        Behavior::Aircraft(aircraft) => Some(aircraft),
        _ => None,
    }
}

pub fn state_mut(entity: &mut Entity) -> Option<&mut AircraftState> {
    match &mut entity.behavior {
        Behavior::Aircraft(aircraft) => Some(aircraft),
        _ => None,
    }
}

fn own(entity: &Entity) -> &AircraftState {
    state(entity).expect("only aircraft do this")
}

fn own_mut(entity: &mut Entity) -> &mut AircraftState {
    state_mut(entity).expect("only aircraft do this")
}

/// What the data packs say of this aircraft.
pub fn vehicle(entity: &Entity) -> Arc<Vehicle> {
    current().vehicle(entity.kind)
}

/// An aircraft's stats with its upgrades, `VehicleProperties`.
pub struct Properties {
    registry: Arc<Registry>,
    vehicle: Arc<Vehicle>,
    upgrades: Vec<ItemStack>,
}

impl Properties {
    pub fn of(entity: &Entity) -> Properties {
        let registry = current();
        let vehicle = registry.vehicle(entity.kind);
        let items = &own(entity).cargo.items;
        let upgrades = vehicle.slots_of(&SlotKind::Upgrade).filter_map(|slot| items.get(slot).cloned().flatten()).collect();
        Properties { registry, vehicle, upgrades }
    }

    fn total(&self, stat: Stat) -> f32 {
        self.registry.total(self.upgrades.iter(), stat)
    }

    pub fn get(&self, stat: Stat) -> f32 {
        self.vehicle.base(stat) * self.total(stat)
    }

    /// For stats that upgrades add to instead of multiplying.
    pub fn additive(&self, stat: Stat) -> f32 {
        self.vehicle.base(stat) + self.total(stat) - 1.0
    }
}

fn float(data: &SynchedData, slot: u8) -> f32 {
    match data.get(slot) {
        EntityValue::Float(value) => *value,
        _ => 0.0,
    }
}

pub fn health(data: &SynchedData) -> f32 {
    float(data, HEALTH)
}

pub fn set_health(data: &mut SynchedData, health: f32) {
    data.set(HEALTH, EntityValue::Float(health));
}

pub fn boost_left(data: &SynchedData) -> i32 {
    data.int(BOOST)
}

pub fn set_boost(data: &mut SynchedData, ticks: i32) {
    data.set(BOOST, EntityValue::Int(ticks));
}

fn dye(data: &SynchedData) -> i32 {
    data.int(DYE)
}

/// The seats as the wire has them: a compound of its own serializer.
pub fn seats_value(kind: usize, seats: &Compound) -> EntityValue {
    let serializer = entity_data_layout(kind).get(usize::from(SEATS)).map_or(0, |slot| slot.serializer);
    compound_value(serializer, seats)
}

/// `ByteBufCodecs.COMPOUND_TAG`.
pub fn compound_value(serializer: u8, compound: &Compound) -> EntityValue {
    let mut bytes = Vec::new();
    calcite_nbt::write_any(Some(&Tag::Compound(compound.clone()).into_java_order()), &mut bytes);
    EntityValue::Raw(i32::from(serializer), bytes)
}

pub fn load(entity: &mut Entity, input: &mut Input) {
    set_health(&mut entity.data, input.float_or("VehicleHealth", 1.0));
    let seats = input.tag.compound("SeatAssignments").cloned().unwrap_or_default();
    entity.data.set(SEATS, seats_value(entity.kind, &seats));
    let color = input.int_or("Color", dye(&entity.data));
    entity.data.set(DYE, EntityValue::Int(color));
    let aircraft = own_mut(entity);
    aircraft.seats = seats;
    aircraft.reconcile = true;
    aircraft.cargo.items = vec![None; aircraft.cargo.items.len()];
    for (slot, stack) in input.tag.list("Inventory").into_iter().flatten().filter_map(ItemStack::decode_slotted) {
        if let Some(place) = aircraft.cargo.items.get_mut(usize::from(slot)) {
            *place = Some(stack);
        }
    }
    for (index, fuel) in aircraft.fuel.iter_mut().enumerate() {
        *fuel = input.int_or(&format!("Fuel{index}"), 0);
    }
}

pub fn save(entity: &Entity, put: &mut impl FnMut(&str, Tag)) {
    let aircraft = own(entity);
    put("VehicleHealth", Tag::Float(health(&entity.data)));
    put("SeatAssignments", Tag::Compound(aircraft.seats.clone()));
    put("Color", Tag::Int(dye(&entity.data)));
    let stacks = aircraft.cargo.items.iter().enumerate().filter_map(|(slot, stack)| Some((slot, stack.as_ref().filter(|stack| !stack.is_empty())?)));
    put("Inventory", Tag::List(stacks.map(|(slot, stack)| ItemStack::encode_slotted(slot as u8, stack)).collect()));
    for (index, fuel) in aircraft.fuel.iter().enumerate() {
        put(&format!("Fuel{index}"), Tag::Int(*fuel));
    }
}

/// `fromItemStack`: the name, colour and contents a placed aircraft takes from its item.
pub fn apply_stack(entity: &mut Entity, stack: &ItemStack) {
    if stack.component(CUSTOM_NAME).is_some() {
        entity.name_from_stack(stack);
    }
    if let Some(Value::Int(color)) = stack.component(DYED_COLOR) {
        entity.data.set(DYE, EntityValue::Int(*color));
    }
    let Some(contents) = stack.container_items(ContainerKind::Container).filter(|contents| !contents.is_empty()) else {
        return;
    };
    let mut contents = contents.into_iter();
    for slot in &mut own_mut(entity).cargo.items {
        *slot = contents.next().filter(|stack| !stack.is_empty());
    }
}

/// `addItemComponents`: the item an aircraft leaves, with its name, its colour and what is left in it.
fn as_item(entity: &Entity) -> Option<ItemStack> {
    let mut stack = item(entity)?;
    if let Some(name) = &entity.custom_name {
        stack.set_component(CUSTOM_NAME, Value::Nbt(component::encode(name)));
    }
    let color = dye(&entity.data);
    if color >= 0 {
        stack.set_component(DYED_COLOR, Value::Int(color));
    }
    let items = own(entity).cargo.items.iter().map(|held| held.clone().unwrap_or_else(ItemStack::empty)).collect();
    stack.set_container_items(ContainerKind::Container, items).ok();
    Some(stack)
}

/// `getPickResult`.
pub fn item(entity: &Entity) -> Option<ItemStack> {
    crate::modded::aircraft::item_of(entity.kind).map(|item| ItemStack::new(item, 1, calcite_items::Patch::default()))
}

pub fn physique(entity: &Entity) -> Physique {
    entity.physique(0.0, MOVEMENT_OFFSET).stepping(STEP_HEIGHT).resetting_falls()
}

/// Whether the server flies this aircraft: no player is in seat 0.
pub fn flown_by_server(entity: &Entity) -> bool {
    pilot(entity).is_none_or(|pilot| !pilot.player)
}

fn width_across(size: Dimensions) -> f32 {
    size.width * std::f32::consts::SQRT_2
}

/// After the pilot's own client moved the aircraft there. `absSnapTo` leaves no turn behind for the riders.
pub fn steered(entity: &mut Entity) {
    entity.body.reset_fall();
    own_mut(entity).old_yaw = entity.body.rotation[0];
}

/// `chill`: the pilot left, so the aircraft forgets the height it glided from.
pub fn chill(entity: &mut Entity) {
    own_mut(entity).glide_y = 0.0;
}
