//! `BushFeature` and `BushWithOuterFeature`.

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::{Fill, set};
use super::super::ground::{is_end_stone, is_leaves, replaceable_or_plant};
use super::super::maths::{float_between, shuffle};
use super::super::sdf::Sdf;
use super::super::zone::Zone;
use super::leaves::{at_distance, roughen};
use super::{prune_fur, waterlog_submerged};
use crate::feature::blocks::{above, below, dist_manhattan, with};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::defs::ProviderDef;
use crate::noise::OpenSimplexNoise;

const LEAF_REACH: i32 = 7;
const WATER_REACH: i32 = 6;

fn has_room<L: LevelReader>(level: &L, position: [i32; 3]) -> bool {
    let rock = is_end_stone(level.block(below(position))) || is_end_stone(level.block(above(position)));
    rock && level.fluid(position).is_empty()
}

/// Half a ball lying on the ground, which draws its two halves apart.
fn dome<'a>(radius: f32, leaves: BlockState, noise: &'a OpenSimplexNoise) -> Sdf<'a> {
    let ball = roughen(Sdf::sphere(radius, leaves).scale3(1.0, 0.5, 1.0), noise, 3.0).randomly_displace(-2.0, 2.0);
    ball.clone().subtract(ball.translate(0.0, -radius, 0.0))
}

/// The stem, with leaves on every side that is still empty.
fn put_stem<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], stem: BlockState, leaves: BlockState) {
    set(level, random, position, stem);
    let leaves = if is_leaves(leaves) { at_distance(leaves, 1) } else { leaves };
    for direction in Direction::ALL {
        let beside = direction.relative(position);
        if level.is_empty_block(beside) {
            set(level, random, beside, leaves);
        }
    }
}

pub fn bush<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], (leaves, stem): (&ProviderDef, &ProviderDef)) -> bool {
    if !has_room(level, position) {
        return false;
    }
    let leaves = leaves.state(level, random, position).block().default_state();
    let stem = stem.state(level, random, position);
    let radius = float_between(1.8, 3.5, random);
    let noise = OpenSimplexNoise::new(i64::from(random.next_int()));
    let zone = Zone::of(level);
    let mut cleared = Vec::new();
    Fill::<L::Random>::new(dome(radius, leaves, &noise))
        .replacing(replaceable_or_plant)
        .within(zone)
        .post(|info, _| {
            let distance = dist_manhattan(info.position(), position);
            let is_leaves = is_leaves(info.state());
            if is_leaves && distance < LEAF_REACH {
                return at_distance(info.state(), distance);
            }
            cleared.push(info.position());
            if is_leaves { BlockState::AIR } else { info.state() }
        })
        .from(level, random, position);
    put_stem(level, random, position, stem, leaves);
    cleared.push(position);
    prune_fur(level, random, zone, &cleared);
    waterlog_submerged(level, random, position, WATER_REACH);
    true
}

pub fn bush_with_outer<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    position: [i32; 3],
    (leaves, outer, stem): (&ProviderDef, &ProviderDef, &ProviderDef),
) -> bool {
    let outer = outer.state(level, random, position);
    let leaves = leaves.state(level, random, position).block().default_state();
    let stem = stem.state(level, random, position);
    if !has_room(level, position) {
        return false;
    }
    let radius = float_between(1.8, 3.5, random);
    let noise = OpenSimplexNoise::new(i64::from(random.next_int()));
    let zone = Zone::of(level);
    let mut directions = Direction::ALL;
    let placed = std::cell::RefCell::new(Vec::new());
    Fill::<L::Random>::new(dome(radius, leaves, &noise))
        .replacing(replaceable_or_plant)
        .within(zone)
        .post(|info, _| {
            if !is_leaves(info.state()) {
                return info.state();
            }
            let distance = dist_manhattan(info.position(), position);
            if distance < LEAF_REACH {
                return at_distance(info.state(), distance);
            }
            placed.borrow_mut().push(info.position());
            BlockState::AIR
        })
        .post(|info, random| {
            if is_leaves(info.state()) {
                shuffle(&mut directions, random);
                for direction in directions {
                    if info.beside(direction).is_air() {
                        let at = direction.relative(info.position());
                        info.add(at, with(outer, "facing", direction.name()));
                        placed.borrow_mut().push(at);
                    }
                }
            }
            info.state()
        })
        .from(level, random, position);
    put_stem(level, random, position, stem, leaves);
    prune_fur(level, random, zone, &placed.into_inner());
    waterlog_submerged(level, random, position, WATER_REACH);
    true
}
