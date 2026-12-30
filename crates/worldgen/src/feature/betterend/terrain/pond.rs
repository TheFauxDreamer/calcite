use std::sync::LazyLock;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::known;
use super::super::maths::{between, length_2d_double};
use super::named;
use crate::chunk::HeightmapKind;
use crate::feature::level::{FeatureLevel, LevelReader, PosKind};
use crate::feature::traits::{FluidKind, fluid};
use crate::noise::OpenSimplexNoise;

static NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(6114));

const SMALLEST: i32 = 3;
const LARGEST: i32 = 10;
const DRY_RIM: i32 = 3;
const FARTHEST: i32 = 16;
const FLAT: i32 = 2;
const UNEVEN: i32 = 3;
const ABOVE_FLOOR: i32 = 5;
const DEPTHS: [i32; 2] = [4, 7];
const SHALLOW: i32 = 2;
const THICKEST: i32 = 24;
const NEAR: [[i32; 2]; 4] = [[4, 0], [-4, 0], [0, 4], [0, -4]];
const AROUND: [[i32; 2]; 8] = [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [1, -1], [-1, 1], [-1, -1]];

fn top_of<L: LevelReader>(level: &L, x: i32, z: i32) -> i32 {
    level.height(HeightmapKind::WorldSurfaceWg, x, z) - 1
}

pub fn pond_with_waterfall<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let [center_x, center_z] = [origin[0] + 8, origin[2] + 8];
    let top = top_of(level, center_x, center_z);
    if top <= level.min_y() + ABOVE_FLOOR {
        return false;
    }
    let heights = NEAR.map(|[dx, dz]| top_of(level, center_x + dx, center_z + dz));
    let highest = heights.iter().fold(top, |a, &b| a.max(b));
    let lowest = heights.iter().fold(top, |a, &b| a.min(b));
    if highest - lowest > UNEVEN {
        return false;
    }
    let radius = LARGEST.min(plateau(level, [center_x, top, center_z]) - DRY_RIM);
    if radius < SMALLEST {
        return false;
    }
    let drawn = between(DEPTHS[0], DEPTHS[1], random);
    let deepest = thickness(level, [center_x, top, center_z]) - 3;
    let depth = if deepest >= DEPTHS[0] { drawn.min(deepest) } else { SHALLOW };
    for x in center_x - radius..=center_x + radius {
        for z in center_z - radius..=center_z + radius {
            let out = length_2d_double(f64::from(x - center_x), f64::from(z - center_z));
            let edge = f64::from(radius) + NOISE.eval_2d(f64::from(x) * 0.2, f64::from(z) * 0.2) * 1.5;
            if out > edge || (top_of(level, x, z) - top).abs() > FLAT {
                continue;
            }
            let depth = (f64::from(depth) * (edge - out) / edge + 0.5).floor() as i32;
            if depth >= 1 {
                bowl(level, random, [x, top, z], depth);
            }
        }
    }
    let mut sides = [Direction::North, Direction::South, Direction::East, Direction::West];
    for last in (1..sides.len()).rev() {
        sides.swap(last, random.next_int_bounded(last as i32 + 1) as usize);
    }
    let waterfalls = 1 + random.next_int_bounded(2);
    let mut made = 0;
    for side in sides {
        if made < waterfalls && spill(level, random, [center_x, top, center_z], side, radius) {
            made += 1;
        }
    }
    true
}

fn bowl<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, top, z]: [i32; 3], depth: i32) {
    let end_stone = known().end_stone;
    let floor = top - depth;
    let bed = if depth == 1 { known().end_moss.default_state() } else { end_stone };
    set(level, random, [x, floor, z], bed);
    set(level, random, [x, floor - 1, z], end_stone);
    for y in floor + 1..top {
        let position = [x, y, z];
        set(level, random, position, named("minecraft:water"));
        level.mark_for_post_processing(position, PosKind::Fixed);
        level.schedule_fluid_tick(position, FluidKind::Water, 0);
    }
    set(level, random, [x, top, z], BlockState::AIR);
}

/// How far the ground stays level around the pond.
fn plateau<L: LevelReader>(level: &L, [x, top, z]: [i32; 3]) -> i32 {
    let is_level = |radius: &i32| AROUND.iter().all(|[dx, dz]| (top_of(level, x + dx * radius, z + dz * radius) - top).abs() <= FLAT);
    (1..=FARTHEST).take_while(is_level).last().unwrap_or(0)
}

fn thickness<L: LevelReader>(level: &L, [x, top, z]: [i32; 3]) -> i32 {
    let is_ground = |depth: &i32| {
        let y = top - depth;
        let state = level.block([x, y, z]);
        y > level.min_y() && !state.is_air() && fluid(state).is_empty()
    };
    (0..THICKEST).take_while(is_ground).count() as i32
}

/// Cuts a way out through the rim, for the water to run down.
fn spill<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, top, z]: [i32; 3], side: Direction, radius: i32) -> bool {
    let [dx, _, dz] = side.offset();
    let mut carved = false;
    for out in (radius - 2).max(1)..=radius + 2 * DRY_RIM {
        for y in top - 2..=top + 1 {
            let position = [x + dx * out, y, z + dz * out];
            let state = level.block(position);
            if !state.is_air() && fluid(state).is_empty() {
                set(level, random, position, BlockState::AIR);
                carved = true;
            }
        }
    }
    carved
}
