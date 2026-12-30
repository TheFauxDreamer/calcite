mod stand;

use crate::crash_report::{TICKING_BLOCK_ENTITY, crash};
use calcite_data::{BrewingRecipe, Direction, RecipeData, StackTest, recipes};
use calcite_items::{ItemStack, item_tag};

use super::block_entities::INGREDIENT_SLOT;
use super::cooking::item_id;
use super::Level;
use super::blocks::Pos;
use super::fuel::Resolvable;

const BREWING_FUEL: &str = "minecraft:brewing_fuel";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const BREWING_INPUTS: &str = "minecraft:brewing_input";
const BREWING_REAGENTS: &str = "minecraft:brewing_reagent";
const POTION_INPUTS: &str = "minecraft:brewing_potion_inputs";
const GLASS_BOTTLE: &str = "minecraft:glass_bottle";
const FUEL_SLOT: usize = 4;
const SLOTS_FOR_UP: [usize; 1] = [3];
const SLOTS_FOR_DOWN: [usize; 4] = [0, 1, 2, 3];
const SLOTS_FOR_SIDES: [usize; 4] = [0, 1, 2, 4];
const NO_USES: i32 = 0;
const NORMAL_SPEED: f32 = 1.0;

pub fn is_brewing_fuel(stack: &ItemStack) -> bool {
    stack.component(BREWING_FUEL).is_some()
}

pub fn is_reagent(stack: &ItemStack) -> bool {
    recipes().property_set(BREWING_REAGENTS).binary_search(&stack.item).is_ok()
}

pub fn is_potion_input(stack: &ItemStack) -> bool {
    recipes().property_set(BREWING_INPUTS).binary_search(&stack.item).is_ok()
        || item_tag(POTION_INPUTS).is_some_and(|items| items.contains(&stack.item))
}

pub fn brewing_slots_for_face(face: Direction) -> &'static [usize] {
    match face {
        Direction::Up => &SLOTS_FOR_UP,
        Direction::Down => &SLOTS_FOR_DOWN,
        _ => &SLOTS_FOR_SIDES,
    }
}

pub fn brewing_can_place(items: &[Option<ItemStack>], slot: usize, stack: &ItemStack) -> bool {
    match slot {
        FUEL_SLOT => is_brewing_fuel(stack),
        INGREDIENT_SLOT => is_reagent(stack),
        _ => is_potion_input(stack) && items[slot].is_none(),
    }
}

pub fn brewing_can_take_through_face(slot: usize, stack: &ItemStack) -> bool {
    slot != INGREDIENT_SLOT || stack.item == item_id(GLASS_BOTTLE)
}

pub fn has_potion_contents(stack: &ItemStack) -> bool {
    stack.component(POTION_CONTENTS).is_some()
}

fn accepts(items: &[u32], test: Option<&StackTest>, stack: &ItemStack) -> bool {
    items.contains(&stack.item) && test.is_none_or(|test| test(stack))
}

fn matches(recipe: &BrewingRecipe, input: &ItemStack, reagent: &ItemStack) -> bool {
    accepts(&recipe.input, recipe.input_test.as_ref(), input) && accepts(&recipe.reagent, recipe.reagent_test.as_ref(), reagent)
}

fn find_recipe<'a>(data: &'a RecipeData, input: &ItemStack, reagent: &ItemStack, hint: Option<&str>) -> Option<&'a BrewingRecipe> {
    let recipes = &data.brewing;
    let hint = hint.and_then(|hint| data.id_of(hint));
    let hinted = hint.and_then(|hint| recipes.iter().find(|recipe| recipe.recipe == hint));
    if let Some(recipe) = hinted.filter(|recipe| matches(recipe, input, reagent)) {
        return Some(recipe);
    }
    data.choose(recipes.iter(), |recipe| recipe.recipe, |recipe| matches(recipe, input, reagent))
}

impl Level {
    fn fuel_uses(&mut self, fuel: &ItemStack, pos: Pos) -> i32 {
        self.resolved_int(fuel, Resolvable { component: BREWING_FUEL, index: 0 }, |level| level.container_site(pos), NO_USES).unwrap_or_else(|thrown| crash(TICKING_BLOCK_ENTITY, thrown.line()))
    }

    fn fuel_speed(&mut self, fuel: &ItemStack, pos: Pos) -> f32 {
        self.resolved_float(fuel, Resolvable { component: BREWING_FUEL, index: 1 }, |level| level.container_site(pos), NORMAL_SPEED).unwrap_or_else(|thrown| crash(TICKING_BLOCK_ENTITY, thrown.line()))
    }
}
