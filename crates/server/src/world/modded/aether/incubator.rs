//! `IncubatorBlockEntity`: an egg kept warm by fuel hatches above the block.

use calcite_data::block_recipes::Incubation;
use calcite_data::{crafting_remainder, recipes};
use calcite_items::{ItemStack, Patch};

use super::super::super::Level;
use super::super::super::block_entities::{Data, Incubator, incubator_burn_time};
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::with_bool;
use super::AetherEvent;

const EGG: usize = 0;
const FUEL: usize = 1;
const LIT: &str = "lit";
const DEFAULT_TIME: i32 = 5700;
const COOL_SPEED: i32 = 2;
const CONTAINER_MAX_STACK_SIZE: i32 = 99;

/// An egg that has hatched.
#[derive(Clone, Debug)]
pub struct Incubated {
    pub pos: Pos,
    pub egg: ItemStack,
    pub entity: usize,
    pub tag: Option<calcite_nbt::Compound>,
    pub player: Option<u128>,
}

fn incubation(incubations: &[Incubation], egg: u32) -> Option<&Incubation> {
    incubations.iter().find(|recipe| recipe.input.contains(&egg))
}

fn egg_time(items: &[Option<ItemStack>]) -> i32 {
    items[EGG].as_ref().and_then(|egg| incubation(&recipes().mods.incubations, egg.item).map(|recipe| recipe.time)).unwrap_or(DEFAULT_TIME)
}

fn take_one(slot: &mut Option<ItemStack>) {
    if let Some(stack) = slot {
        stack.count -= 1;
    }
    *slot = slot.take().filter(|stack| !stack.is_empty());
}

fn burn_fuel(incubator: &mut Incubator) {
    let remainder = incubator.items[FUEL].as_ref().and_then(|fuel| crafting_remainder(fuel.item));
    match remainder {
        Some((item, amount)) => incubator.items[FUEL] = Some(ItemStack::new(item, amount, Patch::default())),
        None => take_one(&mut incubator.items[FUEL]),
    }
}

impl Level {
    fn incubator(&mut self, pos: Pos) -> Option<&mut Incubator> {
        match &mut self.block_entity_mut(pos)?.data {
            Data::Incubator(incubator) => Some(incubator),
            _ => None,
        }
    }

    pub(in crate::world) fn tick_incubator(&mut self, pos: Pos) {
        let Some(incubator) = self.incubator(pos) else {
            return;
        };
        let was_lit = incubator.lit_time > 0;
        let mut changed = false;
        let mut hatched = None;
        if was_lit {
            incubator.lit_time -= 1;
        }
        let egg = incubator.items[EGG].as_ref().map(|egg| egg.item);
        if incubator.lit_time > 0 || (incubator.items[FUEL].is_some() && egg.is_some()) {
            let data = recipes();
            let recipe = egg.and_then(|egg| incubation(&data.mods.incubations, egg));
            if incubator.lit_time <= 0 && recipe.is_some() {
                incubator.lit_time = incubator_burn_time(incubator.items[FUEL].as_ref());
                incubator.lit_duration = incubator.lit_time;
                if incubator.lit_time > 0 {
                    changed = true;
                    burn_fuel(incubator);
                }
            }
            if let Some(recipe) = recipe.filter(|_| incubator.lit_time > 0) {
                incubator.progress += 1;
                if incubator.progress == incubator.total_time {
                    incubator.progress = 0;
                    incubator.total_time = recipe.time;
                    if let Some(egg) = incubator.items[EGG].clone() {
                        hatched = Some(Incubated { pos, egg, entity: recipe.entity as usize, tag: recipe.tag.clone(), player: incubator.player });
                    }
                    take_one(&mut incubator.items[EGG]);
                    let name = &*data.recipe(recipe.recipe).name;
                    match incubator.recipes_used.iter_mut().find(|(used, _)| used == name) {
                        Some((_, count)) => *count += 1,
                        None => incubator.recipes_used.push((name.to_owned(), 1)),
                    }
                    changed = true;
                }
            } else {
                incubator.progress = 0;
            }
        } else if incubator.progress > 0 {
            incubator.progress = (incubator.progress - COOL_SPEED).clamp(0, incubator.total_time.max(0));
        }
        let is_lit = incubator.lit_time > 0;
        if let Some(hatched) = hatched {
            self.queue_aether_event(AetherEvent::Incubated(Box::new(hatched)));
        }
        if was_lit != is_lit {
            changed = true;
            let lit = with_bool(self.block(pos), LIT, is_lit);
            self.set_block(pos, lit, UPDATE_ALL);
        }
        if changed {
            self.block_entity_changed(pos);
        }
    }

    /// `IncubatorBlockEntity.setItem`; says whether the incubation starts over.
    pub(in crate::world) fn set_incubator_item(&mut self, pos: Pos, slot: usize, stack: Option<ItemStack>) -> bool {
        let Some(incubator) = self.incubator(pos) else {
            return false;
        };
        let Some(target) = incubator.items.get_mut(slot) else {
            return false;
        };
        let old = target.take();
        let same = stack.as_ref().is_some_and(|new| old.as_ref().is_some_and(|old| old.same_item_same_components(new)));
        *target = stack.map(|mut stack| {
            stack.count = stack.count.min(CONTAINER_MAX_STACK_SIZE.min(stack.max_stack_size()));
            stack
        });
        let restart = slot == EGG && !same;
        if restart {
            incubator.total_time = egg_time(&incubator.items);
            incubator.progress = 0;
        }
        restart
    }

    /// `IncubatorItemSlot.set`: the player who put the egg in is who hatches it.
    pub fn egg_placed_by(&mut self, pos: Pos, player: u128) {
        if let Some(incubator) = self.incubator(pos) {
            incubator.player = Some(player);
        }
    }
}
