mod assemble;
mod cache;
mod extending;
mod placement;
mod special;
mod table;

use calcite_data::{CraftingRule, Ingredient, recipes};
use calcite_items::ItemStack;

use assemble::transmuted;
use extending::{Extending, extending_matches};

pub use assemble::{assemble, remaining, remaining_for, with_original};
pub use cache::{clear_recipe_cache, find_cached};
pub use placement::{Family, Placement, placement_info, recipe_class, recipe_input_class};

const DYE: &str = "minecraft:dye";
const MAX_DAMAGE: &str = "minecraft:max_damage";
const DAMAGE: &str = "minecraft:damage";

pub trait MapScales {
    fn map_scale(&mut self, id: i32) -> Option<i8>;
}

pub struct NoMaps;

impl MapScales for NoMaps {
    fn map_scale(&mut self, _id: i32) -> Option<i8> {
        None
    }
}

pub struct Grid<'a> {
    pub items: Vec<Option<&'a ItemStack>>,
    pub width: usize,
    pub height: usize,
    pub left: usize,
    pub top: usize,
}

impl Grid<'_> {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn stacks(&self) -> impl Iterator<Item = &ItemStack> {
        self.items.iter().flatten().copied()
    }

    fn ingredient_count(&self) -> usize {
        self.stacks().count()
    }
}

pub fn grid(slots: &[Option<ItemStack>], width: usize, height: usize) -> Grid<'_> {
    let occupied = |x: usize, y: usize| slots[x + y * width].as_ref().is_some_and(|stack| !stack.is_empty());
    let columns: Vec<usize> = (0..width).filter(|&x| (0..height).any(|y| occupied(x, y))).collect();
    let rows: Vec<usize> = (0..height).filter(|&y| (0..width).any(|x| occupied(x, y))).collect();
    let (Some(&left), Some(&right), Some(&top), Some(&bottom)) = (columns.first(), columns.last(), rows.first(), rows.last())
    else {
        return Grid {
            items: Vec::new(),
            width: 0,
            height: 0,
            left: 0,
            top: 0,
        };
    };
    let mut items = Vec::new();
    for y in top..=bottom {
        for x in left..=right {
            items.push(slots[x + y * width].as_ref().filter(|stack| !stack.is_empty()));
        }
    }
    Grid {
        items,
        width: right - left + 1,
        height: bottom - top + 1,
        left,
        top,
    }
}

fn test(ingredient: &[u32], stack: &ItemStack) -> bool {
    ingredient.contains(&stack.item)
}

pub fn find(grid: &Grid, maps: &mut dyn MapScales) -> Option<u16> {
    if grid.is_empty() {
        return None;
    }
    let data = recipes();
    let ids = 0..data.rules.len() as u16;
    if data.ranks.is_empty() {
        return ids.into_iter().find(|&id| matches(data.rule(id), grid, maps));
    }
    let mut best: Option<u16> = None;
    for id in ids {
        if best.is_none_or(|best| data.ranks[usize::from(id)] < data.ranks[usize::from(best)]) && matches(data.rule(id), grid, maps) {
            best = Some(id);
        }
    }
    best
}

fn matches(rule: &CraftingRule, grid: &Grid, maps: &mut dyn MapScales) -> bool {
    match rule {
        CraftingRule::Shaped {
            width, height, slots, ..
        } => {
            slots.iter().flatten().count() == grid.ingredient_count()
                && grid.width == *width
                && grid.height == *height
                && (shaped(slots, *width, grid, true) || shaped(slots, *width, grid, false))
        }
        CraftingRule::Shapeless { ingredients, .. } => {
            if ingredients.len() != grid.ingredient_count() {
                return false;
            }
            if grid.items.len() == 1 && ingredients.len() == 1 {
                return grid.items[0].is_some_and(|stack| test(&ingredients[0], stack));
            }
            let stacks: Vec<&ItemStack> = grid.stacks().collect();
            assignable(ingredients, &stacks)
        }
        CraftingRule::Transmute { .. } => transmute_matches(rule, grid),
        CraftingRule::Repair => repair_pair(grid).is_some(),
        CraftingRule::FireworkRocket { shell, fuel, star, .. } => special::rocket_matches(shell, fuel, star, grid),
        CraftingRule::FireworkStar {
            shapes,
            trail,
            twinkle,
            fuel,
            dye,
            ..
        } => {
            let star = special::StarIngredients {
                shapes,
                trail,
                twinkle,
                fuel,
                dye,
            };
            special::star_matches(&star, grid)
        }
        CraftingRule::FireworkStarFade { target, dye, .. } => special::fade_matches(target, dye, grid),
        CraftingRule::BookCloning {
            source,
            material,
            generations,
            ..
        } => special::book_matches(source, material, *generations, grid),
        CraftingRule::ShieldDecoration { banner, target, .. } => special::shield_matches(banner, target, grid),
        CraftingRule::BannerDuplicate { banner, .. } => special::banner_matches(banner, grid),
        CraftingRule::Imbue { source, material, .. } => table::imbue_matches(source, material, grid),
        CraftingRule::DecoratedPot { sides, .. } => table::pot_matches(sides, grid),
        CraftingRule::Dye { target, dye, .. } => {
            if grid.ingredient_count() < 2 {
                return false;
            }
            let mut has_target = false;
            let mut has_dyes = false;
            for stack in grid.stacks() {
                if test(target, stack) {
                    if has_target {
                        return false;
                    }
                    has_target = true;
                } else if test(dye, stack) && stack.component(DYE).is_some() {
                    has_dyes = true;
                } else {
                    return false;
                }
            }
            has_dyes && has_target
        }
        CraftingRule::MapExtending { map, material, item, count, patch } => {
            extending_matches(&Extending { map, material, item: *item, count: *count, patch }, grid, maps)
        }
        CraftingRule::None => false,
    }
}

fn repair_pair<'a>(grid: &Grid<'a>) -> Option<(&'a ItemStack, &'a ItemStack)> {
    let mut stacks = grid.items.iter().flatten();
    let (first, second) = (*stacks.next()?, *stacks.next()?);
    if stacks.next().is_some() {
        return None;
    }
    let damageable = |stack: &ItemStack| {
        stack.count == 1 && stack.component(MAX_DAMAGE).is_some() && stack.component(DAMAGE).is_some()
    };
    (second.item == first.item && damageable(first) && damageable(second)).then_some((first, second))
}

fn shaped(slots: &[Option<Ingredient>], width: usize, grid: &Grid, flipped: bool) -> bool {
    (0..grid.height).all(|y| {
        (0..grid.width).all(|x| {
            let column = if flipped { width - x - 1 } else { x };
            match (&slots[column + y * width], grid.items[x + y * grid.width]) {
                (None, item) => item.is_none(),
                (Some(ingredient), Some(stack)) => test(ingredient, stack),
                (Some(_), None) => false,
            }
        })
    })
}

fn assignable(ingredients: &[Ingredient], stacks: &[&ItemStack]) -> bool {
    let mut owner: Vec<Option<usize>> = vec![None; stacks.len()];
    (0..ingredients.len()).all(|ingredient| {
        let mut visited = vec![false; stacks.len()];
        augment(ingredient, ingredients, stacks, &mut owner, &mut visited)
    })
}

fn augment(
    ingredient: usize,
    ingredients: &[Ingredient],
    stacks: &[&ItemStack],
    owner: &mut [Option<usize>],
    visited: &mut [bool],
) -> bool {
    for stack in 0..stacks.len() {
        if visited[stack] || !test(&ingredients[ingredient], stacks[stack]) {
            continue;
        }
        visited[stack] = true;
        let free = match owner[stack] {
            None => true,
            Some(other) => augment(other, ingredients, stacks, owner, visited),
        };
        if free {
            owner[stack] = Some(ingredient);
            return true;
        }
    }
    false
}

fn transmute_matches(rule: &CraftingRule, grid: &Grid) -> bool {
    let CraftingRule::Transmute {
        input,
        material,
        min,
        max,
        add_count,
        count,
        ..
    } = rule
    else {
        return false;
    };
    let ingredients = grid.ingredient_count() as i32;
    if ingredients < min + 1 || ingredients > max + 1 {
        return false;
    }
    let mut found = None;
    let mut materials = 0;
    for stack in grid.stacks() {
        if test(input, stack) {
            if found.is_some() {
                return false;
            }
            found = Some(stack);
        } else {
            if !test(material, stack) {
                return false;
            }
            materials += 1;
            if materials > *max {
                return false;
            }
        }
    }
    let Some(found) = found else {
        return false;
    };
    if materials < *min {
        return false;
    }
    let size = if *add_count { materials + count } else { *count };
    if size != 1 {
        return true;
    }
    transmuted(rule, found, 0).is_some_and(|result| !found.same_item_same_components(&result))
}

pub fn recipe_matches(id: u16, grid: &Grid, maps: &mut dyn MapScales) -> bool {
    matches(recipes().rule(id), grid, maps)
}

pub fn is_special(id: u16) -> bool {
    recipes().recipe(id).special
}
