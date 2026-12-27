use calcite_items::{EquipmentSlot, ItemStack};

use super::super::PlayListener;
use super::{UseContext, UseResult};
use crate::game::sounds::PLAYERS;

impl PlayListener {
    pub(in crate::game::play) fn item_use(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, context: &mut UseContext) -> UseResult {
        if stack.consumable().is_some() {
            return self.start_consuming(stack, slot, context);
        }
        let held = stack.clone();
        if let Some(equippable) = held.equippable().filter(|equippable| equippable.swappable) {
            return self.swap_with_equipment_slot(stack, &equippable, context);
        }
        if stack.blocks_attacks() {
            self.start_using_item(slot, stack);
            return UseResult::CONSUME;
        }
        let Some(kinetic) = held.kinetic_weapon() else {
            return UseResult::Pass;
        };
        self.start_using_item(slot, stack);
        if let Some(sound) = kinetic.sound {
            self.sound_for_others(sound, PLAYERS, 1.0, 1.0, context);
        }
        UseResult::CONSUME
    }
}
