//! The balls of leaves that several trees put at the ends of their branches.

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::{Fill, Info};
use super::super::ground::is_leaves;
use super::super::sdf::Sdf;
use super::super::zone::Zone;
use super::{Wood, set};
use crate::feature::blocks::{property, with};
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

const FURTHEST: i32 = 6;

pub(super) fn at_distance(leaves: BlockState, distance: i32) -> BlockState {
    with(leaves, "distance", &distance.to_string())
}

/// The noise that roughens a ball of leaves.
pub(super) fn roughen<'a>(shape: Sdf<'a>, noise: &'a OpenSimplexNoise, by: f32) -> Sdf<'a> {
    shape.displace(move |[x, y, z]| {
        let [x, y, z] = [x, y, z].map(|axis| f64::from(axis) * 0.2);
        noise.eval(x, y, z) as f32 * by
    })
}

/// Whether the shape goes on for two blocks on every side.
pub(super) fn is_deep(info: &Info<'_>) -> bool {
    Direction::ALL.iter().all(|&direction| !info.towards(direction, 2).is_air())
}

/// Tells the leaves around a log how near it is.
pub(super) fn shorten_distances(info: &mut Info<'_>) {
    let [x, y, z] = info.position();
    for dx in -FURTHEST..=FURTHEST {
        let left = FURTHEST - dx.abs();
        for dz in -left..=left {
            let left = left - dz.abs();
            for dy in -left..=left {
                let at = [x + dx, y + dy, z + dz];
                let state = info.at(at);
                if !is_leaves(state) {
                    continue;
                }
                let away = dx.abs() + dy.abs() + dz.abs();
                let distance: i32 = property(state, "distance").and_then(|distance| distance.parse().ok()).expect("leaves have a distance");
                if away < distance {
                    info.set_at(at, at_distance(state, away));
                }
            }
        }
    }
}

/// Fills in a ball with logs scattered through its inside.
pub(super) fn place_ball<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], shape: Sdf<'_>, wood: Wood, zone: Zone) {
    Fill::<L::Random>::new(shape)
        .ignoring(move |state| wood.has(state))
        .within(zone)
        .post(move |info, random| {
            if random.next_int_bounded(5) == 0 && is_deep(info) {
                info.set_state(wood.bark);
                shorten_distances(info);
            }
            info.state()
        })
        .from(level, random, position);
}

/// Puts bark in the middle of a large ball, and always at its center.
pub(super) fn fill_heart<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], radius: f32, wood: Wood, leaves: BlockState) {
    if radius > 5.0 {
        for _ in 0..(radius * 2.5) as i32 {
            let at = position.map(|axis| axis + random.next_gaussian() as i32);
            let inside = Direction::ALL.iter().all(|direction| {
                let state = level.block(direction.relative(at));
                wood.has(state) || state.block() == leaves.block()
            });
            if inside {
                set(level, random, at, wood.bark);
            }
        }
    }
    set(level, random, position, wood.bark);
}
