//! `playerWillDestroy`: what goes with a block a player breaks.

use calcite_data::{BetterEndBlock, BlockState};

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::destroy_event::DESTROY_BLOCK;
use super::super::super::drops::center;
use super::super::super::interaction::{Breaker, is_true, value};
use super::{above, below, one};

const TOP: &str = "top";
const ACTIVE: &str = "active";

/// Whether the block's own code breaks it: a wet Menger sponge takes itself away before the game does, without the
/// sound and the game event of another block.
pub fn will_destroy(level: &mut Level, class: BetterEndBlock, pos: Pos, state: BlockState, breaker: &Breaker) -> bool {
    match class {
        BetterEndBlock::BaseChair if breaker.prevents_drops && is_true(state, TOP) && level.block(below(pos)).block() == state.block() => {
            level.set_block(below(pos), BlockState::AIR, UPDATE_ALL);
        }
        BetterEndBlock::RespawnObeliskBlock if breaker.prevents_drops => {
            let height = match value(state, "shape") {
                Some("middle") => 1,
                Some("top") => 2,
                _ => return false,
            };
            level.set_block([pos[0], pos[1] - height, pos[2]], BlockState::AIR, UPDATE_ALL);
        }
        BetterEndBlock::SilkMothNestBlock => {
            if !is_true(state, ACTIVE) && breaker.prevents_drops {
                level.set_block(below(pos), BlockState::AIR, UPDATE_ALL);
            }
            let over = level.block(above(pos));
            if over.block() == state.block() && !is_true(over, ACTIVE) {
                level.set_block(above(pos), BlockState::AIR, UPDATE_ALL);
            }
        }
        BetterEndBlock::MengerSpongeWetBlock => {
            level.set_block(pos, BlockState::AIR, UPDATE_ALL);
            level.level_event(DESTROY_BLOCK, pos, i32::from(state.id()));
            if breaker.block_drops && !breaker.prevents_drops {
                level.loose_item(center(pos), one(state.block()));
            }
            return true;
        }
        _ => {}
    }
    false
}
