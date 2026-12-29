//! The Menger sponge, which takes up water farther than a vanilla one.

use std::collections::VecDeque;

use calcite_data::env_ids::WATER_EVAPORATES;
use calcite_data::{Block, BlockState, Direction};
use calcite_random::RandomSource;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL, sound_event};
use super::super::super::interaction::has_tag;
use super::state;

const WATER_PLANT: &str = "wunder:vegetation/water_plant";
const MAX_DEPTH: i32 = 6;
const MAX_COUNT: i32 = 64;
const DRY_EVENT: i32 = 2009;
const DRY_PITCH_SPREAD: f32 = 0.2;
const DRY_PITCH_SCALE: f32 = 0.7;

const WET: &str = "betterend:menger_sponge_wet";
const DRY: &str = "betterend:menger_sponge";

pub fn is_menger_sponge(block: Block) -> bool {
    matches!(block.name(), DRY | WET)
}

impl Level {
    /// `onPlace`.
    pub(in crate::world) fn better_end_sponge_placed(&mut self, state: BlockState, pos: Pos) {
        if state.block().name() == WET {
            self.wet_menger_sponge_placed(pos);
        } else {
            self.menger_sponge_placed(pos);
        }
    }

    pub(super) fn menger_sponge_placed(&mut self, pos: Pos) {
        if self.menger_sponge_absorbs(pos) {
            self.set_block(pos, state(WET), UPDATE_ALL);
        }
    }

    pub(super) fn wet_menger_sponge_placed(&mut self, pos: Pos) {
        if !self.block_flag(WATER_EVAPORATES, pos) {
            return;
        }
        self.set_block(pos, state(DRY), UPDATE_ALL);
        self.level_event(DRY_EVENT, pos, 0);
        let pitch = (1.0 + self.random.next_float() * DRY_PITCH_SPREAD) * DRY_PITCH_SCALE;
        self.play_sound(sound_event("minecraft:block.fire.extinguish"), pos, 1.0, pitch);
    }

    /// `MengerSpongeBlock.absorbWater`: nothing remembers where it has been, and the count is looked at only once all
    /// six neighbours of a block are done.
    pub(in crate::world) fn menger_sponge_absorbs(&mut self, start: Pos) -> bool {
        let mut nodes = VecDeque::from([(start, 0)]);
        let mut count = 0;
        while let Some((pos, depth)) = nodes.pop_front() {
            for direction in Direction::ALL {
                let beside = direction.relative(pos);
                if !self.soaks_up(beside) {
                    continue;
                }
                count += 1;
                if depth < MAX_DEPTH {
                    nodes.push_back((beside, depth + 1));
                }
            }
            if count > MAX_COUNT {
                break;
            }
        }
        count > 0
    }

    fn soaks_up(&mut self, pos: Pos) -> bool {
        let state = self.block(pos);
        if !state.fluid_state().kind().is_water() {
            return false;
        }
        if self.pickup_block(pos, state, false).is_some() {
            return true;
        }
        if !state.is_liquid_block() {
            if !has_tag(state, WATER_PLANT) {
                return false;
            }
            self.drop_resources(state, pos);
        }
        self.set_block(pos, BlockState::AIR, UPDATE_ALL);
        true
    }
}
