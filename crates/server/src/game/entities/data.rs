use std::cell::RefCell;
use std::sync::Arc;

use calcite_data::data_serializers;
use calcite_data::data_serializers::{BLOCK_STATE, OPTIONAL_COMPONENT};
use calcite_data::{DataDefault, entity_data_layout, registry};
use calcite_brigadier::StringReader;
use calcite_items::{ItemStack, Patch, Stored, Value, component_id, decode_component, wire_component_bytes};
use calcite_protocol::play::{self, EntityValue};

use super::item::encoded;
use crate::world::{registry_entries, registry_id};

const ANY_HOLDER: &str = "minecraft:any";
const PROFILE_COMPONENT: &str = "minecraft:profile";

pub const FLAGS: u8 = 0;
const AIR: u8 = 1;
pub const CUSTOM_NAME: u8 = 2;
pub const CUSTOM_NAME_VISIBLE: u8 = 3;
pub const SILENT: u8 = 4;
pub const NO_GRAVITY: u8 = 5;
pub const POSE: u8 = 6;
pub const TICKS_FROZEN: u8 = 7;
pub const ON_FIRE_FLAG: u8 = 0;
pub const SHIFT_KEY_FLAG: u8 = 1;
pub const SPRINTING_FLAG: u8 = 3;
pub const SWIMMING_FLAG: u8 = 4;
pub const INVISIBLE_FLAG: u8 = 5;
pub const GLOWING_FLAG: u8 = 6;
const MAX_AIR: i32 = 300;
const ITEMS: &str = "minecraft:item";
const EMPTY_STACK: &str = "empty";
pub const STANDING: i32 = 0;
pub const CROUCHING: i32 = 5;
const DYING: i32 = 7;

thread_local! {
    static DEFAULTS: RefCell<Vec<Option<Arc<Vec<EntityValue>>>>> = const { RefCell::new(Vec::new()) };
}

fn shared_defaults(kind: usize, values: &[EntityValue]) -> Arc<Vec<EntityValue>> {
    DEFAULTS.with_borrow_mut(|known| {
        if known.len() <= kind {
            known.resize(kind + 1, None);
        }
        match &known[kind] {
            Some(defaults) if defaults.len() == values.len() && defaults.iter().zip(values).all(|(first, second)| same(first, second)) => Arc::clone(defaults),
            _ => {
                let defaults = Arc::new(values.to_vec());
                known[kind] = Some(Arc::clone(&defaults));
                defaults
            }
        }
    })
}

fn is_default(value: &EntityValue, initial: &EntityValue, replaced: bool) -> bool {
    match value {
        EntityValue::Item(_) => !replaced,
        _ => same(value, initial),
    }
}

fn same(first: &EntityValue, second: &EntityValue) -> bool {
    let bits = |values: &[f32], others: &[f32]| values.iter().zip(others).all(|(value, other)| value.to_bits() == other.to_bits());
    match (first, second) {
        (EntityValue::Float(value), EntityValue::Float(other)) => value.to_bits() == other.to_bits(),
        (EntityValue::Floats3(kind, values), EntityValue::Floats3(other_kind, others)) => kind == other_kind && bits(values, others),
        (EntityValue::Floats4(kind, values), EntityValue::Floats4(other_kind, others)) => kind == other_kind && bits(values, others),
        _ => first == second,
    }
}

pub struct SynchedData {
    values: Vec<EntityValue>,
    initial: Arc<Vec<EntityValue>>,
    replaced: u64,
    dirty: u64,
    version: u32,
    pose: i32,
    flags: u8,
}

impl SynchedData {
    fn starting_at(values: Vec<EntityValue>, initial: Arc<Vec<EntityValue>>) -> SynchedData {
        let mut data = SynchedData { values, initial, replaced: 0, dirty: 0, version: 0, pose: STANDING, flags: 0 };
        data.mirror(usize::from(FLAGS));
        data.mirror(usize::from(POSE));
        data
    }

    pub fn base() -> SynchedData {
        let values = vec![
            EntityValue::Byte(0),
            EntityValue::Int(MAX_AIR),
            EntityValue::Name(None),
            EntityValue::Bool(false),
            EntityValue::Bool(false),
            EntityValue::Bool(false),
            EntityValue::Pose(STANDING),
            EntityValue::Int(0),
        ];
        let initial = Arc::new(values.clone());
        SynchedData::starting_at(values, initial)
    }

    pub fn of_type(kind: usize) -> Option<SynchedData> {
        let values: Vec<EntityValue> = entity_data_layout(kind).iter().map(|slot| default_value(slot.serializer, slot.default)).collect::<Option<_>>()?;
        assert!(values.len() <= u64::BITS as usize, "an entity's changed values fit in a u64");
        let initial = shared_defaults(kind, &values);
        Some(SynchedData::starting_at(values, initial))
    }

    fn mirror(&mut self, index: usize) {
        match self.values.get(index) {
            Some(EntityValue::Byte(flags)) if index == usize::from(FLAGS) => self.flags = *flags,
            Some(EntityValue::Pose(pose)) if index == usize::from(POSE) => self.pose = *pose,
            _ => {}
        }
    }

    fn store(&mut self, index: usize, value: EntityValue) {
        self.values[index] = value;
        self.mirror(index);
        self.version = self.version.wrapping_add(1);
    }

    pub fn define(&mut self, value: EntityValue) {
        Arc::make_mut(&mut self.initial).push(value.clone());
        self.values.push(value);
        self.version = self.version.wrapping_add(1);
    }

    pub fn redefine(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        Arc::make_mut(&mut self.initial)[index] = value.clone();
        self.store(index, value);
    }

    pub fn initial(&self, index: u8) -> &EntityValue {
        &self.initial[usize::from(index)]
    }

    pub fn get(&self, index: u8) -> &EntityValue {
        &self.values[usize::from(index)]
    }

    pub fn set(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        let colored = matches!(&value, EntityValue::Particles(particles) if particles.iter().any(|particle| particle.color.is_some()));
        if matches!(value, EntityValue::Item(_) | EntityValue::Particle(_)) || colored || !same(&self.values[index], &value) {
            self.mark_changed(index);
            self.store(index, value);
        }
    }

    /// The slots set and not yet sent.
    pub fn unsent_slots(&self) -> Vec<u8> {
        (0..self.values.len() as u8).filter(|index| self.dirty >> index & 1 != 0).collect()
    }

    /// Marks these slots as set and not yet sent, keeping their values: what a copy of an entity owes the trackers.
    pub fn mark_unsent(&mut self, slots: &[u8]) {
        for &slot in slots {
            if usize::from(slot) < self.values.len() {
                self.dirty |= 1 << slot;
            }
        }
    }

    pub fn set_unsent(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        self.replaced |= 1 << index;
        self.store(index, value);
    }

    fn mark_changed(&mut self, index: usize) {
        self.replaced |= 1 << index;
        self.dirty |= 1 << index;
    }

    pub fn replace(&mut self, index: u8, value: EntityValue) {
        let index = usize::from(index);
        self.mark_changed(index);
        self.store(index, value);
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn flag(&self, flag: u8) -> bool {
        self.flags & 1 << flag != 0
    }

    pub fn set_flag(&mut self, flag: u8, on: bool) {
        let flags = if on { self.flags | 1 << flag } else { self.flags & !(1 << flag) };
        if flags != self.flags {
            self.set(FLAGS, EntityValue::Byte(flags));
        }
    }

    pub fn float(&self, id: u8) -> f32 {
        match self.get(id) {
            EntityValue::Float(value) => *value,
            _ => 0.0,
        }
    }

    pub fn boolean(&self, index: u8) -> bool {
        matches!(self.get(index), EntityValue::Bool(true))
    }

    pub fn byte(&self, index: u8) -> u8 {
        match self.get(index) {
            EntityValue::Byte(value) => *value,
            _ => 0,
        }
    }

    pub fn int(&self, index: u8) -> i32 {
        match self.get(index) {
            EntityValue::Int(value) => *value,
            _ => 0,
        }
    }

    pub fn set_standing(&mut self) {
        self.set(POSE, EntityValue::Pose(STANDING));
    }

    pub fn set_dying(&mut self) {
        self.set(POSE, EntityValue::Pose(DYING));
    }

    pub fn pose(&self) -> i32 {
        self.pose
    }

    pub fn crouching(&self) -> bool {
        self.pose() == CROUCHING
    }

    pub fn sprinting(&self) -> bool {
        self.flag(SPRINTING_FLAG)
    }

    pub fn swimming(&self) -> bool {
        self.flag(SWIMMING_FLAG)
    }

    pub fn set_pose(&mut self, pose: i32) {
        if pose != self.pose {
            self.set(POSE, EntityValue::Pose(pose));
        }
    }

    pub fn air(&self) -> i32 {
        self.int(AIR)
    }

    pub fn set_air(&mut self, air: i32) {
        self.set(AIR, EntityValue::Int(air));
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty != 0
    }

    pub fn pack_dirty(&mut self, entity_id: i32) -> Option<Vec<u8>> {
        let mut dirty = std::mem::take(&mut self.dirty);
        if dirty == 0 {
            return None;
        }
        let mut values = Vec::with_capacity(dirty.count_ones() as usize);
        while dirty != 0 {
            let index = dirty.trailing_zeros() as usize;
            dirty &= dirty - 1;
            values.push((index as u8, &self.values[index]));
        }
        Some(play::set_entity_values(entity_id, &values))
    }

    pub fn pairing(&self, entity_id: i32) -> Option<Vec<u8>> {
        let values: Vec<(u8, &EntityValue)> = self
            .values
            .iter()
            .zip(&*self.initial)
            .enumerate()
            .filter(|&(index, (value, initial))| !is_default(value, initial, self.replaced >> index & 1 != 0))
            .map(|(index, (value, _))| (index as u8, value))
            .collect();
        (!values.is_empty()).then(|| play::set_entity_values(entity_id, &values))
    }
}

fn villager_default(text: &str) -> Option<[i32; 3]> {
    let parts: Vec<&str> = text.split(' ').collect();
    let [type_registry, kind, profession_registry, profession, level] = parts.as_slice() else {
        return None;
    };
    let id = |registry: &str, name: &str| calcite_data::registry(registry)?.id_of(name).map(|id| id as i32);
    Some([id(type_registry, kind)?, id(profession_registry, profession)?, level.parse().ok()?])
}

pub fn default_stack(name: &str) -> Option<ItemStack> {
    if name == EMPTY_STACK {
        return Some(ItemStack::new(0, 0, Patch::default()));
    }
    let item = registry(ITEMS)?.id_of(name)?;
    Some(ItemStack::new(item as u32, 1, Patch::default()))
}

fn parse_snbt(text: &str) -> Option<calcite_nbt::Tag> {
    calcite_snbt::parse::<calcite_snbt::Problem>(&mut StringReader::new(text)).ok()
}

pub fn profile_component() -> u16 {
    component_id(PROFILE_COMPONENT).expect("vanilla has the profile component")
}

pub fn empty_profile() -> Value {
    decode_component(&Stored, profile_component(), &calcite_nbt::Tag::Compound(calcite_nbt::Compound::new()))
        .into_result()
        .expect("an empty compound is a profile")
}

pub fn profile_value(profile: &Value) -> EntityValue {
    EntityValue::Raw(i32::from(data_serializers::RESOLVABLE_PROFILE), wire_component_bytes(profile_component(), profile))
}

pub fn holder_wire(serializer: u8, id: i32) -> i32 {
    if serializer == data_serializers::PAINTING_VARIANT { id + 1 } else { id }
}

fn default_value(serializer: u8, default: DataDefault) -> Option<EntityValue> {
    let wire = i32::from(serializer);
    Some(match default {
        DataDefault::Byte(value) => EntityValue::Byte(value),
        DataDefault::Int(value) => EntityValue::Int(value),
        DataDefault::Float(value) => EntityValue::Float(value),
        DataDefault::Bool(value) => EntityValue::Bool(value),
        DataDefault::Empty if serializer == OPTIONAL_COMPONENT => EntityValue::Name(None),
        DataDefault::Empty => EntityValue::Empty(wire),
        DataDefault::Id(value) if serializer == data_serializers::POSE => EntityValue::Pose(value),
        DataDefault::Id(value) if serializer == BLOCK_STATE => EntityValue::BlockState(value),
        DataDefault::Id(value) => EntityValue::Id(wire, value),
        DataDefault::Holder(registry, ANY_HOLDER) => EntityValue::Id(wire, registry_entries(registry).filter(|entries| !entries.is_empty()).map(|_| holder_wire(serializer, 0))?),
        DataDefault::Holder(registry, key) => EntityValue::Id(wire, holder_wire(serializer, registry_id(registry, key)?)),
        DataDefault::Opaque(text) if serializer == data_serializers::VILLAGER_DATA => EntityValue::Villager(wire, villager_default(text)?),
        DataDefault::Item(name) => EntityValue::Item(encoded(&default_stack(name)?)),
        DataDefault::Floats3(values) => EntityValue::Floats3(wire, values),
        DataDefault::Floats4(values) => EntityValue::Floats4(wire, values),
        DataDefault::Text(text) if serializer == data_serializers::STRING => EntityValue::Text(wire, text.to_owned()),
        DataDefault::Text(text) if serializer == data_serializers::COMPONENT => EntityValue::Component(wire, calcite_nbt::Tag::String(text.to_owned())),
        DataDefault::Component(snbt) if serializer == OPTIONAL_COMPONENT => EntityValue::Name(Some(parse_snbt(snbt)?)),
        DataDefault::Opaque(_) if serializer == data_serializers::RESOLVABLE_PROFILE => profile_value(&empty_profile()),
        // Immersive Aircraft's seats, by a serializer of its own.
        DataDefault::Opaque("{}") => super::aircraft::compound_value(serializer, &calcite_nbt::Compound::new()),
        DataDefault::Long(value) => super::wire_values::long_value(value),
        DataDefault::Text(_)
        | DataDefault::Component(_)
        | DataDefault::BlockPos(_)
        | DataDefault::Opaque(_) => return None,
    })
}
