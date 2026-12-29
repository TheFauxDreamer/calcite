use std::sync::LazyLock;

use calcite_data::{Block, BlockState, Direction};
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::{changes_chorus, on_end_stones};
use calcite_worldgen::feature::chorus_connected;
use calcite_worldgen::feature::survive::can_survive;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE, UPDATE_LIMIT, named};
use super::super::interaction::with_bool;
use super::super::tags::block_tag;
use super::{AGE, HORIZONTAL, number, with_number};

const DEAD_AGE: usize = 5;
/// Better End's own growth on the ground stops below this.
const TALLEST: i32 = 256;
const BRANCHING_AGE: usize = 4;
const PILLAR_CHECKS: i32 = 4;
const SUPPORTS_FLOWER: &str = "minecraft:supports_chorus_flower";
const GROW_EVENT: i32 = 1033;
const DEATH_EVENT: i32 = 1034;

static PLANT: LazyLock<Block> = LazyLock::new(|| named("minecraft:chorus_plant"));
static FLOWER: LazyLock<Block> = LazyLock::new(|| named("minecraft:chorus_flower"));

/// A plant that joins nothing but what is right above and below it.
fn stem() -> BlockState {
    ["up", "down"].into_iter().fold(PLANT.default_state(), |state, side| with_bool(state, side, true))
}

pub(in crate::world) fn is_chorus(block: Block) -> bool {
    block == *PLANT || block == *FLOWER
}

impl Level {
    pub(in crate::world) fn chorus_tick(&mut self, state: BlockState, pos: Pos) {
        if !can_survive(state, self, pos) {
            self.destroy_block(pos, true, UPDATE_LIMIT);
        }
    }

    pub(in crate::world) fn chorus_flower_random_tick(&mut self, state: BlockState, pos: Pos) {
        let above = Direction::Up.relative(pos);
        let current_age = number(state, AGE);
        if !self.block(above).is_air() || above[1] > self.max_y() || current_age >= DEAD_AGE {
            return;
        }
        let below = self.block(Direction::Down.relative(pos));
        if on_end_stones(below) && above[1] < TALLEST {
            self.place_grown_flower(state, above, current_age + 1);
            self.set_block(pos, stem(), UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE);
            return;
        }
        let (grows_up, on_support) = self.chorus_growth(pos);
        if grows_up && self.chorus_neighbors_empty(above, None) && self.block(Direction::Up.relative(above)).is_air() {
            self.set_block(pos, chorus_connected(self, pos), UPDATE_CLIENTS);
            self.place_grown_flower(state, above, current_age);
        } else if current_age < BRANCHING_AGE {
            let attempts = self.random.next_int_bounded(4) + i32::from(on_support);
            let mut branched = false;
            for _ in 0..attempts {
                let direction = HORIZONTAL[self.random.next_int_bounded(4) as usize];
                let target = direction.relative(pos);
                if self.block(target).is_air()
                    && self.block(Direction::Down.relative(target)).is_air()
                    && self.chorus_neighbors_empty(target, Some(direction.opposite()))
                {
                    self.place_grown_flower(state, target, current_age + 1);
                    branched = true;
                }
            }
            if branched {
                self.set_block(pos, chorus_connected(self, pos), UPDATE_CLIENTS);
            } else {
                self.place_dead_flower(state, pos);
            }
        } else {
            self.place_dead_flower(state, pos);
        }
    }

    fn chorus_growth(&mut self, pos: Pos) -> (bool, bool) {
        let below = self.block(Direction::Down.relative(pos));
        if block_tag(SUPPORTS_FLOWER).contains(below) {
            return (true, false);
        }
        if below.is_air() {
            return (true, false);
        }
        if below.block() != *PLANT {
            return (false, false);
        }
        let mut height = 1;
        let mut on_support = false;
        for _ in 0..PILLAR_CHECKS {
            let test = self.block([pos[0], pos[1] - (height + 1), pos[2]]);
            if test.block() != *PLANT {
                on_support = block_tag(SUPPORTS_FLOWER).contains(test);
                break;
            }
            height += 1;
        }
        let grows = height < 2 || height <= self.random.next_int_bounded(if on_support { 5 } else { 4 });
        (grows, on_support)
    }

    fn chorus_neighbors_empty(&self, pos: Pos, ignore: Option<Direction>) -> bool {
        HORIZONTAL
            .iter()
            .all(|&direction| Some(direction) == ignore || self.block(direction.relative(pos)).is_air())
    }

    fn place_grown_flower(&mut self, flower: BlockState, pos: Pos, age: usize) {
        self.set_block(pos, with_number(flower.block().default_state(), AGE, age), UPDATE_CLIENTS);
        self.level_event(GROW_EVENT, pos, 0);
    }

    fn place_dead_flower(&mut self, flower: BlockState, pos: Pos) {
        let below = self.block(Direction::Down.relative(pos));
        if changes_chorus() && below.block() != *PLANT && !on_end_stones(below) {
            return;
        }
        self.set_block(pos, with_number(flower.block().default_state(), AGE, DEAD_AGE), UPDATE_CLIENTS);
        self.level_event(DEATH_EVENT, pos, 0);
    }
}
