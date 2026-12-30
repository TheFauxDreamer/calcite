//! Plants of a few blocks that are placed one at a time, and the silk moths' nest.

use calcite_data::Direction;
use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::{is_end_stone, ray};
use super::super::maths::{between, random_horizontal};
use super::super::survive::is_cube_leaves;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, block, known, relative, with, with_flag};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::traits::is_solid;
use crate::feature::defs::ProviderDef;

const UPDATE_ALL: u32 = 3;

pub fn single_block<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], provider: &ProviderDef) -> bool {
    if !is_end_stone(level.block(below(position))) {
        return false;
    }
    let mut state = provider.state(level, random, position);
    if state.block().property("waterlogged").is_some() {
        state = with_flag(state, "waterlogged", !level.fluid(position).is_empty());
    }
    set(level, random, position, state);
    true
}

pub fn cave_pumpkin<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    let under = below(position);
    if !is_end_stone(level.block(above(position))) || !level.is_empty_block(position) || !level.is_empty_block(under) {
        return false;
    }
    let age = random.next_int_bounded(4);
    set(level, random, position, with(block("betterend:cave_pumpkin_seed").default_state(), "age", &age.to_string()));
    if age > 1 {
        set(level, random, under, with_flag(block("betterend:cave_pumpkin").default_state(), "small", age < 3));
    }
    true
}

fn has_room<L: LevelReader>(level: &L, position: [i32; 3], height: i32) -> bool {
    is_end_stone(level.block(below(position))) && (1..height).all(|up| level.is_empty_block(relative(position, Direction::Up, up)))
}

pub fn large_amaranita<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !is_end_stone(level.block(below(position))) {
        return false;
    }
    let height = between(2, 3, random);
    if !has_room(level, position, height) {
        return false;
    }
    let mushroom = block("betterend:large_amaranita_mushroom").default_state();
    let shapes: &[&str] = if height > 2 { &["bottom", "middle", "top"] } else { &["bottom", "top"] };
    for (up, shape) in (0..).zip(shapes) {
        level.set_block(random, relative(position, Direction::Up, up), with(mushroom, "shape", shape), UPDATE_ALL);
    }
    true
}

/// The large ones say that they were not placed.
pub fn lumecorn<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !is_end_stone(level.block(below(position))) {
        return false;
    }
    let height = between(4, 7, random);
    if !has_room(level, position, height) {
        return false;
    }
    let mut shapes = Vec::new();
    let mut lights = height - 4;
    if height == 4 || random.next_boolean() {
        shapes.push("bottom_small");
    } else {
        shapes.extend(["bottom_big", "middle"]);
        lights -= 1;
    }
    shapes.push("light_bottom");
    shapes.extend((0..lights).map(|_| "light_middle"));
    shapes.extend(["light_top_middle", "light_top"]);
    let lumecorn = block("betterend:lumecorn").default_state();
    for (up, shape) in (0..).zip(shapes) {
        set(level, random, relative(position, Direction::Up, up), with(lumecorn, "shape", shape));
    }
    height == 4
}

/// Whether a nest fits here. Of the four sides, only the north is looked at.
fn holds_nest<L: LevelReader>(level: &L, position: [i32; 3]) -> bool {
    let (over, under) = (above(position), below(position));
    let holder = level.block(over);
    if !is_cube_leaves(level, over, holder) && !known().logs.contains(holder.block()) {
        return false;
    }
    let state = level.block(position);
    let open = state.is_air() || state.block() == block("betterend:tenanea_outer_leaves");
    open && level.is_empty_block(under) && !is_solid(level.block(Direction::North.relative(under)))
}

pub fn silk_moth_nest<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, _, z]: [i32; 3]) -> bool {
    let top = level.height(HeightmapKind::WorldSurface, x, z);
    let bottom = ray(level, [x, 0, z], Direction::Up, top);
    let Some(position) = (bottom + 1..=top).rev().map(|y| [x, y, z]).find(|&position| holds_nest(level, position)) else {
        return false;
    };
    let nest = with(block("betterend:silk_moth_nest").default_state(), "facing", random_horizontal(random).name());
    set(level, random, position, with_flag(nest, "active", false));
    set(level, random, below(position), nest);
    true
}
