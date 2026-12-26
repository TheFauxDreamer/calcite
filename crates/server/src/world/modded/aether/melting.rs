//! `MeltingBehavior`: the frosted ice and unstable obsidian that freezing leaves, which age and melt again.

use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction};
use calcite_random::RandomSource;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::{value, with};
use super::block;

const AGE: &str = "age";
const MAX_AGE: i32 = 3;
const NEIGHBOURS_TO_AGE: usize = 4;
const NEIGHBOURS_TO_MELT: usize = 2;
const MELT_ODDS: i32 = 3;
const AGE_DELAY: (i32, i32) = (20, 40);
const PLACE_DELAY: (i32, i32) = (60, 120);

static FROSTED_ICE: LazyLock<Option<Block>> = LazyLock::new(|| Block::from_name("aether:frosted_ice"));
static UNSTABLE_OBSIDIAN: LazyLock<Option<Block>> = LazyLock::new(|| Block::from_name("aether:unstable_obsidian"));

pub fn is_aether_frosted_ice(block: Block) -> bool {
    *FROSTED_ICE == Some(block)
}

pub fn is_unstable_obsidian(block: Block) -> bool {
    *UNSTABLE_OBSIDIAN == Some(block)
}

impl Level {
    /// `FrostedIceBlock.onPlace`, which The Aether's ice inherits.
    pub(in crate::world) fn aether_ice_placed(&mut self, state: BlockState, pos: Pos) {
        let delay = self.random.next_int_in_range(PLACE_DELAY.0, PLACE_DELAY.1);
        self.schedule_tick(pos, state.block(), delay);
    }

    pub(in crate::world) fn melting_block_tick(&mut self, state: BlockState, pos: Pos) {
        let block = state.block();
        let ages = self.random.next_int_bounded(MELT_ODDS) == 0 || self.fewer_like(block, pos, NEIGHBOURS_TO_AGE);
        if !ages || !self.age_melting_block(state, pos) {
            self.schedule_melting(block, pos);
            return;
        }
        for direction in Direction::ALL {
            let neighbour_pos = direction.relative(pos);
            let neighbour = self.block(neighbour_pos);
            if neighbour.block() == block && !self.age_melting_block(neighbour, neighbour_pos) {
                self.schedule_melting(block, neighbour_pos);
            }
        }
    }

    pub(in crate::world) fn melting_block_neighbor_changed(&mut self, state: BlockState, pos: Pos, source: Block) {
        if source == state.block() && self.fewer_like(state.block(), pos, NEIGHBOURS_TO_MELT) {
            self.melt_aether_block(state, pos);
        }
    }

    fn schedule_melting(&mut self, block: Block, pos: Pos) {
        let delay = self.random.next_int_in_range(AGE_DELAY.0, AGE_DELAY.1);
        self.schedule_tick(pos, block, delay);
    }

    fn fewer_like(&self, block: Block, pos: Pos, limit: usize) -> bool {
        Direction::ALL.iter().filter(|direction| self.block(direction.relative(pos)).block() == block).take(limit).count() < limit
    }

    /// Whether the block has melted.
    fn age_melting_block(&mut self, state: BlockState, pos: Pos) -> bool {
        let age: i32 = value(state, AGE).and_then(|age| age.parse().ok()).unwrap_or(0);
        if age < MAX_AGE {
            self.set_for_clients(pos, with(state, AGE, &(age + 1).to_string()));
            return false;
        }
        self.melt_aether_block(state, pos);
        true
    }

    fn melt_aether_block(&mut self, state: BlockState, pos: Pos) {
        if is_unstable_obsidian(state.block()) {
            let lava = block("minecraft:lava");
            self.set_block(pos, lava.default_state(), UPDATE_ALL);
            self.neighbor_changed_at(pos, lava, None);
        } else {
            self.melt_ice(state, pos);
        }
    }
}
