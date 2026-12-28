//! What a click does to the blocks that need nothing of the player but what they hold. Pedestals, flower pots,
//! obelisks and umbrella tree clusters are in `game/play/better_end.rs`.

use calcite_data::{BetterEndBlock, Block, BlockState};
use calcite_items::ItemStack;
use calcite_random::RandomSource;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL, item_named};
use super::super::super::drops::center;
use super::super::super::interaction::{BlockUse, Effect, Hand, Outcome, facing, is_true, value, with};
use super::{stack, tools};

const FULLNESS: &str = "fullness";
const FULL: &str = "3";
const EMPTY: &str = "0";
const ACTIVE: &str = "active";
const FIBER: &str = "betterend:silk_fiber";
const MATRIX: &str = "betterend:silk_moth_matrix";
const MATRIX_CHANCE: i32 = 4;
const BONE_MEAL: &str = "minecraft:bone_meal";

pub fn use_item_on(level: &mut Level, class: BetterEndBlock, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    match class {
        BetterEndBlock::PallidiumBlock => {
            let Some(next) = thicker_pallidium(state.block()).filter(|_| holds(hand, BONE_MEAL)) else {
                return BlockUse::TryEmptyHand;
            };
            level.set_block(pos, next.default_state(), UPDATE_ALL);
            level.drain_events(effects);
            BlockUse::Used(Outcome { consumes_held: true, ..Outcome::default() })
        }
        BetterEndBlock::SilkMothHiveBlock | BetterEndBlock::SilkMothNestBlock => shear_hive(level, class, state, pos, hand, effects),
        _ => BlockUse::PlayerSide,
    }
}

/// `useWithoutItem`: no terrain of the mod has a path set, a cluster does nothing, and chairs and the smelter open in
/// `game/play`.
pub fn use_without_item(_class: BetterEndBlock) -> BlockUse {
    BlockUse::Pass
}

fn holds(hand: &Hand, item: &str) -> bool {
    hand.held.is_some_and(|stack| stack.item == item_named(item))
}

/// `PallidiumBlock.nextLevel`.
fn thicker_pallidium(block: Block) -> Option<Block> {
    let next = match block.name() {
        "betterend:pallidium_tiny" => "betterend:pallidium_thin",
        "betterend:pallidium_thin" => "betterend:pallidium_heavy",
        "betterend:pallidium_heavy" => "betterend:pallidium_full",
        _ => return None,
    };
    Block::from_name(next)
}

fn shear_hive(level: &mut Level, class: BetterEndBlock, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    let nest = class == BetterEndBlock::SilkMothNestBlock;
    let Some(shears) = hand.held.filter(|stack| hand.main && tools::is_shear(stack)) else {
        return BlockUse::Pass;
    };
    if value(state, FULLNESS) != Some(FULL) || nest && !is_true(state, ACTIVE) {
        return BlockUse::Pass;
    }
    level.set_block(pos, with(state, FULLNESS, EMPTY), UPDATE_ALL);
    let front = facing(state).map_or(pos, |facing| facing.relative(pos));
    let spot = center(front);
    if nest {
        let fibers = level.between(1, 4);
        level.loose_item(spot, stack(FIBER, fibers));
        let matrices = level.between(1, 3);
        level.loose_item(spot, stack(MATRIX, matrices));
    } else {
        let fibers = level.between(8, 16);
        level.loose_item(spot, stack(FIBER, fibers));
        if level.random.next_int_bounded(MATRIX_CHANCE) == 0 {
            level.loose_item(spot, stack(MATRIX, 1));
        }
    }
    level.drain_events(effects);
    BlockUse::Used(Outcome { reshapes: (!hand.creative).then(|| worn(shears)), ..Outcome::default() })
}

/// `setDamageValue(getDamageValue() + 1)`: neither Unbreaking nor the last use of the shears counts.
fn worn(shears: &ItemStack) -> ItemStack {
    let mut worn = shears.clone();
    worn.set_damage_value(shears.damage_value() + 1);
    worn
}
