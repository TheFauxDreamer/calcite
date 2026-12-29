//! The trees whose leaves carry a fur of outer leaves with flowers hanging under them.

use calcite_data::{Block, BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::{Fill, Info};
use super::super::ground::{is_end_stone, is_leaves, is_nylium, replaceable_or_plant};
use super::super::maths::{HORIZONTAL, TAU, between, float_between, offset_cut, shuffle};
use super::super::sdf::Sdf;
use super::super::spline;
use super::super::zone::Zone;
use super::leaves::{at_distance, is_deep, roughen, shorten_distances};
use super::{BENT, ROOT, Roots, Wood, detach_fur, or_plant, prune_fur, set, stands_on, waterlog_submerged};
use crate::feature::blocks::{above, below, block, dist_manhattan, offset, with};
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

const BULGE: f32 = 3.5;

struct Furred {
    wood: Wood,
    leaves: BlockState,
    outer: BlockState,
    /// What hangs from the leaves.
    flowers: Block,
    /// One in so many leaves inside is bark.
    logs: i32,
}

impl Furred {
    fn tenanea() -> Furred {
        Furred {
            wood: Wood::of("tenanea"),
            leaves: block("betterend:tenanea_leaves").default_state(),
            outer: block("betterend:tenanea_outer_leaves").default_state(),
            flowers: block("betterend:tenanea_flowers"),
            logs: 5,
        }
    }

    fn lucernia() -> Furred {
        Furred {
            wood: Wood::of("lucernia"),
            leaves: block("betterend:lucernia_leaves").default_state(),
            outer: block("betterend:lucernia_outer_leaves").default_state(),
            flowers: block("betterend:filalux"),
            logs: 15,
        }
    }

    /// Grows fur on every open side of a leaf, in an order that goes on being shuffled.
    fn grow_fur(&self, info: &mut Info<'_>, random: &mut impl RandomSource, directions: &mut [Direction; 6], placed: &mut Vec<[i32; 3]>) {
        shuffle(directions, random);
        for direction in *directions {
            if info.beside(direction).is_air() {
                let at = direction.relative(info.position());
                info.add(at, with(self.outer, "facing", direction.name()));
                placed.push(at);
            }
        }
    }

    fn branch<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, position: [i32; 3], angle: f32, size: f32, zone: Zone) -> [i32; 3] {
        let mut branch = BENT.to_vec();
        spline::rotate(&mut branch, angle);
        spline::scale(&mut branch, size, size, size);
        spline::offset_parts(&mut branch, random, [1.0, 0.0, 1.0]);
        spline::fill(&branch, level, random, self.wood.bark, position, or_plant(self.leaves.block()), Some(zone));
        offset_cut(position, spline::last(&branch))
    }

    fn ball<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, position: [i32; 3], radius: f32, zone: Zone, placed: &mut Vec<[i32; 3]>) {
        let noise = OpenSimplexNoise::new(random.next_long());
        let radius = zone.fit_ball(position, radius, BULGE, 2.0);
        let sphere = Sdf::sphere(radius, at_distance(self.leaves, 6));
        let flat = sphere.clone().subtract(sphere.scale(5.0).translate(0.0, -radius * 5.0, 0.0)).scale3(1.0, 0.75, 1.0);
        let shape = roughen(flat, &noise, 2.0).randomly_displace(-1.5, 1.5);
        for direction in HORIZONTAL {
            set(level, random, direction.relative(above(position)), self.wood.bark);
        }
        let mut directions = Direction::ALL;
        let mut hanging = Vec::new();
        Fill::<L::Random>::new(shape)
            .ignoring(|state| self.wood.has(state))
            .within(zone)
            .post(|info, random| {
                if random.next_int_bounded(6) == 0 && info.below().is_air() {
                    hanging.push(below(info.position()));
                }
                if random.next_int_bounded(self.logs) == 0 {
                    if !is_deep(info) {
                        return info.state();
                    }
                    info.set_state(self.wood.bark);
                }
                self.grow_fur(info, random, &mut directions, placed);
                if self.wood.has(info.state()) {
                    shorten_distances(info);
                }
                info.state()
            })
            .from(level, random, position);
        set(level, random, position, self.wood.bark);
        self.hang_flowers(level, random, zone, &hanging);
    }

    fn hang_flowers<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, zone: Zone, places: &[[i32; 3]]) {
        let flower = |shape: &str| with(self.flowers.default_state(), "shape", shape);
        for &place in places {
            let state = level.block(place);
            if !state.is_air() && state.block() != self.outer.block() {
                continue;
            }
            let length = between(3, 8, random);
            if level.block(above(place)).block() != self.leaves.block() {
                continue;
            }
            let mut hang = |level: &mut L, at: [i32; 3], shape: &str| {
                set(level, random, at, flower(shape));
                detach_fur(level, random, zone, at);
            };
            let mut at = place;
            hang(level, at, "top");
            for _ in 1..length {
                at = below(at);
                if !level.is_empty_block(below(at)) {
                    break;
                }
                hang(level, at, "middle");
            }
            hang(level, at, "bottom");
        }
    }
}

pub fn tenanea<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_nylium) {
        return false;
    }
    let tree = Furred::tenanea();
    let zone = Zone::of(level);
    let mut placed = Vec::new();
    let size = between(7, 10, random) as f32;
    let count = (size * 0.45) as i32;
    let spread = TAU / (count * 3) as f32;
    let start = float_between(0.0, TAU, random);
    for at in 0..count {
        let angle = at as f32 / count as f32 * TAU + float_between(0.0, spread, random) + start;
        let length = size + float_between(0.0, size * 0.5, random);
        let end = tree.branch(level, random, position, angle, length, zone);
        let radius = (size * 0.3 + float_between(0.8, 1.5, random)) * 1.4;
        tree.ball(level, random, end, radius, zone, &mut placed);
    }
    prune_fur(level, random, zone, &placed);
    waterlog_submerged(level, random, position, 16);
    true
}

pub fn lucernia<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_nylium) {
        return false;
    }
    let tree = Furred::lucernia();
    let zone = Zone::of(level);
    let mut placed = Vec::new();
    let size = between(12, 20, random) as f32;
    let count = (size * 0.3) as i32;
    let spread = TAU / (count * 3) as f32;
    let start = float_between(0.0, TAU, random);
    for at in 0..count {
        let angle = at as f32 / count as f32 * TAU + float_between(0.0, spread, random) + start;
        let length = size * float_between(0.5, 1.0, random);
        let end = tree.branch(level, random, position, angle, length, zone);
        let radius = (size * 0.13 + float_between(0.8, 1.5, random)) * 1.4;
        tree.ball(level, random, end, radius, zone, &mut placed);
    }
    let up = between(3, 5, random);
    let radius = size * 0.35;
    let roots = Roots { curve: &ROOT, state: tree.wood.bark, replace: &or_plant(tree.leaves.block()), fitted: false, forced: true };
    roots.place(level, random, offset(position, 0, up, 0), radius, (radius * 1.5) as i32, zone);
    prune_fur(level, random, zone, &placed);
    waterlog_submerged(level, random, position, 20);
    true
}

pub fn tenanea_bush<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_end_stone) || !level.fluid(position).is_empty() {
        return false;
    }
    let tree = Furred::tenanea();
    let zone = Zone::of(level);
    let radius = float_between(1.8, 3.5, random);
    let noise = OpenSimplexNoise::new(i64::from(random.next_int()));
    let ball = roughen(Sdf::sphere(radius, tree.leaves).scale3(1.0, 0.75, 1.0), &noise, 3.0).randomly_displace(-2.0, 2.0);
    let shape = ball.clone().subtract(ball.translate(0.0, -radius, 0.0));
    let mut directions = Direction::ALL;
    let (mut hanging, mut placed) = (Vec::new(), Vec::new());
    Fill::<L::Random>::new(shape)
        .replacing(replaceable_or_plant)
        .within(zone)
        .post(|info, random| {
            if !is_leaves(info.state()) {
                return info.state();
            }
            let distance = dist_manhattan(info.position(), position);
            if distance >= 7 {
                placed.push(info.position());
                return BlockState::AIR;
            }
            if random.next_int_bounded(4) == 0 && info.below().is_air() {
                hanging.push(below(info.position()));
            }
            tree.grow_fur(info, random, &mut directions, &mut placed);
            at_distance(info.state(), distance)
        })
        .from(level, random, position);
    set(level, random, position, tree.wood.bark);
    for direction in Direction::ALL {
        let beside = direction.relative(position);
        if level.is_empty_block(beside) {
            set(level, random, beside, at_distance(tree.leaves, 1));
        }
    }
    tree.hang_flowers(level, random, zone, &hanging);
    prune_fur(level, random, zone, &placed);
    waterlog_submerged(level, random, position, 12);
    true
}
