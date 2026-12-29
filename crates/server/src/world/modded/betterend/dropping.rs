//! What the blocks that override `getDrops` drop. What lies on a pedestal is not among it: the item falls out as the
//! block goes, as everything in a container does, and by then the stack `getDrops` listed is empty.

use calcite_data::{BetterEndBlock, BlockState};
use calcite_items::ItemStack;
use calcite_nbt::{Compound, Tag};

use super::super::super::Level;
use super::super::super::block_entities::EntityLoot;
use super::super::super::block_entities::components::{id, read};
use super::super::super::interaction::{value, with};
use super::{one, tools};

/// What a flower pot gives its drops, beside what loot tables read.
pub const POTTED_DROP: &str = "betterend:potted";
const ANVIL_DATA: &str = "bclib:anvil_entity_data";
pub(super) const DESTRUCTION: &str = "destruction";
pub(super) const DURABILITY: &str = "durability";
pub(super) const MOST_DESTROYED: i32 = 2;

impl Level {
    /// None for a block that drops what its loot table says.
    pub(in crate::world) fn better_end_drops(&self, class: BetterEndBlock, state: BlockState, tool: &ItemStack, entity: Option<&EntityLoot>) -> Option<Vec<ItemStack>> {
        match class {
            BetterEndBlock::BaseFurnaceBlock | BetterEndBlock::EndStoneSmelter => Some(vec![one(state.block())]),
            BetterEndBlock::FlowerPotBlock => {
                let mut drops = vec![one(state.block())];
                let potted = entity.and_then(|entity| entity.dynamic.iter().find(|(name, _)| *name == POTTED_DROP));
                drops.extend(potted.into_iter().flat_map(|(_, stacks)| stacks.iter().cloned()));
                Some(drops)
            }
            BetterEndBlock::EternalPedestal => Some(Vec::new()),
            BetterEndBlock::LeveledAnvilBlock => Some(if tools::is_correct(state, tool) { vec![worn_anvil(state)] } else { Vec::new() }),
            _ => None,
        }
    }
}

/// `LeveledAnvilBlock.getDrops`: the anvil, with how worn it is.
fn worn_anvil(state: BlockState) -> ItemStack {
    let number = |name: &str| value(state, name).and_then(|value| value.parse().ok()).unwrap_or(0);
    let mut data = Compound::new();
    data.insert(DESTRUCTION.to_owned(), Tag::Int(number(DESTRUCTION)));
    data.insert(DURABILITY.to_owned(), Tag::Int(number(DURABILITY)));
    let mut stack = one(state.block());
    if let Some(data) = read(ANVIL_DATA, &Tag::Compound(data)) {
        stack.set_component(ANVIL_DATA, data);
    }
    stack
}

/// `BaseAnvilItem.getPlacementState`: an anvil from an item is as worn as the one that dropped it. An old item only has
/// one number, for both.
pub fn anvil_from_item(state: BlockState, stack: &ItemStack) -> BlockState {
    let Some(Tag::Compound(data)) = stack.component(ANVIL_DATA).map(|data| calcite_items::encode_component(id(ANVIL_DATA), data)) else {
        return state;
    };
    let number = |name: &str| data.get(name).and_then(Tag::int_value);
    let most = highest(state, DURABILITY);
    let (destruction, durability) = match number(DURABILITY) {
        Some(durability) => (number(DESTRUCTION).unwrap_or(0).clamp(0, MOST_DESTROYED), durability.clamp(0, most)),
        None => {
            let wear = number(DESTRUCTION).unwrap_or(0);
            let destruction = (wear / most).clamp(0, MOST_DESTROYED);
            (destruction, (wear - destruction * most).clamp(0, most))
        }
    };
    with(with(state, DESTRUCTION, &destruction.to_string()), DURABILITY, &durability.to_string())
}

/// The last value of a number property.
pub(super) fn highest(state: BlockState, name: &str) -> i32 {
    state.block().property(name).and_then(|property| property.values().last().and_then(|value| value.parse().ok())).unwrap_or(1)
}
