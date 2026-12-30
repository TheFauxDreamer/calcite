use calcite_data::{CookingKind, CookingRecipe, RecipeData, crafting_remainder, recipes};
use calcite_items::{ItemStack, Patch, item_tag};

use super::{is_aether_machine, cooking_kind, cooking_recipe, find_recipe, is_bucket, item_id, result_of, total_cook_time};
use crate::world::block_entities::{Data, Furnace};
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::drops::center;
use crate::world::interaction::{Effect, Experience, with_bool};
use crate::world::Level;

const INPUT: usize = 0;
const FUEL: usize = 1;
const RESULT: usize = 2;
const CONTAINER_MAX_STACK_SIZE: i32 = 99;
const BURN_COOL_SPEED: i32 = 2;
const DEFAULT_COOKING_TIME: i32 = 200;
const SAVE_NBT_IN_RECIPE: &str = "aether:save_nbt_in_recipe";
const LIT: &str = "lit";
const WET_SPONGE: &str = "minecraft:wet_sponge";
const WATER_BUCKET: &str = "minecraft:water_bucket";

struct Step {
    changed: bool,
    was_lit: bool,
    is_lit: bool,
    spill: Option<ItemStack>,
}

fn present(stack: Option<ItemStack>) -> Option<ItemStack> {
    stack.filter(|stack| !stack.is_empty())
}

fn can_burn(items: &[Option<ItemStack>], result: &ItemStack) -> bool {
    let Some(existing) = &items[RESULT] else {
        return true;
    };
    if !existing.same_item_same_components(result) {
        return false;
    }
    existing.count + result.count <= CONTAINER_MAX_STACK_SIZE.min(result.max_stack_size())
}

fn consume_fuel(items: &mut [Option<ItemStack>]) -> Option<ItemStack> {
    let fuel = items[FUEL].as_mut()?;
    let remainder = crafting_remainder(fuel.item).map(|(item, amount)| ItemStack::new(item, amount, Patch::default()));
    fuel.count -= 1;
    let used_up = fuel.count <= 0;
    let spill = match remainder {
        Some(remainder) if used_up => {
            items[FUEL] = Some(remainder);
            None
        }
        remainder => remainder,
    };
    items[FUEL] = present(items[FUEL].take());
    spill
}

fn burn(items: &mut [Option<ItemStack>], result: &ItemStack) {
    match items[RESULT].as_mut() {
        Some(existing) => existing.count += result.count,
        None => items[RESULT] = Some(result.clone()),
    }
    let sponge = items[INPUT].as_ref().is_some_and(|input| input.item == item_id(WET_SPONGE));
    if sponge && items[FUEL].as_ref().is_some_and(is_bucket) {
        items[FUEL] = Some(ItemStack::new(item_id(WATER_BUCKET), 1, Patch::default()));
    }
    if let Some(input) = items[INPUT].as_mut() {
        input.count -= 1;
    }
    items[INPUT] = present(items[INPUT].take());
}

/// `AbstractAetherFurnaceBlockEntity.burn`: an item enchanted into itself, or tagged to, keeps its components, and a
/// repaired one loses its damage. An ingredient's container is left in its slot.
fn burn_in_aether_machine(items: &mut [Option<ItemStack>], result: &ItemStack) {
    let Some(input) = items[INPUT].clone() else {
        return;
    };
    let mut made = result.clone();
    if input.item == made.item || item_tag(SAVE_NBT_IN_RECIPE).is_some_and(|kept| kept.contains(&made.item)) {
        made = ItemStack::new(made.item, 1, input.patch.clone());
    }
    if input.item == made.item {
        made.set_damage_value(0);
    }
    let made_remainder = crafting_remainder(made.item);
    match items[RESULT].as_mut() {
        Some(existing) if existing.item == made.item => existing.count += made.count,
        Some(_) => {}
        None => items[RESULT] = Some(made),
    }
    match crafting_remainder(input.item) {
        Some((item, amount)) if made_remainder.map(|(item, _)| item) != Some(item) => items[INPUT] = Some(ItemStack::new(item, amount, Patch::default())),
        _ => {
            if let Some(input) = items[INPUT].as_mut() {
                input.count -= 1;
            }
            items[INPUT] = present(items[INPUT].take());
        }
    }
}

pub(in crate::world) fn use_recipe(recipes_used: &mut Vec<(String, i32)>, data: &RecipeData, recipe: u16) {
    let name = &*data.recipe(recipe).name;
    match recipes_used.iter_mut().find(|(used, _)| used == name) {
        Some((_, count)) => *count += 1,
        None => recipes_used.push((name.to_owned(), 1)),
    }
}

struct Lighting {
    lit_time: i32,
    speed_multiplier: f32,
}

fn start(furnace: &mut Furnace) -> Step {
    let was_lit = furnace.lit_time_remaining > 0;
    if was_lit {
        furnace.lit_time_remaining -= 1;
    }
    Step {
        changed: false,
        was_lit,
        is_lit: was_lit && furnace.lit_time_remaining > 0,
        spill: None,
    }
}

fn cookable<'a>(furnace: &mut Furnace, kind: CookingKind, data: &'a RecipeData, step: &Step) -> Option<(&'a CookingRecipe, ItemStack)> {
    let ingredient = furnace.items[INPUT].as_ref().map(|input| input.item);
    if !step.is_lit && (furnace.items[FUEL].is_none() || ingredient.is_none()) {
        if furnace.cooking_timer > 0 {
            furnace.cooking_timer = (furnace.cooking_timer - BURN_COOL_SPEED).clamp(0, furnace.cooking_total_time.max(0));
        }
        return None;
    }
    let Some(item) = ingredient else {
        furnace.cooking_timer = 0;
        return None;
    };
    let recipe = find_recipe(data, kind, item, furnace.last_recipe.as_deref())?;
    furnace.last_recipe = Some(data.recipe(recipe.recipe).name.clone());
    let result = result_of(recipe);
    if result.is_empty() || !can_burn(&furnace.items, &result) {
        furnace.cooking_timer = 0;
        return None;
    }
    Some((recipe, result))
}

fn light(furnace: &mut Furnace, recipe: &CookingRecipe, lighting: Lighting, step: &mut Step) {
    furnace.lit_time_remaining = lighting.lit_time;
    furnace.lit_total_time = lighting.lit_time;
    furnace.speed_multiplier = lighting.speed_multiplier;
    if furnace.cooking_total_time > 0 && furnace.cooking_timer < furnace.cooking_total_time {
        let ratio = furnace.cooking_timer as f32 / furnace.cooking_total_time as f32;
        furnace.cooking_total_time = total_cook_time(recipe, furnace.speed_multiplier);
        furnace.cooking_timer = (ratio * furnace.cooking_total_time as f32).ceil() as i32;
    }
    if lighting.lit_time > 0 {
        step.spill = consume_fuel(&mut furnace.items);
        step.is_lit = true;
        step.changed = true;
    }
}

fn cook(furnace: &mut Furnace, (kind, data): (CookingKind, &RecipeData), recipe: &CookingRecipe, result: &ItemStack, step: &mut Step) {
    if !step.is_lit {
        furnace.cooking_timer = 0;
        return;
    }
    furnace.cooking_timer += 1;
    if furnace.cooking_timer >= furnace.cooking_total_time {
        furnace.cooking_timer = 0;
        furnace.cooking_total_time = total_cook_time(recipe, furnace.speed_multiplier);
        if is_aether_machine(kind) {
            burn_in_aether_machine(&mut furnace.items, result);
        } else {
            burn(&mut furnace.items, result);
        }
        use_recipe(&mut furnace.recipes_used, data, recipe.recipe);
        step.changed = true;
    }
}

fn furnace_at(level: &mut Level, pos: Pos) -> Option<(CookingKind, &mut Furnace)> {
    let entity = level.block_entity_mut(pos)?;
    let kind = cooking_kind(entity.kind)?;
    match &mut entity.data {
        Data::Furnace(furnace) => Some((kind, furnace)),
        _ => None,
    }
}

fn total_time_for_input(furnace: &mut Furnace, kind: CookingKind) -> i32 {
    let Some(item) = furnace.items[INPUT].as_ref().map(|input| input.item) else {
        return DEFAULT_COOKING_TIME;
    };
    let data = recipes();
    match find_recipe(&data, kind, item, furnace.last_recipe.as_deref()) {
        Some(recipe) => {
            furnace.last_recipe = Some(data.recipe(recipe.recipe).name.clone());
            total_cook_time(recipe, furnace.speed_multiplier)
        }
        None => DEFAULT_COOKING_TIME,
    }
}

impl Level {
    pub(in crate::world) fn tick_furnace(&mut self, pos: Pos) {
        let state = self.block(pos);
        let Some((kind, furnace)) = furnace_at(self, pos) else {
            return;
        };
        let mut step = start(furnace);
        let data = recipes();
        if let Some((recipe, result)) = cookable(furnace, kind, &data, &step) {
            if !step.is_lit {
                let fuel = furnace.items[FUEL].clone().unwrap_or_else(ItemStack::empty);
                let lit_time = self.burn_duration(kind, &fuel, pos);
                let speed_multiplier = self.speed_multiplier(&fuel, pos);
                let Some((_, furnace)) = furnace_at(self, pos) else {
                    return;
                };
                light(furnace, recipe, Lighting { lit_time, speed_multiplier }, &mut step);
            }
            let Some((_, furnace)) = furnace_at(self, pos) else {
                return;
            };
            cook(furnace, (kind, &data), recipe, &result, &mut step);
        }
        if is_aether_machine(kind)
            && let Some((_, furnace)) = furnace_at(self, pos)
            && furnace.items[INPUT].is_none()
            && furnace.items[RESULT].is_none()
        {
            furnace.remainder = None;
        }
        if let Some(spill) = step.spill {
            self.spill(pos, spill);
        }
        if step.was_lit != step.is_lit {
            self.set_block(pos, with_bool(state, LIT, step.is_lit), UPDATE_ALL);
        }
        if step.changed || step.was_lit != step.is_lit {
            self.block_entity_changed(pos);
        }
    }

    pub(in crate::world) fn pop_furnace_experience(&mut self, pos: Pos) {
        let Some(Data::Furnace(furnace)) = self.block_entity(pos).map(|entity| &entity.data) else {
            return;
        };
        let data = recipes();
        let popped: Vec<Experience> = furnace
            .recipes_used
            .iter()
            .filter_map(|(name, count)| {
                let recipe = cooking_recipe(&data, name)?;
                Some(Experience { position: center(pos), count: *count, experience: recipe.experience })
            })
            .collect();
        for experience in popped {
            self.queue_effect(Effect::Experience(experience));
        }
    }

    pub(in crate::world) fn set_furnace_item(&mut self, pos: Pos, slot: usize, stack: Option<ItemStack>) -> bool {
        let Some(entity) = self.block_entity_mut(pos) else {
            return false;
        };
        let Some(kind) = cooking_kind(entity.kind) else {
            return false;
        };
        let Data::Furnace(furnace) = &mut entity.data else {
            return false;
        };
        let Some(target) = furnace.items.get_mut(slot) else {
            return false;
        };
        let old = target.take();
        let same = stack.as_ref().is_some_and(|new| old.as_ref().is_some_and(|old| old.same_item_same_components(new)));
        *target = stack.map(|mut stack| {
            stack.count = stack.count.min(CONTAINER_MAX_STACK_SIZE.min(stack.max_stack_size()));
            stack
        });
        let restart = slot == INPUT && !same;
        if restart {
            furnace.cooking_total_time = total_time_for_input(furnace, kind);
            furnace.cooking_timer = 0;
        }
        restart
    }
}
