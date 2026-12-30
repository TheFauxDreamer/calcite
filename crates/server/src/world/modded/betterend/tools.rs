//! `LootUtil`: which tools the libraries' blocks answer to.

use calcite_data::BlockState;
use calcite_items::{ItemStack, Patch, Value, item_tag};

use crate::game::Tool;
use crate::modded::betterend::present;

use super::super::super::interaction::has_tag;

const ITEMS: &str = "minecraft:item";
const SHEARS: &str = "minecraft:shears";
const SHEAR_TAG: &str = "c:tools/shear";
const MINEABLE_WITH_SHEARS: &str = "wunder:mineable/shears";
const TOOL: &str = "minecraft:tool";
const HAMMERS: &str = "wunder:tools/hammers";
const MINEABLE_WITH_HAMMER: &str = "wunder:mineable/hammer";
/// What a block may be mined with, and the item tags that have such tools.
const TOOLS: [(&str, [&str; 2]); 5] = [
    ("minecraft:mineable/axe", ["minecraft:axes", "fabric:axes"]),
    ("minecraft:mineable/pickaxe", ["minecraft:pickaxes", "fabric:pickaxes"]),
    ("minecraft:mineable/hoe", ["minecraft:hoes", "fabric:hoes"]),
    ("minecraft:mineable/shovel", ["minecraft:shovels", "fabric:shovels"]),
    ("wunder:mineable/sword", ["minecraft:swords", "fabric:swords"]),
];

fn tagged(stack: &ItemStack, tag: &str) -> bool {
    !stack.is_empty() && item_tag(tag).is_some_and(|items| items.contains(&stack.item))
}

/// `isShear`.
pub fn is_shear(stack: &ItemStack) -> bool {
    !stack.is_empty() && (calcite_data::registry(ITEMS).and_then(|items| items.name_of(stack.item as usize)) == Some(SHEARS) || tagged(stack, SHEAR_TAG) || mines_with_shears(stack.item))
}

/// Vanilla's test for shears, which BCLib widens for hives, pumpkins, tripwire, sheep, mooshrooms and snow golems.
pub fn shears_like_vanilla(stack: &ItemStack) -> bool {
    if present() {
        return is_shear(stack);
    }
    !stack.is_empty() && calcite_data::registry(ITEMS).and_then(|items| items.name_of(stack.item as usize)) == Some(SHEARS)
}

/// `TagManager.isToolWithMineableTag`, which looks at the item and not at the stack.
fn mines_with_shears(item: u32) -> bool {
    let plain = ItemStack::new(item, 1, Patch::default());
    let Some(Value::List(rules)) = plain.component(TOOL).map(|tool| tool.field(0)) else {
        return false;
    };
    rules.iter().any(|rule| matches!(rule.field(2), Value::Bool(true)) && matches!(rule.field(0), Value::Named(tag) if tag == MINEABLE_WITH_SHEARS))
}

/// `isCorrectTool`.
pub fn is_correct(state: BlockState, tool: &ItemStack) -> bool {
    if Tool::of(tool).is_some_and(|tool| tool.correct_for_drops(state)) {
        return true;
    }
    if TOOLS.iter().any(|(mineable, tools)| has_tag(state, mineable) && tools.iter().any(|tag| tagged(tool, tag))) {
        return true;
    }
    if has_tag(state, MINEABLE_WITH_SHEARS) && is_shear(tool) {
        return true;
    }
    has_tag(state, MINEABLE_WITH_HAMMER) && tagged(tool, HAMMERS)
}
