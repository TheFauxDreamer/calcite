use calcite_data::attribute_ids::{ARMOR, ARMOR_TOUGHNESS, ATTACK_DAMAGE};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::ageable::in_item_tag;
use crate::game::compass::{is_compass, lodestone_tick};
use crate::game::play::attributes::Attributes;
use crate::game::play::equipment::{Detected, Equipment, Worn, pairing_packet};
use crate::world::Level;

const SLOTS: usize = EquipmentSlot::VALUES.len();
const DEFAULT_DROP_CHANCE: f32 = 0.085;
pub const GUARANTEED_DROP_CHANCE: f32 = 2.0;
const PRESERVE_THRESHOLD: f32 = 1.0;
const PREVENT_ARMOR_CHANGE: &str = "minecraft:prevent_armor_change";
const ENCHANTMENTS: &str = "minecraft:enchantments";
const EQUIPMENT_KEY: &str = "equipment";
const DROP_CHANCES_KEY: &str = "drop_chances";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Upkeep {
    Unchecked,
    Nothing,
    EveryTick,
}

#[repr(C)]
pub struct MobEquipment {
    filled: u8,
    upkeep: Upkeep,
    sent: Equipment,
    drop_chances: [f32; SLOTS],
    items: [Option<ItemStack>; SLOTS],
}

fn slot_named(name: &str) -> Option<EquipmentSlot> {
    EquipmentSlot::VALUES.into_iter().find(|slot| slot.name() == name)
}

pub fn is_armor(slot: EquipmentSlot) -> bool {
    matches!(
        slot,
        EquipmentSlot::Feet | EquipmentSlot::Legs | EquipmentSlot::Chest | EquipmentSlot::Head | EquipmentSlot::Body
    )
}

pub fn count_limit(slot: EquipmentSlot) -> Option<i32> {
    match slot {
        EquipmentSlot::MainHand | EquipmentSlot::OffHand => None,
        _ => Some(1),
    }
}

fn enchantment_count(stack: &ItemStack) -> usize {
    match stack.component(ENCHANTMENTS) {
        Some(calcite_items::Value::Map(entries)) => entries.len(),
        _ => 0,
    }
}

fn needs_upkeep(stack: &ItemStack) -> bool {
    is_compass(stack) || enchantment_count(stack) > 0
}

impl Default for MobEquipment {
    fn default() -> MobEquipment {
        MobEquipment {
            filled: 0,
            upkeep: Upkeep::Unchecked,
            items: Default::default(),
            sent: Equipment::new(),
            drop_chances: [DEFAULT_DROP_CHANCE; SLOTS],
        }
    }
}

impl MobEquipment {
    pub fn is_bare(&self) -> bool {
        self.filled == 0
    }

    fn is_settled_bare(&self) -> bool {
        self.is_bare() && self.sent.is_blank()
    }

    pub fn is_settled(&self) -> bool {
        self.upkeep == Upkeep::Nothing || self.is_settled_bare()
    }

    pub fn is_idle(&self) -> bool {
        self.upkeep == Upkeep::Nothing || self.is_bare()
    }

    pub fn get(&self, slot: EquipmentSlot) -> Option<&ItemStack> {
        self.items[slot as usize].as_ref()
    }

    pub fn get_mut(&mut self, slot: EquipmentSlot) -> Option<&mut ItemStack> {
        self.upkeep = Upkeep::Unchecked;
        self.items[slot as usize].as_mut()
    }

    pub fn set(&mut self, slot: EquipmentSlot, stack: Option<ItemStack>) -> Option<ItemStack> {
        let stack = stack.filter(|stack| !stack.is_empty());
        self.mark(slot, stack.is_some());
        std::mem::replace(&mut self.items[slot as usize], stack)
    }

    fn mark(&mut self, slot: EquipmentSlot, filled: bool) {
        self.upkeep = Upkeep::Unchecked;
        let bit = 1 << slot as u8;
        self.filled = if filled { self.filled | bit } else { self.filled & !bit };
    }

    pub fn tick(&mut self, level: &Level) {
        if self.is_idle() {
            return;
        }
        for slot in EquipmentSlot::VALUES {
            if let Some(ticked) = self.get(slot).filter(|stack| is_compass(stack)).and_then(|stack| lodestone_tick(stack, level)) {
                self.items[slot as usize] = Some(ticked);
                self.mark(slot, true);
            }
        }
    }

    pub fn drop_chance(&self, slot: EquipmentSlot) -> f32 {
        self.drop_chances[slot as usize]
    }

    pub fn is_preserved(&self, slot: EquipmentSlot) -> bool {
        self.drop_chance(slot) > PRESERVE_THRESHOLD
    }

    pub fn set_drop_chance(&mut self, slot: EquipmentSlot, chance: f32) {
        self.drop_chances[slot as usize] = chance;
    }

    pub fn set_guaranteed_drop(&mut self, slot: EquipmentSlot) {
        self.drop_chances[slot as usize] = GUARANTEED_DROP_CHANCE;
    }

    pub fn detect_changes(&mut self, entity_id: i32, attributes: &mut Attributes, has_changed: Option<HasChanged>) -> Detected {
        let compared = self.upkeep != Upkeep::Unchecked && has_changed.is_none();
        if compared || self.is_settled_bare() {
            return Detected { packets: Vec::new(), changed: Vec::new() };
        }
        let MobEquipment { items, sent, upkeep, .. } = self;
        *upkeep = match has_changed {
            Some(_) => Upkeep::Unchecked,
            None if items.iter().flatten().any(needs_upkeep) => Upkeep::EveryTick,
            None => Upkeep::Nothing,
        };
        sent.detect_changes(entity_id, &Items(items, has_changed), attributes)
    }

    pub fn pairing(&self, entity_id: i32) -> Option<Vec<u8>> {
        pairing_packet(entity_id, &Items(&self.items, None))
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        let worn: Vec<(EquipmentSlot, &ItemStack)> = EquipmentSlot::VALUES
            .into_iter()
            .filter_map(|slot| Some((slot, self.get(slot)?)))
            .collect();
        if !worn.is_empty() {
            put(EQUIPMENT_KEY, ItemStack::encode_equipment(&worn));
        }
        let mut chances = Compound::new();
        for slot in EquipmentSlot::VALUES {
            let chance = self.drop_chance(slot);
            if chance != DEFAULT_DROP_CHANCE {
                chances.insert(slot.name().to_owned(), Tag::Float(chance));
            }
        }
        if !chances.is_empty() {
            put(DROP_CHANCES_KEY, Tag::Compound(chances));
        }
    }

    pub fn load(&mut self, tag: &Compound) {
        self.items = Default::default();
        self.filled = 0;
        self.upkeep = Upkeep::Unchecked;
        for (slot, stack) in tag.get(EQUIPMENT_KEY).map(ItemStack::decode_equipment).unwrap_or_default() {
            self.set(slot, Some(stack));
        }
        self.drop_chances = [DEFAULT_DROP_CHANCE; SLOTS];
        if let Some(chances) = tag.compound(DROP_CHANCES_KEY) {
            for (name, value) in chances.iter() {
                if let (Some(slot), Some(chance)) = (slot_named(name), value.float_value().filter(|chance| *chance >= 0.0)) {
                    self.drop_chances[slot as usize] = chance;
                }
            }
        }
    }

    pub fn can_replace(&self, attributes: &Attributes, new: &ItemStack, slot: EquipmentSlot, preferred: Option<&str>) -> bool {
        let Some(current) = self.get(slot) else {
            return true;
        };
        if is_armor(slot) {
            if current.has_enchantment_effect(PREVENT_ARMOR_CHANGE) {
                return false;
            }
            let defense = |stack: &ItemStack| approximate(attributes, stack, ARMOR, slot);
            let toughness = |stack: &ItemStack| approximate(attributes, stack, ARMOR_TOUGHNESS, slot);
            if defense(new) != defense(current) {
                return defense(new) > defense(current);
            }
            if toughness(new) != toughness(current) {
                return toughness(new) > toughness(current);
            }
            return can_replace_equal(new, current);
        }
        if slot != EquipmentSlot::MainHand {
            return false;
        }
        if let Some(tag) = preferred {
            match (in_item_tag(current.item, tag), in_item_tag(new.item, tag)) {
                (true, false) => return false,
                (false, true) => return true,
                _ => {}
            }
        }
        let damage = |stack: &ItemStack| approximate(attributes, stack, ATTACK_DAMAGE, slot);
        if damage(new) != damage(current) {
            return damage(new) > damage(current);
        }
        can_replace_equal(new, current)
    }

    pub fn drop_roll(&self, slot: EquipmentSlot, random: &mut impl RandomSource) -> bool {
        (random.next_float() - 0.1).max(0.0) < self.drop_chance(slot)
    }
}

pub type HasChanged = fn(Option<&ItemStack>, Option<&ItemStack>) -> bool;

struct Items<'a>(&'a [Option<ItemStack>; SLOTS], Option<HasChanged>);

impl Worn for Items<'_> {
    fn item_by_slot(&self, slot: EquipmentSlot) -> Option<&ItemStack> {
        self.0[slot as usize].as_ref()
    }

    fn has_changed(&self, previous: Option<&ItemStack>, current: Option<&ItemStack>) -> bool {
        match self.1 {
            Some(has_changed) => has_changed(previous, current),
            None => previous != current,
        }
    }
}

fn approximate(attributes: &Attributes, stack: &ItemStack, attribute: usize, slot: EquipmentSlot) -> f64 {
    let base = if attributes.has_attribute(attribute) { attributes.base(attribute) } else { 0.0 };
    stack.attribute_with(attribute, base, slot)
}

pub fn can_replace_equal(new: &ItemStack, current: &ItemStack) -> bool {
    let (new_count, current_count) = (enchantment_count(new), enchantment_count(current));
    if new_count != current_count {
        return new_count > current_count;
    }
    let (new_damage, current_damage) = (new.damage_value(), current.damage_value());
    if new_damage != current_damage {
        return new_damage < current_damage;
    }
    new.has_custom_name() && !current.has_custom_name()
}
