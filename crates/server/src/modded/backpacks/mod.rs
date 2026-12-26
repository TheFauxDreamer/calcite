//! Simple Backpacks 5.2.1, for a modpack build that has it: which items are backpacks, what they hold, and what the
//! config switches off. The menu is in `game/play/menu/backpack.rs`, deaths in `game/play/death_loot.rs`.
//!
//! The recipes are simpler than the mod's: 8 leather around a chest, then around each smaller backpack, with vanilla's
//! transmute recipe keeping what the backpack holds. The iron frames are still items, as the clients' jar has them,
//! but nothing makes or uses them.

pub mod config;
pub mod loot;

use std::sync::LazyLock;

use calcite_data::{ContainerKind, registry};
use calcite_items::{ItemStack, item_tag};

use config::config;

const PACK: &str = "simplebackpacks";
const ITEMS: &str = "minecraft:item";
const RECIPES: &str = "minecraft:recipe";
const ADVANCEMENTS: &str = "minecraft:advancement";
const SHULKER_BOXES: &str = "minecraft:shulker_boxes";
const BUNDLES: &str = "minecraft:bundles";
const REFUSED: &str = "simplebackpacks:cannot_go_in_backpack";
const BUNDLE_CONTENTS: &str = "minecraft:bundle_contents";
/// `BackpackTier`: each backpack with its rows, smallest first.
const TIERS: [(&str, usize); 3] = [("simplebackpacks:backpack_small", 1), ("simplebackpacks:backpack_medium", 3), ("simplebackpacks:backpack_big", 6)];

static BACKPACKS: LazyLock<Option<[u32; 3]>> = LazyLock::new(|| {
    let items = registry(ITEMS)?;
    let mut ids = [0; 3];
    for (id, (name, _)) in ids.iter_mut().zip(TIERS) {
        *id = u32::try_from(items.id_of(name)?).ok()?;
    }
    Some(ids)
});

/// Whether this build has Simple Backpacks.
pub fn present() -> bool {
    BACKPACKS.is_some()
}

/// The rows a backpack has, or `None` for any other item.
pub fn rows(item: u32) -> Option<usize> {
    let tier = (*BACKPACKS)?.iter().position(|&backpack| backpack == item)?;
    Some(TIERS[tier].1)
}

pub fn is_backpack(stack: &ItemStack) -> bool {
    rows(stack.item).is_some()
}

fn tagged(stack: &ItemStack, tag: &str) -> bool {
    item_tag(tag).is_some_and(|items| items.contains(&stack.item))
}

/// `BackpackRules.canStore`.
pub fn can_store(stack: &ItemStack) -> bool {
    if stack.is_empty() {
        return true;
    }
    let rules = &config().rules;
    if is_backpack(stack) {
        return rules.allow_nested_backpacks;
    }
    if tagged(stack, SHULKER_BOXES) {
        return rules.allow_shulker_boxes;
    }
    if tagged(stack, BUNDLES) {
        return rules.allow_bundles;
    }
    if tagged(stack, REFUSED) {
        return false;
    }
    let holds_items = || stack.container_items(ContainerKind::Container).is_some_and(|items| items.iter().any(|item| !item.is_empty()));
    let storage = !stack.can_fit_inside_containers() || stack.component(BUNDLE_CONTENTS).is_some() || holds_items();
    !storage || rules.allow_storage_items
}

/// The mod's `simplebackpacks:config` load condition: whether the config leaves out this file of the mod's own pack.
/// A recipe's advancement goes with it, since 26.4.1 refuses an advancement whose recipe is missing.
pub fn switched_off(registry: &str, id: &str, pack: &str) -> bool {
    if pack != PACK || !present() || ![RECIPES, ADVANCEMENTS].contains(&registry) {
        return false;
    }
    let recipes = &config().recipes;
    let name = id.rsplit(['/', ':']).next().unwrap_or(id);
    match name {
        "backpack_small" => !recipes.backpack_small,
        "backpack_medium" => !recipes.backpack_medium,
        "backpack_big" => !recipes.backpack_big,
        "backpack_small_dye" | "backpack_medium_dye" | "backpack_big_dye" | "dye_backpack" => !recipes.dyeing,
        _ => false,
    }
}
