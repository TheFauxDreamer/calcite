//! `EndStoneSmelterBlockEntity`: it alloys two ingredients, or blasts one, and burns only what burns long.

use std::sync::Arc;

use calcite_data::library_recipes::AlloyingRecipe;
use calcite_data::{CookingKind, CookingRecipe, Direction, RecipeData, crafting_remainder, recipes};
use calcite_items::{ItemStack, Patch, Value};
use calcite_nbt::{Compound, Tag};

use super::super::super::Level;
use super::super::super::block_entities::{Data, load_base, recipes_used, save_base};
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::cooking::{cooking_recipe, crafted, find_recipe, is_bucket, item_id, result_of, use_recipe};
use super::super::super::drops::center;
use super::super::super::fuel::burn_time_provider;
use super::super::super::interaction::{Effect, Experience, with_bool};
use crate::game::component::Component;

pub const SMELTER_SIZE: usize = 4;
const FUEL: usize = 2;
const RESULT: usize = 3;
const TOP_SLOTS: [usize; 2] = [1, 0];
const BOTTOM_SLOTS: [usize; 2] = [2, 3];
const SIDE_SLOTS: [usize; 1] = [2];
const CONTAINER_MAX_STACK_SIZE: i32 = 99;
const COOL_SPEED: i32 = 2;
const DEFAULT_TIME: i32 = 200;
/// The burn times by which the mod knows a fuel that burns long.
const LONG_BURNING: [&str; 4] =
    ["minecraft:cooking/time_blaze_rod", "minecraft:cooking/time_dried_kelp_block", "minecraft:cooking/time_coal_block", "minecraft:cooking/time_lava_bucket"];
const LIT: &str = "lit";
const WET_SPONGE: &str = "minecraft:wet_sponge";
const WATER_BUCKET: &str = "minecraft:water_bucket";

#[derive(Clone, Debug, PartialEq)]
pub struct Smelter {
    pub name: Option<Box<Component>>,
    pub items: Vec<Option<ItemStack>>,
    pub lock: Option<Value>,
    pub lit_time: i32,
    pub lit_total: i32,
    pub timer: i32,
    pub total_time: i32,
    pub recipes_used: Vec<(String, i32)>,
    last_alloy: Option<Arc<str>>,
    last_blast: Option<Arc<str>>,
}

impl Default for Smelter {
    fn default() -> Smelter {
        Smelter {
            name: None,
            items: vec![None; SMELTER_SIZE],
            lock: None,
            lit_time: 0,
            lit_total: 0,
            timer: 0,
            total_time: 0,
            recipes_used: Vec::new(),
            last_alloy: None,
            last_blast: None,
        }
    }
}

fn short(tag: &Compound, key: &str, default: i32) -> i32 {
    tag.get(key).and_then(Tag::int_value).map_or(default, |value| i32::from(value as i16))
}

impl Smelter {
    pub fn load(&self, tag: &Compound) -> Smelter {
        let mut smelter = Smelter {
            lit_time: short(tag, "BurnTime", 0),
            lit_total: short(tag, "FuelTime", 0),
            timer: short(tag, "SmeltTime", DEFAULT_TIME),
            total_time: short(tag, "SmeltTimeTotal", 0),
            recipes_used: recipes_used(tag),
            last_alloy: self.last_alloy.clone(),
            last_blast: self.last_blast.clone(),
            ..Smelter::default()
        };
        (smelter.name, smelter.lock) = load_base(tag, &mut smelter.items);
        smelter
    }

    pub fn save(&self, tag: &mut Compound) {
        for (key, value) in [("BurnTime", self.lit_time), ("FuelTime", self.lit_total), ("SmeltTime", self.timer), ("SmeltTimeTotal", self.total_time)] {
            tag.insert(key.to_owned(), Tag::Short(value as i16));
        }
        save_base(tag, (self.name.as_deref(), self.lock.as_ref()), &self.items);
        let mut used = Compound::new();
        for (recipe, count) in &self.recipes_used {
            used.insert(recipe.clone(), Tag::Int(*count));
        }
        tag.insert("RecipesUsed".to_owned(), Tag::Compound(used));
    }

    pub fn data(&self) -> [i32; 4] {
        [self.lit_time, self.lit_total, self.timer, self.total_time]
    }
}

/// `canUseAsFuel`.
pub fn is_smelter_fuel(stack: &ItemStack) -> bool {
    burn_time_provider(stack).is_some_and(|provider| LONG_BURNING.contains(&provider))
}

pub fn smelter_can_place(items: &[Option<ItemStack>], slot: usize, stack: &ItemStack) -> bool {
    match slot {
        RESULT => false,
        FUEL => is_smelter_fuel(stack) || is_bucket(stack) && !items[FUEL].as_ref().is_some_and(is_bucket),
        _ => true,
    }
}

pub fn smelter_slots_for_face(face: Direction) -> &'static [usize] {
    match face {
        Direction::Down => &BOTTOM_SLOTS,
        Direction::Up => &TOP_SLOTS,
        _ => &SIDE_SLOTS,
    }
}

pub fn smelter_can_take_through_face(slot: usize, stack: &ItemStack, face: Direction) -> bool {
    face != Direction::Down || slot != FUEL || is_bucket(stack) || stack.item == item_id(WATER_BUCKET)
}

/// `EndStoneSmelterMenu.isSmeltable`.
pub fn is_smeltable(item: u32) -> bool {
    let data = recipes();
    find_recipe(&data, CookingKind::Blasting, item, None).is_some() || data.mods.alloying.iter().any(|recipe| recipe.inputs.iter().any(|input| input.test(item)))
}

pub fn alloying_recipe<'a>(data: &'a RecipeData, name: &str) -> Option<&'a AlloyingRecipe> {
    let id = data.id_of(name)?;
    data.mods.alloying.iter().find(|recipe| recipe.recipe == id)
}

/// What a recipe the smelter used gives in experience, and its id.
pub fn used_recipe(data: &RecipeData, name: &str) -> Option<(u16, f32)> {
    alloying_recipe(data, name).map(|recipe| (recipe.recipe, recipe.experience)).or_else(|| cooking_recipe(data, name).map(|recipe| (recipe.recipe, recipe.experience)))
}

fn find_alloy<'a>(data: &'a RecipeData, items: [u32; 2], hint: Option<&str>) -> Option<&'a AlloyingRecipe> {
    hint.and_then(|hint| alloying_recipe(data, hint))
        .filter(|recipe| recipe.matches(items))
        .or_else(|| data.choose(data.mods.alloying.iter(), |recipe| recipe.recipe, |recipe| recipe.matches(items)))
}

/// `MultiRecipeInfo`.
enum Found<'a> {
    Alloy(&'a AlloyingRecipe),
    Blast(&'a CookingRecipe),
}

impl Found<'_> {
    fn id(&self) -> u16 {
        match self {
            Found::Alloy(recipe) => recipe.recipe,
            Found::Blast(recipe) => recipe.recipe,
        }
    }

    /// What alloying burns once and moves on by one, blasting does twice.
    fn speed(&self) -> i32 {
        match self {
            Found::Alloy(_) => 1,
            Found::Blast(_) => 2,
        }
    }

    fn total_time(&self) -> i32 {
        match self {
            Found::Alloy(recipe) => recipe.time,
            Found::Blast(recipe) => recipe.time / 3,
        }
    }

    fn result(&self) -> ItemStack {
        match self {
            Found::Alloy(recipe) => crafted(&recipe.result),
            Found::Blast(recipe) => result_of(recipe),
        }
    }
}

fn item_in(items: &[Option<ItemStack>], slot: usize) -> Option<u32> {
    items[slot].as_ref().filter(|stack| !stack.is_empty()).map(|stack| stack.item)
}

fn find<'a>(smelter: &mut Smelter, data: &'a RecipeData) -> Option<Found<'a>> {
    match (item_in(&smelter.items, 0), item_in(&smelter.items, 1)) {
        (Some(first), Some(second)) => {
            let recipe = find_alloy(data, [first, second], smelter.last_alloy.as_deref())?;
            smelter.last_alloy = Some(data.recipe(recipe.recipe).name.clone());
            Some(Found::Alloy(recipe))
        }
        (Some(item), None) | (None, Some(item)) => {
            let recipe = find_recipe(data, CookingKind::Blasting, item, smelter.last_blast.as_deref())?;
            smelter.last_blast = Some(data.recipe(recipe.recipe).name.clone());
            Some(Found::Blast(recipe))
        }
        (None, None) => None,
    }
}

/// `canStore`: a stack in the smelter never quite fills up.
fn can_store(items: &[Option<ItemStack>], result: &ItemStack) -> bool {
    if result.is_empty() {
        return false;
    }
    let Some(stored) = items[RESULT].as_ref().filter(|stored| !stored.is_empty()) else {
        return true;
    };
    let count = stored.count + result.count;
    stored.same_item_same_components(result) && (count < CONTAINER_MAX_STACK_SIZE && count < stored.max_stack_size() || count < result.max_stack_size())
}

fn shrink(slot: &mut Option<ItemStack>) {
    if let Some(stack) = slot {
        stack.count -= 1;
    }
    *slot = slot.take().filter(|stack| !stack.is_empty());
}

fn burn(items: &mut [Option<ItemStack>], found: &Found, result: ItemStack) {
    match items[RESULT].as_mut().filter(|stored| !stored.is_empty()) {
        Some(stored) => stored.count += result.count,
        None => items[RESULT] = Some(result),
    }
    match found {
        Found::Alloy(_) => {
            shrink(&mut items[0]);
            shrink(&mut items[1]);
        }
        Found::Blast(_) => {
            let input = usize::from(item_in(items, 0).is_none());
            if item_in(items, input) == Some(item_id(WET_SPONGE)) && items[FUEL].as_ref().is_some_and(is_bucket) {
                items[FUEL] = Some(ItemStack::new(item_id(WATER_BUCKET), 1, Patch::default()));
            }
            shrink(&mut items[input]);
        }
    }
}

/// `getSmeltTime`.
fn time_for_inputs(items: &[Option<ItemStack>]) -> i32 {
    let data = recipes();
    let (first, second) = (item_in(items, 0), item_in(items, 1));
    let alloyed = first.zip(second).and_then(|(first, second)| find_alloy(&data, [first, second], None)).map_or(0, |recipe| recipe.time);
    if alloyed != 0 {
        return alloyed;
    }
    let blasted = first.or(second).and_then(|item| find_recipe(&data, CookingKind::Blasting, item, None)).map_or(DEFAULT_TIME, |recipe| recipe.time);
    (blasted as f32 / 1.5) as i32
}

impl Level {
    fn smelter(&mut self, pos: Pos) -> Option<&mut Smelter> {
        match &mut self.block_entity_mut(pos)?.data {
            Data::Smelter(smelter) => Some(smelter),
            _ => None,
        }
    }

    /// `serverTick`.
    pub(in crate::world) fn tick_smelter(&mut self, pos: Pos) {
        let state = self.block(pos);
        let Some(smelter) = self.smelter(pos) else {
            return;
        };
        let was_lit = smelter.lit_time > 0;
        let mut changed = false;
        if was_lit {
            smelter.lit_time -= 1;
        }
        let fuel = smelter.items[FUEL].clone().filter(|fuel| !fuel.is_empty());
        let has_fuel = fuel.as_ref().is_some_and(is_smelter_fuel);
        let has_input = item_in(&smelter.items, 0).or(item_in(&smelter.items, 1)).is_some();
        if was_lit || has_fuel && has_input {
            let data = recipes();
            let found = find(smelter, &data).map(|found| (found.result(), found)).filter(|(result, _)| can_store(&smelter.items, result));
            let mut lit_time = smelter.lit_time;
            if lit_time <= 0
                && let Some((_, found)) = &found
            {
                lit_time = fuel.map_or(0, |fuel| self.burn_duration(CookingKind::Blasting, &fuel, pos)) * found.speed();
                let Some(smelter) = self.smelter(pos) else {
                    return;
                };
                smelter.lit_time = lit_time;
                smelter.lit_total = lit_time;
                if lit_time > 0 {
                    changed = true;
                    if has_fuel {
                        let remainder = item_in(&smelter.items, FUEL).and_then(crafting_remainder);
                        shrink(&mut smelter.items[FUEL]);
                        if smelter.items[FUEL].is_none() {
                            smelter.items[FUEL] = remainder.map(|(item, count)| ItemStack::new(item, count, Patch::default()));
                        }
                    }
                }
            }
            let Some(smelter) = self.smelter(pos) else {
                return;
            };
            match found {
                Some((result, found)) if lit_time > 0 => {
                    smelter.timer += found.speed();
                    if smelter.timer >= smelter.total_time {
                        smelter.timer = 0;
                        smelter.total_time = found.total_time();
                        burn(&mut smelter.items, &found, result);
                        use_recipe(&mut smelter.recipes_used, &data, found.id());
                        changed = true;
                    }
                }
                _ => smelter.timer = 0,
            }
        } else if smelter.timer > 0 {
            smelter.timer = (smelter.timer - COOL_SPEED).clamp(0, smelter.total_time.max(0));
        }
        let lit = self.smelter(pos).is_some_and(|smelter| smelter.lit_time > 0);
        if was_lit != lit {
            self.set_block(pos, with_bool(state, LIT, lit), UPDATE_ALL);
        }
        if changed || was_lit != lit {
            self.block_entity_changed(pos);
        }
    }

    /// `setItem`: another ingredient starts over. True when the smelter says it changed.
    pub(in crate::world) fn set_smelter_item(&mut self, pos: Pos, slot: usize, stack: Option<ItemStack>) -> bool {
        let Some(smelter) = self.smelter(pos) else {
            return false;
        };
        let Some(target) = smelter.items.get_mut(slot) else {
            return false;
        };
        let same = stack.as_ref().zip(target.as_ref()).is_some_and(|(new, old)| new.same_item_same_components(old));
        *target = stack;
        let restart = slot < FUEL && !same;
        if restart {
            smelter.total_time = time_for_inputs(&smelter.items);
            smelter.timer = 0;
        }
        restart
    }

    /// `preRemoveSideEffects`.
    pub(in crate::world) fn pop_smelter_experience(&mut self, pos: Pos) {
        let Some(smelter) = self.smelter(pos) else {
            return;
        };
        let used = smelter.recipes_used.clone();
        let data = recipes();
        for (name, count) in used {
            if let Some((_, experience)) = used_recipe(&data, &name) {
                self.queue_effect(Effect::Experience(Experience { position: center(pos), count, experience }));
            }
        }
    }
}
