//! BCLib's `AnvilMenuMixin`: in an anvil, a hammer beside an item works one of its anvil recipes, and two buttons go
//! through those that fit.

use std::sync::LazyLock;

use calcite_data::library_recipes::AnvilRecipe;
use calcite_data::{RecipeData, entry_id, recipes};
use calcite_items::{EquipmentSlot, ItemStack, item_tag};
use calcite_random::RandomSource;

use super::super::super::{CREATIVE, PlayListener};
use super::super::super::wear::Wear;
use super::super::{Acting, present};
use super::anvil::ANVIL_USED;
use crate::world::cooking::crafted;
use crate::world::modded::betterend::is_leveled_anvil;

const HAMMERS: &str = "wunder:tools/hammers";
const WEAR_CHANCE: f64 = 0.1;
const PREVIOUS: i32 = 0;
const NEXT: i32 = 1;

static LIBRARY: LazyLock<bool> = LazyLock::new(|| entry_id("minecraft:recipe_type", "bclib:smithing").is_some());

/// Whether BCLib is there, which gives every anvil menu two more numbers.
pub(super) fn has_library() -> bool {
    *LIBRARY
}

#[derive(Default)]
pub struct Hammering {
    pub level: i32,
    pub recipes: Vec<u16>,
    pub current: Option<u16>,
}

fn recipe(data: &RecipeData, id: u16) -> Option<&AnvilRecipe> {
    data.mods.anvil.iter().find(|recipe| recipe.recipe == id)
}

/// `AnvilRecipeInput`: which of the two is the hammer, and which the other.
fn parts([first, second]: [Option<&ItemStack>; 2], tools: &str) -> (Option<usize>, usize) {
    let hammers = item_tag(tools);
    let is_hammer = |stack: Option<&ItemStack>| stack.is_some_and(|stack| hammers.as_ref().is_some_and(|hammers| hammers.contains(&stack.item)));
    if is_hammer(first) {
        (Some(0), 1)
    } else {
        (is_hammer(second).then_some(1), 0)
    }
}

fn fitting(data: &RecipeData, inputs: [Option<&ItemStack>; 2], level: i32) -> Vec<u16> {
    let (Some(hammer), ingredient) = parts(inputs, HAMMERS) else {
        return Vec::new();
    };
    let (Some(hammer), Some(ingredient)) = (inputs[hammer], inputs[ingredient]) else {
        return Vec::new();
    };
    let allowed = |recipe: &AnvilRecipe| recipe.allowed_tools.as_deref().and_then(item_tag).is_some_and(|tools| tools.contains(&hammer.item));
    let mut found: Vec<u16> = data
        .mods
        .anvil
        .iter()
        .filter(|recipe| recipe.input.test(ingredient.item) && ingredient.count >= recipe.input_count && allowed(recipe) && level >= recipe.anvil_level)
        .map(|recipe| recipe.recipe)
        .collect();
    found.sort_by_key(|&id| data.ranks.get(usize::from(id)));
    found
}

impl PlayListener {
    /// `createResult`: whether a recipe took the place of what an anvil does.
    pub(super) fn hammering_changed(&mut self, acting: &mut Acting) -> bool {
        if !has_library() {
            return false;
        }
        let data = recipes();
        let found = fitting(&data, [self.input(0), self.input(1)], self.menus.active().contents.station.hammering.level);
        let state = &mut self.state().hammering;
        state.current = state.current.filter(|current| found.contains(current)).or(found.first().copied());
        state.recipes = found;
        if state.current.is_none() {
            return false;
        }
        self.show_hammered(&data, acting);
        true
    }

    fn show_hammered(&mut self, data: &RecipeData, acting: &mut Acting) {
        let current = self.state().hammering.current;
        if let Some(recipe) = current.and_then(|id| recipe(data, id)) {
            self.set_product(Some(crafted(&recipe.result)));
            self.broadcast_open_menu(acting);
        }
    }

    /// `clickMenuButton`.
    pub(super) fn choose_hammered(&mut self, button: i32, acting: &mut Acting) -> bool {
        if !has_library() || ![PREVIOUS, NEXT].contains(&button) {
            return false;
        }
        let state = &mut self.state().hammering;
        let count = state.recipes.len();
        if count >= 2 {
            // `indexOf` is -1 for a recipe that is no longer among them.
            let at = state.recipes.iter().position(|&id| Some(id) == state.current).map_or(0, |index| index + 1);
            let next = if button == NEXT { at % count } else { (at + count - 2 + usize::from(at == 0)) % count };
            state.current = Some(state.recipes[next]);
            self.show_hammered(&recipes(), acting);
        }
        true
    }

    /// `checkHammerDurability`: `None` when no recipe is being worked.
    pub(super) fn hammer_lasts(&self) -> Option<bool> {
        let data = recipes();
        let recipe = recipe(&data, self.menus.active().contents.station.hammering.current?)?;
        Some(self.game_mode == CREATIVE || self.hammer_of(recipe).is_none_or(|hammer| hammer.damage_value() + recipe.damage < hammer.max_damage_or_zero()))
    }

    fn hammer_of(&self, recipe: &AnvilRecipe) -> Option<&ItemStack> {
        let (hammer, _) = parts([self.input(0), self.input(1)], recipe.allowed_tools.as_deref().unwrap_or_default());
        self.input(hammer?)
    }

    /// `onTake`: whether it was a recipe's result that was taken.
    pub(super) fn take_hammered(&mut self, acting: &mut Acting) -> bool {
        let Some(lasts) = self.hammer_lasts() else {
            return false;
        };
        let Some((pos, _)) = self.station() else {
            return false;
        };
        let data = recipes();
        let current = self.state().hammering.current;
        let Some(recipe) = current.and_then(|id| recipe(&data, id)) else {
            return false;
        };
        let (hammer, ingredient) = parts([self.input(0), self.input(1)], recipe.allowed_tools.as_deref().unwrap_or_default());
        let creative = self.game_mode == CREATIVE;
        let craft = &mut self.menus.active_mut().contents.craft;
        if let Some(stack) = &mut craft[ingredient] {
            stack.count -= recipe.input_count;
        }
        craft[ingredient] = present(craft[ingredient].take());
        if !creative
            && lasts
            && let Some(slot) = hammer
            && let Some(mut stack) = craft[slot].clone()
        {
            let mut wear = Wear { shared: &*acting.shared, commands: acting.commands, scores: &mut *acting.scores };
            self.hurt_and_break(&mut stack, recipe.damage, EquipmentSlot::OffHand, &mut wear);
            self.menus.active_mut().contents.craft[slot] = present(Some(stack));
        }
        self.broadcast_open_menu(acting);
        self.station_changed(acting);
        let state = acting.world_level().block(pos);
        if is_leveled_anvil(state.block()) {
            if !creative && self.random().next_double() < WEAR_CHANCE {
                self.wear_leveled_anvil(pos, state, acting);
            } else {
                self.station_event(pos, ANVIL_USED, acting);
            }
        }
        true
    }
}
