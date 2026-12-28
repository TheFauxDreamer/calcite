//! What a ripe seed grows into: `BasePlantWithAgeBlock.growAdult` and `UnderwaterPlantWithAgeBlock.grow`.

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::{with, with_bool};
use super::{WITHOUT_UPDATE, above, below, is, state};

const SHAPE: &str = "shape";
const FACING: &str = "facing";
const NATURAL: &str = "natural";
const WATERLOGGED: &str = "waterlogged";
const LEAF: &str = "leaf";
const BULB_VINE_REACH: i32 = 24;
const LOTUS_STEM: &str = "betterend:end_lotus_stem";
const LOTUS_LEAF: &str = "betterend:end_lotus_leaf";
/// `BlocksHelper.HORIZONTAL`.
const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

fn up([x, y, z]: Pos, by: i32) -> Pos {
    [x, y + by, z]
}

fn shaped(name: &str, shape: &str) -> BlockState {
    with(state(name), SHAPE, shape)
}

fn towards(name: &str, direction: Direction) -> BlockState {
    with(state(name), FACING, direction.name())
}

impl Level {
    pub(super) fn grow_adult(&mut self, seed: BlockState, pos: Pos) {
        match seed.block().name() {
            "betterend:blue_vine_seed" => self.grow_blue_vine(pos),
            "betterend:bulb_vine_seed" => self.grow_bulb_vine(pos),
            "betterend:glowing_pillar_seed" => self.grow_glowing_pillar(pos),
            "betterend:lanceleaf_seed" => self.grow_lanceleaf(pos),
            "betterend:end_lily_seed" => self.grow_end_lily(pos),
            "betterend:end_lotus_seed" => self.grow_end_lotus(pos),
            "betterend:hydralux_sapling" => self.grow_hydralux(pos),
            _ => self.grow_end_feature(seed, pos),
        }
    }

    /// `BlocksHelper.upRay` and `downRay`: how many blocks past this one are empty, short of `limit`.
    fn empty_along(&self, pos: Pos, step: i32, limit: i32) -> i32 {
        (1..limit).take_while(|distance| self.is_empty_block(up(pos, distance * step))).count() as i32
    }

    /// Leaves on the empty sides of a lamp.
    fn dress_lamp(&mut self, lamp: Pos, leaves: &str, sides: &[Direction], flags: u32) {
        for &side in sides {
            let at = side.relative(lamp);
            if self.is_empty_block(at) {
                self.set_block(at, towards(leaves, side), flags);
            }
        }
    }

    fn grow_blue_vine(&mut self, pos: Pos) {
        let height = self.between(2, 5);
        if self.empty_along(pos, 1, height + 2) < height + 1 {
            return;
        }
        for level in 0..=height {
            let shape = if level == 0 { "bottom" } else if level == height { "top" } else { "middle" };
            self.set_block(up(pos, level), shaped("betterend:blue_vine", shape), WITHOUT_UPDATE);
        }
        let lamp = up(pos, height + 1);
        self.set_block(lamp, with_bool(state("betterend:blue_vine_lantern"), NATURAL, true), WITHOUT_UPDATE);
        self.dress_lamp(lamp, "betterend:blue_vine_fur", &HORIZONTAL, WITHOUT_UPDATE);
        self.dress_lamp(lamp, "betterend:blue_vine_fur", &[Direction::Up], WITHOUT_UPDATE);
    }

    fn grow_bulb_vine(&mut self, pos: Pos) {
        let reach = self.random.next_int_bounded(BULB_VINE_REACH);
        let length = self.empty_along(pos, -1, reach) - 1;
        if length <= 2 {
            return;
        }
        for depth in 0..=length {
            let shape = if depth == 0 { "top" } else if depth == length { "bottom" } else { "middle" };
            self.set_block(up(pos, -depth), shaped("betterend:bulb_vine", shape), WITHOUT_UPDATE);
        }
    }

    fn grow_glowing_pillar(&mut self, pos: Pos) {
        let height = self.between(1, 2);
        if self.empty_along(pos, 1, height + 2) < height {
            return;
        }
        let shapes: &[&str] = if height < 2 { &["middle"] } else { &["bottom", "top"] };
        for (level, shape) in (0..).zip(shapes) {
            self.set_block(up(pos, level), shaped("betterend:glowing_pillar_roots", shape), UPDATE_ALL);
        }
        let lamp = up(pos, height);
        self.set_block(lamp, with_bool(state("betterend:glowing_pillar_luminophor"), NATURAL, true), UPDATE_ALL);
        self.dress_lamp(lamp, "betterend:glowing_pillar_leaves", &Direction::ALL, UPDATE_ALL);
        self.dress_lamp(lamp, "betterend:glowing_pillar_leaves", &[Direction::Up], UPDATE_ALL);
    }

    fn grow_lanceleaf(&mut self, pos: Pos) {
        let height = self.between(4, 6);
        if self.empty_along(pos, 1, height + 2) < height + 1 {
            return;
        }
        let rotation = self.random.next_int_bounded(4);
        let mut shapes = vec!["bottom", "pre_bottom"];
        shapes.extend((2..height - 2).map(|_| "middle"));
        shapes.extend(["pre_top", "top"]);
        for (level, shape) in (0..).zip(shapes) {
            self.set_block(up(pos, level), with(shaped("betterend:lanceleaf", shape), "rotation", &rotation.to_string()), WITHOUT_UPDATE);
        }
    }

    fn grow_end_lily(&mut self, pos: Pos) {
        let mut top = above(pos);
        while self.water_source_at(top) {
            top = above(top);
        }
        if !self.is_empty_block(top) {
            return;
        }
        let height = top[1] - pos[1];
        let stem: Vec<(Pos, BlockState)> = (0..=height)
            .map(|level| {
                let shape = if level == 0 { "bottom" } else if level == height { "top" } else { "middle" };
                (up(pos, level), shaped("betterend:end_lily", shape))
            })
            .collect();
        self.place_grown(&stem);
    }

    fn grow_hydralux(&mut self, pos: Pos) {
        let height = self.between(4, 8);
        if (1..height).any(|level| !is(self.block(up(pos, level)), "minecraft:water")) {
            return;
        }
        let part = |level: i32, shape: &str| (up(pos, level), shaped("betterend:hydralux", shape));
        let mut placed = vec![part(0, "roots")];
        placed.extend((1..height - 2).map(|level| part(level, "vine")));
        for &(at, state) in &placed {
            self.set_block(at, state, WITHOUT_UPDATE);
        }
        let flower = if self.random.next_boolean() { ["flower_big_bottom", "flower_big_top"] } else { ["flower_small_bottom", "flower_small_top"] };
        for (level, shape) in (height - 2..).zip(flower) {
            let (at, state) = part(level, shape);
            self.set_block(at, state, WITHOUT_UPDATE);
            placed.push((at, state));
        }
        self.notify_grown(placed.into_iter().map(|(at, _)| at));
    }

    /// `EndLotusSeedBlock.grow`: a stem through the water, a leaf beside it where the pond is wide enough, and a flower.
    fn grow_end_lotus(&mut self, pos: Pos) {
        let mut surface = pos;
        while self.water_source_at(surface) {
            surface = above(surface);
        }
        if !self.is_empty_block(surface) || !self.is_empty_block(above(surface)) {
            return;
        }
        let mut placer = Placer::default();
        let stem = state(LOTUS_STEM);
        placer.set(self, pos, with_bool(with(stem, SHAPE, "bottom"), WATERLOGGED, true));
        let mut at = above(pos);
        while self.block(at).fluid_state().is_source() {
            placer.set(self, at, with_bool(stem, WATERLOGGED, true));
            at = above(at);
        }
        let height = if self.random.next_boolean() {
            0
        } else if self.random.next_boolean() || self.random.next_boolean() {
            1
        } else {
            -1
        };
        let shape = if height == 0 { "top" } else { "middle" };
        let side = HORIZONTAL[self.random.next_int_bounded(4) as usize];
        let leaf = side.relative(at);
        if self.lotus_leaf_fits(leaf) {
            self.place_lotus_leaf(&mut placer, leaf);
            placer.set(self, at, with(with_bool(with(stem, SHAPE, shape), LEAF, true), FACING, side.name()));
        } else {
            placer.set(self, at, with(stem, SHAPE, shape));
        }
        at = above(at);
        let flower = state("betterend:end_lotus_flower");
        for _ in 1..=height {
            if !self.is_empty_block(at) {
                at = below(at);
                placer.set(self, at, flower);
                at = below(at);
                let under = self.block(at);
                placer.set(self, at, with(under, SHAPE, "top"));
                placer.notify(self);
                return;
            }
            placer.set(self, at, stem);
            at = above(at);
        }
        if !self.is_empty_block(at) || height < 0 {
            at = below(at);
        }
        placer.set(self, at, flower);
        at = below(at);
        let mut under = self.block(at);
        if !is(under, LOTUS_STEM) {
            let wet = !self.block(Direction::North.relative(at)).fluid_state().is_empty();
            under = with_bool(stem, WATERLOGGED, wet);
        }
        if is(self.block(side.relative(at)), LOTUS_LEAF) {
            under = with(with_bool(under, LEAF, true), FACING, side.name());
        }
        placer.set(self, at, with(under, SHAPE, "top"));
        placer.notify(self);
    }

    fn lotus_leaf_fits(&self, [x, y, z]: Pos) -> bool {
        (x - 1..=x + 1).all(|x| (z - 1..=z + 1).all(|z| self.is_empty_block([x, y, z]) && !self.block([x, y - 1, z]).fluid_state().is_empty()))
    }

    fn place_lotus_leaf(&mut self, placer: &mut Placer, center: Pos) {
        let leaf = |shape: &str, side: Direction| with(shaped(LOTUS_LEAF, shape), FACING, side.name());
        placer.set(self, center, shaped(LOTUS_LEAF, "bottom"));
        for side in HORIZONTAL {
            placer.set(self, side.relative(center), leaf("middle", side));
        }
        for (index, side) in HORIZONTAL.into_iter().enumerate() {
            let next = HORIZONTAL[(index + 1) & 3];
            placer.set(self, next.relative(side.relative(center)), leaf("top", side));
        }
    }
}

/// `GrowthPlacer`, for a plant that looks at what it has already placed.
#[derive(Default)]
struct Placer(Vec<Pos>);

impl Placer {
    fn set(&mut self, level: &mut Level, pos: Pos, state: BlockState) {
        level.set_block(pos, state, WITHOUT_UPDATE);
        self.0.push(pos);
    }

    fn notify(self, level: &mut Level) {
        level.notify_grown(self.0.into_iter());
    }
}
