//! `BlockFixer`: sets right what a feature has cut the ground, the water or the holder away from.

use calcite_data::{Block, BlockState, Direction};

use super::super::fill::set;
use super::super::ground::{fluid_of, is_double_plant, is_fur, is_stalactite, is_vine, known};
use super::super::maths::HORIZONTAL;
use super::super::zone::Zone;
use crate::feature::blocks::{above, below, block};
use crate::feature::java_set::PosSet;
use crate::feature::level::FeatureLevel;
use crate::feature::survive::can_survive;
use crate::feature::traits::fluid;

const CHORUS_ROUNDS: usize = 64;

/// `BlockFixer.fixBlocksInZone`.
pub fn fix_blocks_in_zone<L: FeatureLevel>(level: &mut L, random: &mut L::Random, from: [i32; 3], to: [i32; 3], zone: Zone) {
    if zone.is_unbounded() {
        return fix_blocks(level, random, from, to, zone);
    }
    let bounds = Zone { min: zone.min.map(|edge| edge + 1), max: zone.max.map(|edge| edge - 1) };
    let from = [from[0].max(bounds.min[0]), from[1], from[2].max(bounds.min[1])];
    let to = [to[0].min(bounds.max[0]), to[1], to[2].min(bounds.max[1])];
    fix_blocks(level, random, from, to, bounds);
}

/// `BlockFixer.fixBlocks`, which clears chorus only within the bounds.
pub fn fix_blocks<L: FeatureLevel>(level: &mut L, random: &mut L::Random, from: [i32; 3], to: [i32; 3], bounds: Zone) {
    let mut fur = Vec::new();
    for z in from[2]..=to[2] {
        for x in from[0]..=to[0] {
            for y in from[1].max(level.min_y())..=to[1].min(level.max_y()) {
                let position = [x, y, z];
                let state = level.block(position);
                if is_fur(state) {
                    fur.push(position);
                } else {
                    fix(level, random, position, state, bounds);
                }
            }
        }
    }
    for position in fur {
        if !can_survive(level.block(position), level, position) {
            set(level, random, position, BlockState::AIR);
        }
    }
}

fn is(state: BlockState, names: &[&str]) -> bool {
    names.iter().any(|name| state.block() == block(name))
}

/// Clears blocks from here on, for as long as they are of the kind.
fn clear<L: FeatureLevel>(level: &mut L, random: &mut L::Random, mut position: [i32; 3], direction: Direction, kind: impl Fn(BlockState) -> bool) -> [i32; 3] {
    while kind(level.block(position)) {
        set(level, random, position, BlockState::AIR);
        position = direction.relative(position);
    }
    position
}

fn fix<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], state: BlockState, bounds: Zone) {
    if !fluid(state).is_empty() {
        fix_wet(level, random, position, state);
        return;
    }
    let is_crystal = |state: BlockState| is(state, &["betterend:smaragdant_crystal", "betterend:budding_smaragdant_crystal"]);
    if is_crystal(state) {
        if level.is_empty_block(below(position)) {
            clear(level, random, position, Direction::Up, is_crystal);
        }
        return;
    }
    if is(state, &["betterend:cave_pumpkin"]) {
        if !is(level.block(above(position)), &["betterend:cave_pumpkin_seed"]) {
            set(level, random, position, BlockState::AIR);
        }
        return;
    }
    if can_survive(state, level, position) {
        return;
    }
    if is_stalactite(state) {
        let direction = if is_stalactite(level.block(above(position))) { Direction::Up } else { Direction::Down };
        clear(level, random, position, direction, is_stalactite);
    } else if is(state, &["minecraft:chorus_plant"]) {
        clear_chorus(level, random, position, bounds);
    } else if is_vine(state) {
        clear(level, random, position, Direction::Down, is_vine);
    } else {
        clear_plant(level, random, position, state);
    }
}

/// A plant that is not held up. A blue vine is cleared from here up, and then whatever is over it.
fn clear_plant<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], state: BlockState) {
    let (mut position, mut state) = (position, state);
    let is_blue_vine = |state: BlockState| is(state, &["betterend:blue_vine", "betterend:blue_vine_lantern", "betterend:blue_vine_fur"]);
    if is(state, &["betterend:blue_vine"]) {
        position = clear(level, random, position, Direction::Up, is_blue_vine);
        state = level.block(position);
    }
    if is_double_plant(state) {
        set(level, random, position, BlockState::AIR);
        set(level, random, above(position), BlockState::AIR);
    } else {
        set(level, random, position, fluid_of(state));
    }
}

fn fix_wet<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], mut state: BlockState) {
    if !can_survive(state, level, position) {
        set(level, random, position, known().water);
        let mut under = below(position);
        state = level.block(under);
        while !can_survive(state, level, under) {
            let left = if fluid(state).is_empty() { BlockState::AIR } else { known().water };
            set(level, random, under, left);
            under = below(under);
            state = level.block(under);
        }
    }
    let under = below(position);
    if level.is_empty_block(under) {
        clear(level, random, position, Direction::Up, |state| !fluid(state).is_empty());
    } else if HORIZONTAL.iter().any(|side| level.is_empty_block(side.relative(under))) {
        level.schedule_fluid_tick(under, fluid(state).kind, 0);
    }
}

fn clear_chorus<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], bounds: Zone) {
    let chorus: [Block; 2] = ["minecraft:chorus_plant", "minecraft:chorus_flower"].map(block);
    let falls = |level: &L, at: [i32; 3]| {
        let state = level.block(at);
        bounds.contains(at) && chorus.contains(&state.block()) && !can_survive(state, level, at)
    };
    let mut ends = PosSet::default();
    ends.insert(position);
    for _ in 0..CHORUS_ROUNDS {
        let mut next = PosSet::default();
        for end in ends.to_vec() {
            if !bounds.contains(end) {
                continue;
            }
            set(level, random, end, BlockState::AIR);
            for side in HORIZONTAL.into_iter().chain([Direction::Up]) {
                let at = side.relative(end);
                if falls(level, at) {
                    next.insert(at);
                }
            }
        }
        if next.is_empty() {
            return;
        }
        ends = next;
    }
}
