//! What a ripe seed grows into: `BasePlantWithAgeBlock.growAdult` and `UnderwaterPlantWithAgeBlock.grow`.

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::SILENT;
use super::super::ground::is_water_block;
use super::super::maths::{HORIZONTAL, between, random_horizontal};
use super::{ray, set};
use crate::feature::blocks::{above, below, block, relative, with, with_flag};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::traits::FluidKind;

const UPDATE_ALL: u32 = 3;
const SHAPE: &str = "shape";
const FACING: &str = "facing";
const NATURAL: &str = "natural";
const WATERLOGGED: &str = "waterlogged";
const LEAF: &str = "leaf";
const BULB_VINE_REACH: i32 = 24;
const LOTUS_STEM: &str = "betterend:end_lotus_stem";
const LOTUS_LEAF: &str = "betterend:end_lotus_leaf";

fn up(position: [i32; 3], by: i32) -> [i32; 3] {
    relative(position, Direction::Up, by)
}

fn state(name: &str) -> BlockState {
    block(name).default_state()
}

fn shaped(name: &str, shape: &str) -> BlockState {
    with(state(name), SHAPE, shape)
}

fn towards(name: &str, direction: Direction) -> BlockState {
    with(state(name), FACING, direction.name())
}

fn is_water_source<L: LevelReader>(level: &L, position: [i32; 3]) -> bool {
    level.fluid(position).is_source_of(FluidKind::Water)
}

/// Grows what the seed becomes, but for the lumecorn, which is a feature.
pub fn grow_adult<L: FeatureLevel>(level: &mut L, random: &mut L::Random, seed: &str, position: [i32; 3]) {
    match seed {
        "betterend:blue_vine_seed" => blue_vine(level, random, position),
        "betterend:bulb_vine_seed" => bulb_vine(level, random, position),
        "betterend:glowing_pillar_seed" => glowing_pillar(level, random, position),
        "betterend:lanceleaf_seed" => lanceleaf(level, random, position),
        "betterend:end_lily_seed" => end_lily(level, random, position),
        "betterend:end_lotus_seed" => end_lotus(level, random, position),
        "betterend:hydralux_sapling" => hydralux(level, random, position),
        _ => {}
    }
}

/// Leaves on the empty sides of a lamp.
fn dress_lamp<L: FeatureLevel>(level: &mut L, random: &mut L::Random, lamp: [i32; 3], leaves: &str, sides: &[Direction], flags: u32) {
    for &side in sides {
        let at = side.relative(lamp);
        if level.is_empty_block(at) {
            level.set_block(random, at, towards(leaves, side), flags);
        }
    }
}

pub fn blue_vine<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    let height = between(2, 5, random);
    if ray(level, position, Direction::Up, height + 2) < height + 1 {
        return;
    }
    for at in 0..=height {
        let shape = if at == 0 { "bottom" } else if at == height { "top" } else { "middle" };
        set(level, random, up(position, at), shaped("betterend:blue_vine", shape));
    }
    let lamp = up(position, height + 1);
    set(level, random, lamp, with_flag(state("betterend:blue_vine_lantern"), NATURAL, true));
    dress_lamp(level, random, lamp, "betterend:blue_vine_fur", &HORIZONTAL, SILENT);
    dress_lamp(level, random, lamp, "betterend:blue_vine_fur", &[Direction::Up], SILENT);
}

fn bulb_vine<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    let reach = random.next_int_bounded(BULB_VINE_REACH);
    let length = ray(level, position, Direction::Down, reach) - 1;
    if length <= 2 {
        return;
    }
    for depth in 0..=length {
        let shape = if depth == 0 { "top" } else if depth == length { "bottom" } else { "middle" };
        set(level, random, up(position, -depth), shaped("betterend:bulb_vine", shape));
    }
}

pub fn glowing_pillar<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    const LEAVES: &str = "betterend:glowing_pillar_leaves";
    let height = between(1, 2, random);
    if ray(level, position, Direction::Up, height + 2) < height {
        return;
    }
    let shapes: &[&str] = if height < 2 { &["middle"] } else { &["bottom", "top"] };
    for (at, shape) in (0..).zip(shapes) {
        level.set_block(random, up(position, at), shaped("betterend:glowing_pillar_roots", shape), UPDATE_ALL);
    }
    let lamp = up(position, height);
    level.set_block(random, lamp, with_flag(state("betterend:glowing_pillar_luminophor"), NATURAL, true), UPDATE_ALL);
    dress_lamp(level, random, lamp, LEAVES, &Direction::ALL, UPDATE_ALL);
    dress_lamp(level, random, lamp, LEAVES, &[Direction::Up], UPDATE_ALL);
}

pub fn lanceleaf<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    let height = between(4, 6, random);
    if ray(level, position, Direction::Up, height + 2) < height + 1 {
        return;
    }
    let rotation = random.next_int_bounded(4).to_string();
    let mut shapes = vec!["bottom", "pre_bottom"];
    shapes.extend((2..height - 2).map(|_| "middle"));
    shapes.extend(["pre_top", "top"]);
    for (at, shape) in (0..).zip(shapes) {
        set(level, random, up(position, at), with(shaped("betterend:lanceleaf", shape), "rotation", &rotation));
    }
}

pub fn end_lily<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    let mut top = above(position);
    while is_water_source(level, top) {
        top = above(top);
    }
    if !level.is_empty_block(top) {
        return;
    }
    let height = top[1] - position[1];
    let mut placer = Placer::default();
    for at in 0..=height {
        let shape = if at == 0 { "bottom" } else if at == height { "top" } else { "middle" };
        placer.set(level, random, up(position, at), shaped("betterend:end_lily", shape));
    }
    placer.finish(level, random);
}

pub fn hydralux<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    let height = between(4, 8, random);
    if (1..height).any(|at| !is_water_block(level.block(up(position, at)))) {
        return;
    }
    let mut placer = Placer::default();
    let part = |shape: &str| shaped("betterend:hydralux", shape);
    placer.set(level, random, position, part("roots"));
    for at in 1..height - 2 {
        placer.set(level, random, up(position, at), part("vine"));
    }
    let flower = if random.next_boolean() { ["flower_big_bottom", "flower_big_top"] } else { ["flower_small_bottom", "flower_small_top"] };
    for (at, shape) in (height - 2..).zip(flower) {
        placer.set(level, random, up(position, at), part(shape));
    }
    placer.finish(level, random);
}

/// `EndLotusSeedBlock.grow`: a stem through the water, a leaf beside it where the pond is wide enough, and a flower.
pub fn end_lotus<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) {
    end_lotus_drawn(level, random, position, lotus_shape);
}

/// How far the flower is over the water, and the side with the leaf.
pub fn lotus_shape<R: RandomSource>(random: &mut R) -> (i32, Direction) {
    let height = if random.next_boolean() {
        0
    } else if random.next_boolean() || random.next_boolean() {
        1
    } else {
        -1
    };
    (height, random_horizontal(random))
}

pub fn end_lotus_drawn<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], shape: impl FnOnce(&mut L::Random) -> (i32, Direction)) {
    let mut surface = position;
    while is_water_source(level, surface) {
        surface = above(surface);
    }
    if !level.is_empty_block(surface) || !level.is_empty_block(above(surface)) {
        return;
    }
    let mut placer = Placer::default();
    let stem = state(LOTUS_STEM);
    placer.set(level, random, position, with_flag(with(stem, SHAPE, "bottom"), WATERLOGGED, true));
    let mut at = above(position);
    while level.fluid(at).is_source() {
        placer.set(level, random, at, with_flag(stem, WATERLOGGED, true));
        at = above(at);
    }
    let (height, side) = shape(random);
    let shape = if height == 0 { "top" } else { "middle" };
    let leaf = side.relative(at);
    if lotus_leaf_fits(level, leaf) {
        for (at, state) in lotus_leaf(leaf) {
            placer.set(level, random, at, state);
        }
        placer.set(level, random, at, with(with_flag(with(stem, SHAPE, shape), LEAF, true), FACING, side.name()));
    } else {
        placer.set(level, random, at, with(stem, SHAPE, shape));
    }
    at = above(at);
    let flower = state("betterend:end_lotus_flower");
    for _ in 1..=height {
        if !level.is_empty_block(at) {
            at = below(at);
            placer.set(level, random, at, flower);
            at = below(at);
            let under = level.block(at);
            placer.set(level, random, at, with(under, SHAPE, "top"));
            return placer.finish(level, random);
        }
        placer.set(level, random, at, stem);
        at = above(at);
    }
    if !level.is_empty_block(at) || height < 0 {
        at = below(at);
    }
    placer.set(level, random, at, flower);
    at = below(at);
    let mut under = level.block(at);
    if under.block() != stem.block() {
        let wet = !level.fluid(Direction::North.relative(at)).is_empty();
        under = with_flag(stem, WATERLOGGED, wet);
    }
    if level.block(side.relative(at)).block() == block(LOTUS_LEAF) {
        under = with(with_flag(under, LEAF, true), FACING, side.name());
    }
    placer.set(level, random, at, with(under, SHAPE, "top"));
    placer.finish(level, random);
}

fn lotus_leaf_fits<L: LevelReader>(level: &L, [x, y, z]: [i32; 3]) -> bool {
    (x - 1..=x + 1).all(|x| (z - 1..=z + 1).all(|z| level.is_empty_block([x, y, z]) && !level.fluid([x, y - 1, z]).is_empty()))
}

/// The nine blocks of a leaf, in the order they are placed.
pub fn lotus_leaf(center: [i32; 3]) -> impl Iterator<Item = ([i32; 3], BlockState)> {
    let leaf = |shape: &str, side: Direction| with(shaped(LOTUS_LEAF, shape), FACING, side.name());
    let edges = HORIZONTAL.into_iter().map(move |side| (side.relative(center), leaf("middle", side)));
    let corners = (0..4).map(move |index| {
        let (side, next) = (HORIZONTAL[index], HORIZONTAL[(index + 1) & 3]);
        (next.relative(side.relative(center)), leaf("top", side))
    });
    std::iter::once((center, shaped(LOTUS_LEAF, "bottom"))).chain(edges).chain(corners)
}

/// `GrowthPlacer`.
#[derive(Default)]
struct Placer(Vec<[i32; 3]>);

impl Placer {
    fn set<L: FeatureLevel>(&mut self, level: &mut L, random: &mut L::Random, position: [i32; 3], state: BlockState) {
        set(level, random, position, state);
        self.0.push(position);
    }

    fn finish<L: FeatureLevel>(self, level: &mut L, random: &mut L::Random) {
        level.notify_grown(random, &self.0);
    }
}
