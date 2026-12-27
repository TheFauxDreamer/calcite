//! What an aircraft's slots take, `VehicleInventoryDescription`'s slot descriptions.

use calcite_data::{ItemUseRule, SignApplicator, item_interaction};
use calcite_items::ItemStack;

use super::data::{Registry, SlotKind, Vehicle, current};
use super::{Weapon, fuel};

fn upgrade_fits(registry: &Registry, vehicle: &Vehicle, stack: &ItemStack, items: &[Option<ItemStack>]) -> bool {
    let fitted = |slot: usize| items.get(slot).and_then(Option::as_ref).is_some_and(|held| !held.is_empty() && held.item == stack.item);
    registry.upgrade(stack.item).is_some() && !vehicle.slots_of(&SlotKind::Upgrade).any(fitted)
}

/// Whether a slot takes a stack, with what the aircraft holds already: it takes each upgrade once.
pub fn may_place(kind: usize, slot: usize, stack: &ItemStack, items: &[Option<ItemStack>]) -> bool {
    let registry = current();
    let vehicle = registry.vehicle(kind);
    let Some(slot) = vehicle.slots.get(slot) else {
        return false;
    };
    match &slot.kind {
        SlotKind::Inventory => true,
        SlotKind::Boiler => fuel::burns(stack),
        SlotKind::Weapon => Weapon::of(stack).is_some(),
        SlotKind::Upgrade => upgrade_fits(&registry, &vehicle, stack, items),
        SlotKind::Booster => item_interaction(stack.item).use_rule == ItemUseRule::Rocket,
        SlotKind::Banner => item_interaction(stack.item).banner,
        SlotKind::Dye => item_interaction(stack.item).sign_applicator == SignApplicator::Dye,
        SlotKind::Ingredient { ingredient, .. } => ingredient.takes(stack),
    }
}

/// Whether hoppers empty a slot, and whether a player may take from it while it holds nothing: only the cargo.
pub fn may_take(kind: usize, slot: usize) -> bool {
    current().vehicle(kind).slots.get(slot).is_some_and(|slot| slot.kind == SlotKind::Inventory)
}

/// How many items a slot holds, if it says.
pub fn limit(kind: usize, slot: usize) -> Option<i32> {
    match &current().vehicle(kind).slots.get(slot)?.kind {
        SlotKind::Upgrade => Some(1),
        SlotKind::Ingredient { limit, .. } => Some(*limit),
        kind => kind.typed_limit(),
    }
}
