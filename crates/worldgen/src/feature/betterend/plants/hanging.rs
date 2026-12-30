//! `InvertedScatterFeature`: plants under every ceiling over a place.

use calcite_data::Direction;
use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::{is_attached, is_vine, ray};
use super::super::maths::{block_at, float_between, floor};
use super::super::zone::Zone;
use super::scatter::offset_within;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{relative, try_with};
use crate::feature::level::FeatureLevel;
use crate::feature::survive::can_survive;
use crate::feature::traits::can_be_replaced;
use crate::feature::defs::ProviderDef;

const BELOW_CENTER: i32 = -7;
const REACH: i32 = 16;
const FURTHEST: i32 = 14;

fn hang<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    center: [i32; 3],
    radius: i32,
    mut plant: impl FnMut(&mut L, &mut L::Random, [i32; 3]),
) -> bool {
    let [x, _, z] = center;
    let top = level.height(HeightmapKind::WorldSurface, x, z);
    let bottom = ray(level, [x, 0, z], Direction::Up, top);
    let zone = Zone::of(level);
    for y in (bottom + 1..=top).rev() {
        if !level.block([x, y, z]).is_air() || level.block([x, y + 1, z]).is_air() {
            continue;
        }
        let radius = float_between(radius as f32 * 0.5, radius as f32, random);
        let count = floor(f64::from(radius * radius * float_between(0.5, 1.5, random)));
        for _ in 0..count {
            let position = block_at(center, offset_within(radius, BELOW_CENTER, random));
            if !zone.contains(position) {
                continue;
            }
            let up = ray(level, position, Direction::Up, REACH);
            if up <= FURTHEST {
                plant(level, random, relative(position, Direction::Up, up));
            }
        }
    }
    true
}

/// `SingleInvertedScatterFeature`.
pub fn hanging_plants<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], (plant, radius): (&ProviderDef, i32)) -> bool {
    hang(level, random, origin, radius, |level, random, position| {
        if !level.is_empty_block(position) {
            return;
        }
        let state = plant.state(level, random, position);
        let state = if is_attached(state) { try_with(state, "facing", "down") } else { state };
        if can_survive(state, level, position) {
            set(level, random, position, state);
        }
    })
}

/// `VineFeature`.
pub fn vines<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], (plant, radius, longest): (&ProviderDef, i32, i32)) -> bool {
    hang(level, random, origin, radius, |level, random, position| {
        let plant = plant.state(level, random, position);
        let vine = is_vine(plant);
        let replaced = level.block(position);
        // Any other plant is asked for by what it replaces, as in Java.
        let fits = if vine { can_survive(shaped(plant, true, "bottom"), level, position) } else { can_survive(replaced, level, position) };
        if !can_be_replaced(replaced) || !fits {
            return;
        }
        let reach = random.next_int_bounded(longest);
        let length = ray(level, position, Direction::Down, reach) - 1;
        if length <= 2 {
            return;
        }
        for depth in 0..=length {
            let shape = if depth == 0 { "top" } else if depth == length { "bottom" } else { "middle" };
            set(level, random, relative(position, Direction::Down, depth), shaped(plant, vine, shape));
        }
    })
}

fn shaped(plant: calcite_data::BlockState, vine: bool, shape: &str) -> calcite_data::BlockState {
    if vine { crate::feature::blocks::with(plant, "shape", shape) } else { plant }
}
