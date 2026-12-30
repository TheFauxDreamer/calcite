use calcite_items::{EquipmentSlot, ItemStack};

use super::{MapCarrier, PlayListener};
use crate::game::compass::{is_compass, lodestone_tick};
use crate::world::maps::is_map;
use crate::world::World;

const MAIN_SLOTS: usize = 36;

impl PlayListener {
    pub(super) fn tick_inventory(&mut self, world: &mut World, carriers: &[MapCarrier]) {
        if self.is_removed() {
            return;
        }
        if self.idle_items == self.inventory.changes() {
            return;
        }
        if !self.inventory.holds(|stack| is_map(stack) || is_compass(stack)) {
            self.idle_items = self.inventory.changes();
            return;
        }
        let selected = self.inventory.selected_slot() as usize;
        for slot in 0..MAIN_SLOTS {
            let Some(stack) = self.inventory.get(slot).filter(|stack| !stack.is_empty()).cloned() else {
                continue;
            };
            if let Some(ticked) = self.inventory_tick(&stack, slot == selected, world, carriers) {
                self.inventory.set(slot, Some(ticked));
            }
        }
        for slot in EquipmentSlot::VALUES.into_iter().filter(|slot| *slot != EquipmentSlot::MainHand) {
            let Some(stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).cloned() else {
                continue;
            };
            if let Some(ticked) = self.inventory_tick(&stack, slot == EquipmentSlot::OffHand, world, carriers) {
                self.inventory.set_item_by_slot(slot, Some(ticked));
            }
        }
    }

    fn inventory_tick(&self, stack: &ItemStack, in_hand: bool, world: &mut World, carriers: &[MapCarrier]) -> Option<ItemStack> {
        if is_map(stack) {
            self.tick_map(stack, in_hand, world, carriers);
            return None;
        }
        if is_compass(stack) {
            return lodestone_tick(stack, &world.levels[self.level]);
        }
        None
    }
}
