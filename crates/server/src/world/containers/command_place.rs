use calcite_items::{ItemStack, item_tag};

use super::super::Level;
use super::super::blocks::Pos;
use super::super::brewing::{brewing_can_place, is_potion_input};
use super::super::block_entities::incubator_burn_time;
use super::super::cooking::furnace_can_place;
use super::super::hoppers::Kind;
use super::super::modded::betterend::smelter_can_place;

const BOOKSHELF_BOOKS: &str = "minecraft:bookshelf_books";
const JUKEBOX_PLAYABLE: &str = "minecraft:jukebox_playable";
const CRAFTER_SLOT_STATES: usize = 9;
const SHELF_MAX_STACK_SIZE: i32 = 99;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PastEnd {
    pub index: usize,
    pub length: usize,
}

impl Level {
    pub fn command_place(&mut self, pos: Pos, slot: usize, stack: ItemStack) -> Result<bool, PastEnd> {
        let kind = self.inventory_at(pos).map_or(Kind::Plain, |inventory| inventory.kind);
        let length = self.command_container_items(pos).map_or(0, <[_]>::len);
        if !self.command_can_place(pos, kind, (slot, length), &stack)? {
            return Ok(false);
        }
        if slot < length {
            self.set_command_item(pos, slot, stack);
            return Ok(true);
        }
        match kind {
            Kind::Jukebox | Kind::Pot => Ok(true),
            _ => Err(PastEnd { index: slot, length }),
        }
    }

    pub fn command_insert(&mut self, pos: Pos, mut stack: ItemStack) -> bool {
        let kind = self.inventory_at(pos).map_or(Kind::Plain, |inventory| inventory.kind);
        let length = self.command_container_items(pos).map_or(0, <[_]>::len);
        let mut changed = false;
        for slot in 0..length {
            if stack.is_empty() {
                break;
            }
            if !self.command_can_place(pos, kind, (slot, length), &stack).unwrap_or(false) {
                continue;
            }
            let Some(current) = self.container_items_mut(pos).and_then(|items| items.get_mut(slot)) else {
                break;
            };
            match current {
                Some(current) if !current.is_empty() => {
                    if current.count <= current.max_stack_size() && current.same_item_same_components(&stack) {
                        let moved = stack.count.min(stack.max_stack_size() - current.count);
                        stack.count -= moved;
                        current.count += moved;
                        changed = true;
                    }
                }
                _ => {
                    self.set_command_item(pos, slot, stack);
                    return true;
                }
            }
        }
        changed
    }

    fn command_can_place(&self, pos: Pos, kind: Kind, (slot, length): (usize, usize), stack: &ItemStack) -> Result<bool, PastEnd> {
        let items = || self.command_container_items(pos).unwrap_or_default();
        let past_end = Err(PastEnd { index: slot, length });
        let inside = slot < length;
        match kind {
            Kind::Furnace(cooking) if inside => Ok(furnace_can_place(cooking, items(), slot, stack)),
            Kind::Smelter if inside => Ok(smelter_can_place(items(), slot, stack)),
            Kind::Incubator => Ok(slot != 1 || incubator_burn_time(Some(stack)) > 0),
            Kind::Brewing if inside => Ok(brewing_can_place(items(), slot, stack)),
            Kind::Brewing if is_potion_input(stack) => past_end,
            Kind::Brewing => Ok(false),
            Kind::Crafter if inside => Ok(self.crafter(pos).is_some_and(|crafter| crafter.can_place(slot))),
            Kind::Crafter if slot == CRAFTER_SLOT_STATES && self.crafter(pos).is_some_and(|crafter| crafter.is_triggered()) => Ok(false),
            Kind::Crafter => Err(PastEnd { index: slot, length: CRAFTER_SLOT_STATES }),
            Kind::Jukebox => Ok(stack.component(JUKEBOX_PLAYABLE).is_some() && (slot != 0 || self.jukebox_record(pos).is_none())),
            Kind::Bookshelf if !item_tag(BOOKSHELF_BOOKS).is_some_and(|books| books.contains(&stack.item)) => Ok(false),
            Kind::Bookshelf if inside => Ok(is_vacant(&items()[slot])),
            Kind::Pedestal => Ok(items().iter().all(is_vacant)),
            Kind::Shelf if inside => Ok(items()[slot].as_ref().is_none_or(|current| current.is_empty() || current.count < SHELF_MAX_STACK_SIZE.min(stack.max_stack_size()))),
            Kind::Bookshelf | Kind::Shelf => past_end,
            _ => Ok(true),
        }
    }
}

fn is_vacant(slot: &Option<ItemStack>) -> bool {
    slot.as_ref().is_none_or(ItemStack::is_empty)
}
