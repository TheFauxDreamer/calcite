use calcite_items::{EquipmentSlot, ItemStack};

use super::entity::{Behavior, Entity};
use super::effect::Effect;
use super::slot_items::{EQUIPMENT, INVENTORY_START};
use super::{hanging, mob, vehicle};
use crate::game::Game;

const CONTENTS: i32 = 0;
const CONTAINER_STACK_LIMIT: i32 = 99;

pub enum SlotWritten {
    Written(Vec<Effect>),
    Refused,
}

pub fn set_entity_slot(entity: &mut Entity, slot: i32, stack: ItemStack) -> SlotWritten {
    match &mut entity.behavior {
        Behavior::Mob(_) => set_mob_slot(entity, slot, stack),
        Behavior::Item(item) if slot == CONTENTS => {
            item.set_stack(&mut entity.data, stack);
            SlotWritten::Written(Vec::new())
        }
        Behavior::Frame(_) if slot == CONTENTS => SlotWritten::Written(hanging::frame::set_item(entity, stack, true)),
        Behavior::Display(super::display::DisplayState::Item(_)) if slot == CONTENTS => {
            super::display::set_item(entity, stack, true);
            SlotWritten::Written(Vec::new())
        }
        Behavior::Arrow(arrow) if slot == CONTENTS => {
            arrow.set_pickup_item(&mut entity.data, &stack);
            SlotWritten::Written(Vec::new())
        }
        Behavior::Projectile(projectile) if slot == CONTENTS && projectile.throwable.fireball() => {
            projectile.set_fireball_item(&mut entity.data, entity.kind, &stack);
            SlotWritten::Written(Vec::new())
        }
        _ => set_cargo(entity, slot, stack),
    }
}

fn set_mob_slot(entity: &mut Entity, slot: i32, mut stack: ItemStack) -> SlotWritten {
    let inventory = mob::mob_mut(&mut entity.behavior).kind.slot_inventory_mut();
    if let Some((inventory, index)) = inventory.zip(usize::try_from(slot - INVENTORY_START).ok()).filter(|(inventory, index)| *index < inventory.size()) {
        limit_size(&mut stack);
        inventory.set(index, Some(stack));
        return SlotWritten::Written(Vec::new());
    }
    match mob::equine::set_steed_slot(entity, slot, stack.clone()) {
        Some(true) => return SlotWritten::Written(Vec::new()),
        Some(false) => return SlotWritten::Refused,
        None => {}
    }
    let Some(&(_, equipment)) = EQUIPMENT.iter().find(|(index, _)| *index == slot) else {
        return SlotWritten::Refused;
    };
    let free = matches!(equipment, EquipmentSlot::Head | EquipmentSlot::MainHand | EquipmentSlot::OffHand);
    if !free && !stack.is_empty() && mob::slot_for_item(entity, &stack) != equipment {
        return SlotWritten::Refused;
    }
    let mut effects = Vec::new();
    mob::set_item_slot(entity, equipment, (!stack.is_empty()).then_some(stack), &mut effects);
    SlotWritten::Written(effects)
}

fn set_cargo(entity: &mut Entity, slot: i32, mut stack: ItemStack) -> SlotWritten {
    let Some(item) = vehicle::cargo_mut(entity).and_then(|cargo| usize::try_from(slot).ok().and_then(|slot| cargo.items.get_mut(slot))) else {
        return SlotWritten::Refused;
    };
    limit_size(&mut stack);
    *item = (!stack.is_empty()).then_some(stack);
    SlotWritten::Written(Vec::new())
}

pub(super) fn limit_size(stack: &mut ItemStack) {
    let limit = CONTAINER_STACK_LIMIT.min(stack.max_stack_size());
    if !stack.is_empty() && stack.count > limit {
        stack.count = limit;
    }
}

impl Game {
    pub(in crate::game) fn set_entity_slot(&mut self, level: usize, id: i32, slot: i32, stack: ItemStack) -> SlotWritten {
        self.unpack_chest_vehicle(level, id);
        if let Some(chest) = self.shared.world.levels[level].entity_chest_mut(id).filter(|chest| chest.mount.is_none()) {
            let Some(item) = usize::try_from(slot).ok().and_then(|slot| chest.items.get_mut(slot)) else {
                return SlotWritten::Refused;
            };
            let mut stack = stack;
            limit_size(&mut stack);
            *item = (!stack.is_empty()).then_some(stack);
            return SlotWritten::Written(Vec::new());
        }
        let Some(entity) = self.entities[level].get_mut(id) else {
            return SlotWritten::Refused;
        };
        let position = entity.body.position;
        let written = set_entity_slot(entity, slot, stack);
        if let SlotWritten::Written(effects) = written {
            self.apply_entity_effects(level, id, position, effects);
            return SlotWritten::Written(Vec::new());
        }
        written
    }
}
