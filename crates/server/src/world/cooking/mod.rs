mod furnace;

pub(in crate::world) use furnace::use_recipe;

use crate::crash_report::{TICKING_BLOCK_ENTITY, crash};
use calcite_data::block_recipes::burn_times;
use calcite_data::{CookingKind, CookingRecipe, CraftedStack, Direction, RecipeData, crafting_remainder, entry_id, recipes};
use calcite_items::{ItemStack, item_tag, validated_template};

use super::block_entities::{Data, type_name};
use super::Level;
use super::blocks::Pos;
use super::fuel::Resolvable;

const COOKING_FUEL: &str = "minecraft:cooking_fuel";
const ITEMS: &str = "minecraft:item";
const BUCKET: &str = "minecraft:bucket";
const FUEL_BOTTOM_TAKEABLE: &str = "minecraft:furnace_fuel_bottom_takeable";
const SLOTS_FOR_UP: [usize; 1] = [0];
const SLOTS_FOR_DOWN: [usize; 2] = [2, 1];
const SLOTS_FOR_SIDES: [usize; 1] = [1];
/// What a hopper below one of The Aether's machines reaches: the result, and what an ingredient leaves behind.
const AETHER_SLOTS_FOR_DOWN: [usize; 2] = [2, 0];
const INPUT_SLOT: usize = 0;
const FUEL_SLOT: usize = 1;
const RESULT_SLOT: usize = 2;
const NO_BURN_TIME: i32 = 0;
const NORMAL_SPEED: f32 = 1.0;

pub fn cooking_kind(block_entity: u16) -> Option<CookingKind> {
    match type_name(block_entity) {
        "minecraft:furnace" | "bclib:furnace" => Some(CookingKind::Smelting),
        "minecraft:blast_furnace" => Some(CookingKind::Blasting),
        "minecraft:smoker" => Some(CookingKind::Smoking),
        "aether:altar" => Some(CookingKind::Altar),
        "aether:freezer" => Some(CookingKind::Freezer),
        _ => None,
    }
}

pub fn item_id(name: &str) -> u32 {
    entry_id(ITEMS, name).expect("vanilla has this item")
}

pub fn is_bucket(stack: &ItemStack) -> bool {
    stack.item == item_id(BUCKET)
}

/// The Aether's machines burn what the mod's data maps list, and vanilla's furnaces what has a fuel component.
pub fn is_fuel(kind: CookingKind, stack: &ItemStack) -> bool {
    match kind {
        CookingKind::Altar => burn_times().altar(stack.item).is_some(),
        CookingKind::Freezer => burn_times().freezer(stack.item).is_some(),
        _ => stack.component(COOKING_FUEL).is_some(),
    }
}

pub fn is_aether_machine(kind: CookingKind) -> bool {
    matches!(kind, CookingKind::Altar | CookingKind::Freezer)
}

pub fn furnace_slots_for_face(kind: CookingKind, face: Direction) -> &'static [usize] {
    match face {
        Direction::Down if is_aether_machine(kind) => &AETHER_SLOTS_FOR_DOWN,
        Direction::Down => &SLOTS_FOR_DOWN,
        Direction::Up => &SLOTS_FOR_UP,
        _ => &SLOTS_FOR_SIDES,
    }
}

pub fn furnace_can_place(kind: CookingKind, items: &[Option<ItemStack>], slot: usize, stack: &ItemStack) -> bool {
    match slot {
        RESULT_SLOT => false,
        FUEL_SLOT if is_aether_machine(kind) => aether_burn_time(kind, stack) > 0,
        FUEL_SLOT => is_fuel(kind, stack) || is_bucket(stack) && !items[FUEL_SLOT].as_ref().is_some_and(is_bucket),
        _ => true,
    }
}

fn aether_burn_time(kind: CookingKind, stack: &ItemStack) -> i32 {
    let times = burn_times();
    if kind == CookingKind::Freezer { times.freezer(stack.item) } else { times.altar(stack.item) }.unwrap_or(NO_BURN_TIME)
}

pub fn furnace_can_take_through_face(slot: usize, stack: &ItemStack, face: Direction) -> bool {
    face != Direction::Down || slot != FUEL_SLOT || item_tag(FUEL_BOTTOM_TAKEABLE).is_some_and(|items| items.contains(&stack.item))
}

pub fn cooking_recipe<'a>(data: &'a RecipeData, name: &str) -> Option<&'a CookingRecipe> {
    data.id_of(name).and_then(|id| data.cooking_recipe(id))
}

pub fn matches(recipe: &CookingRecipe, item: u32) -> bool {
    recipe.input.contains(&item)
}

pub fn find_recipe<'a>(data: &'a RecipeData, kind: CookingKind, item: u32, hint: Option<&str>) -> Option<&'a CookingRecipe> {
    if let Some(hinted) = hint.and_then(|hint| cooking_recipe(data, hint)).filter(|recipe| recipe.kind == kind && matches(recipe, item)) {
        return Some(hinted);
    }
    data.choose(data.cooking.iter(), |recipe| recipe.recipe, |recipe| recipe.kind == kind && matches(recipe, item))
}

pub fn crafted(result: &CraftedStack) -> ItemStack {
    ItemStack::from_wire_patch(result.item, result.count, &result.patch).expect("recipe results are valid patches")
}

pub fn created(result: &CraftedStack) -> Option<ItemStack> {
    validated(crafted(result), result.item, result.count, &result.patch)
}

pub fn validated(stack: ItemStack, item: u32, count: i32, patch: &[u8]) -> Option<ItemStack> {
    let template = ItemStack::wire_patch(patch).expect("recipe results are valid patches");
    validated_template(stack, item, count, &template)
}

pub fn result_of(recipe: &CookingRecipe) -> ItemStack {
    created(&recipe.result).unwrap_or_else(ItemStack::empty)
}

impl Level {
    /// `AbstractAetherFurnaceBlockEntity.canTakeItemThroughFace`: from below, a hopper takes from the ingredient slot
    /// only what an ingredient left there. Until both slots are empty the machine remembers the first such item, even
    /// when it was only asked about.
    pub(in crate::world) fn aether_machine_gives(&mut self, pos: Pos, slot: usize, stack: &ItemStack, face: Direction) -> bool {
        let Some(entity) = self.block_entity_mut(pos) else {
            return false;
        };
        let kind = cooking_kind(entity.kind);
        let Data::Furnace(furnace) = &mut entity.data else {
            return false;
        };
        if furnace.remainder.is_none()
            && let Some(kind) = kind
            && furnace.items[INPUT_SLOT].as_ref().is_some_and(|input| find_recipe(&recipes(), kind, input.item, None).is_some())
        {
            furnace.remainder = crafting_remainder(stack.item).map(|(item, _)| item);
        }
        face != Direction::Down || slot != INPUT_SLOT || furnace.remainder == Some(stack.item)
    }

    pub(in crate::world) fn burn_duration(&mut self, kind: CookingKind, fuel: &ItemStack, pos: Pos) -> i32 {
        if is_aether_machine(kind) {
            return aether_burn_time(kind, fuel);
        }
        self.resolved_int(fuel, Resolvable { component: COOKING_FUEL, index: 0 }, |level| level.container_site(pos), NO_BURN_TIME).unwrap_or_else(|thrown| crash(TICKING_BLOCK_ENTITY, thrown.line()))
    }

    fn speed_multiplier(&mut self, fuel: &ItemStack, pos: Pos) -> f32 {
        self.resolved_float(fuel, Resolvable { component: COOKING_FUEL, index: 1 }, |level| level.container_site(pos), NORMAL_SPEED).unwrap_or_else(|thrown| crash(TICKING_BLOCK_ENTITY, thrown.line()))
    }
}

pub fn total_cook_time(recipe: &CookingRecipe, speed_multiplier: f32) -> i32 {
    if speed_multiplier > 0.0 {
        (recipe.time as f32 / speed_multiplier).ceil() as i32
    } else {
        recipe.time
    }
}
