//! What Better End's ground does as it ages: moss dying off under a cover and spreading in the light, and stone that
//! moss has grown over.

use calcite_data::BlockState;
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::terrain_survives;
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::feature::LevelReader;
use calcite_physics::SupportType;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::{value, with};
use super::super::super::sky::LightReader;
use super::{above, below, state as named_state};
use calcite_data::Direction;

const WITHER_CHANCE: i32 = 16;
const SPREAD_LIGHT: i32 = 9;
const SPREAD_TRIES: i32 = 4;
const SHAPE: &str = "shape";
const MIDDLE: &str = "middle";
const FULL_FLUID: u8 = 8;

impl Level {
    /// `BaseTerrainBlock.randomTick`.
    pub(super) fn end_terrain_tick(&mut self, state: BlockState, pos: Pos) {
        let block = state.block();
        let base = block.terrain_blocks()[0].expect("terrain has a base block");
        if !terrain_survives(state, self, pos) {
            if self.random.next_int_bounded(WITHER_CHANCE) == 0 {
                self.set_block(pos, base.default_state(), UPDATE_ALL);
            }
            return;
        }
        if !block.terrain_spreads() || LightReader::max_local_raw_brightness(self, above(pos)) < SPREAD_LIGHT {
            return;
        }
        for _ in 0..SPREAD_TRIES {
            let x = pos[0] + self.random.next_int_bounded(3) - 1;
            let y = pos[1] + self.random.next_int_bounded(5) - 3;
            let z = pos[2] + self.random.next_int_bounded(3) - 1;
            let target = [x, y, z];
            let grown = block.default_state();
            if self.block(target).block() == base && terrain_survives(grown, self, target) && !self.block(above(target)).fluid_state().kind().is_water() {
                self.set_block(target, grown, UPDATE_ALL);
            }
        }
    }

    /// `CaveMossBlock.randomTick`: moss on a ceiling, or on both sides of a thin floor.
    pub(super) fn cave_moss_tick(&mut self, state: BlockState, pos: Pos) {
        let shape = value(state, SHAPE);
        if shape == Some("bottom") {
            self.end_terrain_tick(state, pos);
            return;
        }
        if self.random.next_int_bounded(WITHER_CHANCE) != 0 {
            return;
        }
        let base = state.block().terrain_blocks()[0].expect("cave moss has a base block").default_state();
        let is_middle = |other: BlockState| other.block() == state.block() && value(other, SHAPE) == Some(MIDDLE);
        let under = self.block(below(pos));
        let bottom = is_middle(under) || under.fluid_state().amount() != FULL_FLUID && !self.face_sturdy(under, below(pos), Direction::Up, SupportType::Full);
        if shape == Some("top") {
            if !bottom {
                self.set_block(pos, base, UPDATE_ALL);
            }
            return;
        }
        let top = terrain_survives(state, self, pos) || is_middle(self.block(above(pos)));
        let turned = match (top, bottom) {
            (false, false) => base,
            (true, false) => with(state, SHAPE, "bottom"),
            (false, true) => with(state, SHAPE, "top"),
            (true, true) => return,
        };
        self.set_block(pos, turned, UPDATE_ALL);
    }

    /// `MossyObsidian.randomTick` and `MossyDragonBoneBlock.randomTick`: the moss dies, and the stone keeps its axis.
    pub(super) fn mossy_stone_tick(&mut self, state: BlockState, pos: Pos, bare: &str) {
        if self.random.next_int_bounded(WITHER_CHANCE) == 0 && !can_survive(state, self, pos) {
            let bare = named_state(bare);
            self.set_block(pos, value(state, "axis").map_or(bare, |axis| with(bare, "axis", axis)), UPDATE_ALL);
        }
    }
}
