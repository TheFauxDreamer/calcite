//! `NeonCactusPlantBlock`'s growing, in one go when it is generated and bit by bit afterwards.

use calcite_data::{Block, BlockState, Direction};
use calcite_random::RandomSource;

use super::super::ground::{is_end_stone, known};
use super::super::maths::{HORIZONTAL, between, random_horizontal};
use super::super::shape::cactus_bottom;
use super::set;
use crate::feature::blocks::{above, below, block, property, with, with_flag};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::survive::{can_survive, facing};

const GROW_CHANCE: i32 = 8;
const LENGTH: i32 = 12;
const BEND: i32 = 2;
/// `TripleShape`, thinnest first.
const SHAPES: [&str; 3] = ["top", "middle", "bottom"];

fn tip(stem: BlockState, towards: Direction) -> BlockState {
    let tip = with(with(stem, "shape", "top"), "bottom", "empty");
    with(with_flag(tip, "waterlogged", false), "facing", towards.name())
}

pub fn place<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    let ground = level.block(below(position));
    if ground.block() != block("betterend:endstone_dust") && ground.block() != known().end_moss {
        return false;
    }
    let cactus = block("betterend:neon_cactus");
    let rounds = between(6, 12, random);
    set(level, random, position, with(cactus.default_state(), "bottom", cactus_bottom(ground)));
    let mut ends = vec![position];
    for round in 0..rounds {
        let mut at = 0;
        let mut left = ends.len();
        while at < left {
            match grow_tip(level, random, cactus, ends[at], &mut ends, round) {
                Some(end) => {
                    ends[at] = end;
                    at += 1;
                }
                None => {
                    ends.remove(at);
                    left -= 1;
                }
            }
        }
    }
    true
}

/// `growIteration`: where the tip is afterwards, `None` if it is done growing.
fn grow_tip<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    cactus: Block,
    position: [i32; 3],
    ends: &mut Vec<[i32; 3]>,
    round: i32,
) -> Option<[i32; 3]> {
    let state = level.block(position);
    if state.block() != cactus {
        return None;
    }
    let mut direction = facing(state);
    if !level.is_empty_block(direction.relative(position)) {
        return None;
    }
    if direction.is_horizontal() {
        if bend(level, state, position) > random.next_int_bounded(BEND) {
            direction = Direction::Up;
            if !level.block(above(position)).is_air() {
                return None;
            }
        }
    } else if round > 1 && level.block(below(position)).block() == cactus {
        ends.extend(grow_arm(level, random, state, position, direction));
    }
    let end = direction.relative(position);
    set(level, random, end, tip(state, direction));
    thicken(level, random, cactus, direction, position);
    Some(end)
}

fn grow_arm<L: FeatureLevel>(level: &mut L, random: &mut L::Random, state: BlockState, position: [i32; 3], direction: Direction) -> Option<[i32; 3]> {
    let side = arm_side(level, random, state, position, direction);
    let at = side.relative(position);
    if !level.is_empty_block(at) {
        return None;
    }
    set(level, random, at, tip(state, side));
    Some(at)
}

/// `randomTick`: the tip goes on, bends upwards or sends out an arm.
pub fn random_tick<L: FeatureLevel>(level: &mut L, random: &mut L::Random, state: BlockState, position: [i32; 3]) {
    if !can_survive(state, level, position) || random.next_int_bounded(GROW_CHANCE) > 0 {
        return;
    }
    let cactus = state.block();
    let mut direction = facing(state);
    if !level.is_empty_block(direction.relative(position)) {
        return;
    }
    let length = length(level, state, position);
    if !(0..LENGTH).contains(&length) {
        return;
    }
    if direction.is_horizontal() {
        if bend(level, state, position) > random.next_int_bounded(BEND) {
            direction = Direction::Up;
            if !level.block(above(position)).is_air() {
                return;
            }
        }
    } else if length > 1 && level.block(direction.opposite().relative(position)).block() == cactus {
        grow_arm(level, random, state, position, direction);
    }
    set(level, random, direction.relative(position), tip(state, direction));
    thicken(level, random, cactus, direction, position);
}

/// `getSideDirection`: beside the last arm, or anywhere.
fn arm_side<L: LevelReader>(level: &L, random: &mut impl RandomSource, mut state: BlockState, mut position: [i32; 3], direction: Direction) -> Direction {
    let cactus = state.block();
    let mut start = direction;
    let mut last = None;
    while state.block() == cactus && !start.is_horizontal() {
        start = facing(state);
        if last.is_none() {
            let is_arm = |side: &Direction| {
                let beside = level.block(side.relative(position));
                beside.block() == cactus && facing(beside) == *side
            };
            last = HORIZONTAL.into_iter().filter(is_arm).next_back();
        }
        position = direction.relative(position);
        state = level.block(position);
    }
    let side = last.map_or_else(|| random_horizontal(random), Direction::clockwise);
    if side.opposite() == start { start } else { side }
}

/// `getLength`: how far the root is, or -1 where the stem stands on nothing of the End.
fn length<L: LevelReader>(level: &L, state: BlockState, position: [i32; 3]) -> i32 {
    let mut length = 0;
    let mut back = facing(state).opposite();
    let mut at = position;
    for _ in 0..LENGTH {
        at = back.relative(at);
        let part = level.block(at);
        if part.block() != state.block() {
            if !is_end_stone(part) {
                length = -1;
            }
            break;
        }
        back = facing(part).opposite();
        length += 1;
    }
    length
}

/// `getHorizontal`: how many blocks behind the tip lie flat, short of the bend.
fn bend<L: LevelReader>(level: &L, state: BlockState, position: [i32; 3]) -> i32 {
    let mut count = 0;
    let mut back = facing(state).opposite();
    let mut at = position;
    for _ in 0..BEND {
        at = back.relative(at);
        let part = level.block(at);
        if part.block() != state.block() {
            break;
        }
        back = facing(part).opposite();
        if !back.is_horizontal() {
            break;
        }
        count += 1;
    }
    count
}

/// `mutateStem`: the stem behind a new tip grows thicker towards the root.
fn thicken<L: FeatureLevel>(level: &mut L, random: &mut L::Random, cactus: Block, direction: Direction, position: [i32; 3]) {
    let mut back = direction.opposite();
    let mut at = position;
    for index in 0..LENGTH {
        at = back.relative(at);
        let part = level.block(at);
        if part.block() != cactus {
            return;
        }
        let size = ((index + 2) * 3 / LENGTH) as usize;
        let own = SHAPES.iter().position(|shape| property(part, "shape") == Some(shape)).unwrap_or(0);
        back = facing(part).opposite();
        if own < size {
            set(level, random, at, with(part, "shape", SHAPES[size.min(2)]));
        }
    }
}
