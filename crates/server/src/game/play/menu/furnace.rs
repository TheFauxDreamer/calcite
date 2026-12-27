use calcite_data::{CookingKind, recipes, registry};
use calcite_items::ItemStack;

use super::super::PlayListener;
use crate::world::interaction::Experience;
use super::layout::Kind;
use super::{Acting, Holders};
use crate::world::block_entities::Data;
use crate::world::blocks::Pos;
use crate::world::cooking::{cooking_recipe, is_fuel};

const CRAFTED: &str = "minecraft:crafted";
const EMPTY_ITEM: &str = "minecraft:air";
const RESULT_SLOT: usize = 2;
const FUEL_SLOT: usize = 1;
const INPUT_SLOT: usize = 0;
const INVENTORY_START: usize = 3;
const HOTBAR_START: usize = 30;
const SLOTS_END: usize = 39;

pub(super) fn furnace_data(holders: &Holders, pos: Pos) -> [i32; 4] {
    match holders.level.block_entity(pos).map(|entity| &entity.data) {
        Some(Data::Furnace(furnace)) => [
            furnace.lit_time_remaining,
            furnace.lit_total_time,
            furnace.cooking_timer,
            furnace.cooking_total_time,
        ],
        _ => [0; 4],
    }
}

pub(super) fn incubator_data(holders: &Holders, pos: Pos) -> [i32; 7] {
    match holders.level.block_entity(pos).map(|entity| &entity.data) {
        Some(Data::Incubator(incubator)) => incubator.data(pos),
        _ => [0; 7],
    }
}

/// `IncubatorMenu.quickMoveStack`.
pub(super) fn incubator_moves(index: usize, clicked: &ItemStack) -> (usize, usize, bool) {
    const START: usize = 2;
    const HOTBAR: usize = 29;
    const END: usize = 38;
    match index {
        0..START => (START, END, false),
        _ if recipes().property_set("aether:incubator_input").binary_search(&clicked.item).is_ok() => (0, 1, false),
        _ if is_incubator_fuel(clicked) => (1, 2, false),
        START..HOTBAR => (HOTBAR, END, false),
        _ => (START, HOTBAR, false),
    }
}

pub(super) fn is_incubator_fuel(stack: &ItemStack) -> bool {
    calcite_data::block_recipes::burn_times().incubator(stack.item).is_some()
}

fn accepts_input(cooking: CookingKind, item: u32) -> bool {
    recipes().property_set(match cooking {
        CookingKind::Blasting => "minecraft:blast_furnace_input",
        CookingKind::Smoking => "minecraft:smoker_input",
        CookingKind::Smelting | CookingKind::Campfire => "minecraft:furnace_input",
        CookingKind::Altar => "aether:altar_input",
        CookingKind::Freezer => "aether:freezer_input",
    })
    .binary_search(&item)
    .is_ok()
}

pub(super) fn furnace_moves(cooking: CookingKind, index: usize, clicked: &ItemStack) -> (usize, usize, bool) {
    match index {
        RESULT_SLOT => (INVENTORY_START, SLOTS_END, true),
        INPUT_SLOT | FUEL_SLOT => (INVENTORY_START, SLOTS_END, false),
        _ if accepts_input(cooking, clicked.item) => (INPUT_SLOT, INPUT_SLOT + 1, false),
        _ if is_fuel(cooking, clicked) => (FUEL_SLOT, FUEL_SLOT + 1, false),
        INVENTORY_START..HOTBAR_START => (HOTBAR_START, SLOTS_END, false),
        _ => (INVENTORY_START, HOTBAR_START, false),
    }
}

impl PlayListener {
    pub(super) fn furnace_quick_crafted(&mut self, original: &ItemStack, count: i32, acting: &mut Acting) {
        self.menus.active_mut().contents.remove_count += count;
        self.take_furnace_result(original, acting);
    }

    pub(super) fn take_furnace_result(&mut self, taken: &ItemStack, acting: &mut Acting) {
        let count = self.menus.active().contents.remove_count;
        let item = if taken.is_empty() {
            EMPTY_ITEM
        } else {
            registry("minecraft:item")
                .and_then(|items| items.name_of(taken.item as usize))
                .expect("crafted items are registered")
        };
        self.award_named_stat(CRAFTED, item, count, acting.commands, acting.scores);
        if let Kind::Furnace { pos, .. } = self.menus.active().kind {
            self.award_used_recipes(pos, acting);
        }
        self.menus.active_mut().contents.remove_count = 0;
    }

    fn award_used_recipes(&mut self, pos: Pos, acting: &mut Acting) {
        let Some(Data::Furnace(furnace)) = acting.world_level_mut().block_entity_mut(pos).map(|entity| &mut entity.data) else {
            return;
        };
        let ingredients = super::crafting::used_items(&furnace.items);
        let used = std::mem::take(&mut furnace.recipes_used);
        let data = recipes();
        let mut recipes = Vec::new();
        for (name, count) in used {
            let Some(recipe) = cooking_recipe(&data, &name) else {
                continue;
            };
            recipes.push(recipe.recipe);
            acting.pop_experience(Experience {
                position: self.position(),
                count,
                experience: recipe.experience,
            });
        }
        let board = &*acting.scores.board;
        let mut announcements = Vec::new();
        self.award_recipes(acting.commands, acting.shared, board, &recipes, &mut announcements);
        acting.others.extend(announcements);
        for recipe in recipes {
            let name = data.recipe(recipe).name.clone();
            self.recipe_crafted(&name, &ingredients, acting);
        }
    }
}
