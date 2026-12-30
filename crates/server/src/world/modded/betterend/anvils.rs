//! `LeveledAnvilBlock`: anvils that wear in two steps, and what each kind of anvil can be hammered on for.

use calcite_data::{Block, BlockState};

use super::super::super::interaction::{value, with};
use super::dropping::{DESTRUCTION, DURABILITY, MOST_DESTROYED, highest};

const LEVELS: [(&str, i32); 3] = [("betterend:thallasium_anvil", 2), ("betterend:terminite_anvil", 3), ("betterend:aeternium_anvil", 5)];
const VANILLA_ANVILS: [&str; 3] = ["minecraft:anvil", "minecraft:chipped_anvil", "minecraft:damaged_anvil"];
const VANILLA_LEVEL: i32 = 1;

fn level(block: Block) -> Option<i32> {
    LEVELS.iter().find(|(name, _)| *name == block.name()).map(|(_, level)| *level)
}

pub fn is_leveled_anvil(block: Block) -> bool {
    level(block).is_some()
}

/// `getAnvilCraftingLevel`.
pub fn anvil_level(block: Block) -> i32 {
    level(block).unwrap_or(if VANILLA_ANVILS.contains(&block.name()) { VANILLA_LEVEL } else { 0 })
}

fn number(state: BlockState, name: &str) -> i32 {
    value(state, name).and_then(|value| value.parse().ok()).unwrap_or(0)
}

/// `damageAnvilUse`: `None` once it breaks.
pub fn worn_by_use(state: BlockState) -> Option<BlockState> {
    let durability = number(state, DURABILITY);
    if durability < highest(state, DURABILITY) {
        return Some(with(state, DURABILITY, &(durability + 1).to_string()));
    }
    worn_by_fall(state).map(|state| with(state, DURABILITY, "0"))
}

/// `damageAnvilFall`.
pub fn worn_by_fall(state: BlockState) -> Option<BlockState> {
    let destruction = number(state, DESTRUCTION);
    (destruction < MOST_DESTROYED).then(|| with(state, DESTRUCTION, &(destruction + 1).to_string()))
}
