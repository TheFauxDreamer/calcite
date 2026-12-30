//! `setPlacedBy`: the rest of a tall block, and the sizes of a stalactite.

use calcite_data::{BetterEndBlock, BlockState, PlacedByRule};
use calcite_random::RandomSource;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::{is_true, value, with, with_bool};
use super::{WITHOUT_UPDATE, above, below, is};

const ROTATION: &str = "rotation";
const ROTATIONS: i32 = 4;
const TOP: &str = "top";
const SHAPE: &str = "shape";
const SIZE: &str = "size";
const IS_FLOOR: &str = "is_floor";
const STALACTITE_REACH: i32 = 8;
const LARGEST: i32 = 7;

/// `instanceof StalactiteBlock`: any of them, not only the same one.
pub(super) fn is_stalactite(state: BlockState) -> bool {
    state.block().placed_by_rule() == PlacedByRule::BetterEnd(BetterEndBlock::StalactiteBlock)
}

fn sized(state: BlockState, size: i32, floor: bool) -> BlockState {
    with_bool(with(state, SIZE, &size.to_string()), IS_FLOOR, floor)
}

pub fn set_placed_by(level: &mut Level, class: BetterEndBlock, pos: Pos, state: BlockState) {
    match class {
        BetterEndBlock::BaseChair => {
            level.set_block(above(pos), with_bool(state, TOP, true), UPDATE_ALL);
        }
        BetterEndBlock::BaseDoublePlantBlock => {
            let rotation = level.random.next_int_bounded(ROTATIONS);
            let plant = with(state.block().default_state(), ROTATION, &rotation.to_string());
            level.set_block(pos, plant, WITHOUT_UPDATE);
            level.set_block(above(pos), with_bool(plant, TOP, true), WITHOUT_UPDATE);
        }
        BetterEndBlock::HydrothermalVentBlock => {
            if is_true(state, "waterlogged") && is(level.block(above(pos)), "minecraft:water") {
                level.vent_tick(pos);
            }
        }
        BetterEndBlock::RespawnObeliskBlock => {
            let obelisk = state.block().default_state();
            for (height, shape) in (0..).zip(["bottom", "middle", "top"]) {
                level.set_block([pos[0], pos[1] + height, pos[2]], with(obelisk, SHAPE, shape), UPDATE_ALL);
            }
        }
        BetterEndBlock::StalactiteBlock => level.size_stalactite(pos, state),
        _ => {}
    }
}

impl Level {
    /// `StalactiteBlock.setPlacedBy`: a longer stalactite is thicker at its root, and two that meet grow together.
    fn size_stalactite(&mut self, pos: Pos, state: BlockState) {
        let over = is_stalactite(self.block(above(pos)));
        let under = is_stalactite(self.block(below(pos)));
        match (over, under) {
            (true, true) => self.join_stalactites(pos, state),
            (false, true) => self.thicken_stalactite(pos, -1),
            (true, false) => self.thicken_stalactite(pos, 1),
            (false, false) => {}
        }
    }

    fn join_stalactites(&mut self, pos: Pos, state: BlockState) {
        let floor = is_true(state, IS_FLOOR);
        let second = if floor { above(pos) } else { below(pos) };
        let meeting = self.block(second);
        self.set_block(pos, sized(state, 1, floor), UPDATE_ALL);
        self.set_block(second, sized(meeting, 1, !floor), UPDATE_ALL);
        for (step, start) in [(1, if floor { 1 } else { 2 }), (-1, if floor { 2 } else { 1 })] {
            // The first block takes the placed one's state, as in the mod.
            let mut current = state;
            let mut at = [pos[0], pos[1] + step, pos[2]];
            for index in 0..STALACTITE_REACH {
                if !is_stalactite(current) {
                    break;
                }
                self.set_block(at, sized(current, LARGEST.min(start + index), step < 0), UPDATE_ALL);
                at[1] += step;
                current = self.block(at);
            }
        }
    }

    fn thicken_stalactite(&mut self, [x, y, z]: Pos, step: i32) {
        for size in 1..STALACTITE_REACH {
            let at = [x, y + step * size, z];
            let current = self.block(at);
            let held = value(current, SIZE).and_then(|size| size.parse::<i32>().ok()).unwrap_or(0);
            if !is_stalactite(current) || held >= size {
                break;
            }
            self.set_block(at, sized(current, size, step < 0), UPDATE_ALL);
        }
    }
}
