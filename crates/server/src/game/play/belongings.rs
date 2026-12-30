use std::cell::Cell;

use calcite_items::{ConsumeEffect, EquipmentSlot, ItemStack};

use super::PlayListener;
use crate::world::maps::map_id;

const HANDS: [EquipmentSlot; 2] = [EquipmentSlot::MainHand, EquipmentSlot::OffHand];

#[derive(Clone, Copy, Default)]
pub struct Belongings {
    seen_at: u32,
    pub maps: bool,
    pub covered: bool,
    pub teleport_reach: Option<f32>,
}

pub type BelongingsMemo = Cell<Belongings>;

fn teleport_reach(stack: &ItemStack) -> Option<f32> {
    let consumable = stack.consumable();
    let eaten = consumable.iter().flat_map(|consumable| consumable.consume_effects());
    let reaches = stack.death_effects().into_iter().flatten().chain(eaten).filter_map(|effect| match effect {
        ConsumeEffect::TeleportRandomly { diameter, .. } => Some(diameter),
        _ => None,
    });
    reaches.reduce(f32::max)
}

impl PlayListener {
    pub(super) fn sorted_belongings(&self) -> Belongings {
        let known = self.belongings.get();
        let inventory = &self.inventory;
        if known.seen_at == inventory.changes() {
            return known;
        }
        let worn = |slot: &EquipmentSlot| inventory.item_by_slot(*slot);
        let read = Belongings {
            seen_at: inventory.changes(),
            maps: (0..inventory.size()).filter_map(|slot| inventory.get(slot)).any(|stack| map_id(stack).is_some()),
            covered: EquipmentSlot::VALUES.iter().filter(|slot| !HANDS.contains(slot)).filter_map(worn).any(|stack| !stack.is_empty()),
            teleport_reach: HANDS.iter().filter_map(worn).filter_map(teleport_reach).reduce(f32::max),
        };
        self.belongings.set(read);
        read
    }

    pub fn random_teleport_reach(&self) -> Option<f32> {
        let reach = self.sorted_belongings().teleport_reach;
        if self.holds_fnf_illusion_totem() {
            let illusion = super::fnf_player::ILLUSION_TELEPORT_DIAMETER;
            return Some(reach.map_or(illusion, |reach| reach.max(illusion)));
        }
        reach
    }
}
