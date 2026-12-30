use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::is_end_stone;
use crate::feature::blocks::{above, below, offset, with, with_flag};
use crate::feature::defs::{FeatureId, FloatDef, IntDef, PredicateDef, ProviderDef};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::traits::can_be_replaced;

const SEARCH_RANGE: i32 = 32;

pub struct StalactiteDef {
    pub ceiling: bool,
    pub block: ProviderDef,
    pub allowed_ground: PredicateDef,
}

pub fn stalactite<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], def: &StalactiteDef) -> bool {
    let ground = if def.ceiling { above(position) } else { below(position) };
    if !def.allowed_ground.test(level, ground) || level.has_structure_references(ground) {
        return false;
    }
    let step = if def.ceiling { -1 } else { 1 };
    let at = |distance: i32| offset(position, 0, distance * step, 0);
    let mut height = random.next_int_bounded(16);
    // Whether it reaches the other side, as a column.
    let mut joined = false;
    for distance in 1..=height {
        let state = level.block(at(distance));
        if !can_be_replaced(state) {
            joined = is_end_stone(state);
            height = distance;
            break;
        }
    }
    if !joined && height > 7 {
        height = random.next_int_bounded(8);
    }
    let center = height as f32 * 0.5;
    for index in 0..height {
        let position = at(index);
        let from_center = index as f32 - center;
        let size = if joined { ((from_center.abs() + 1.0) as i32).clamp(1, 7) } else { height - index - 1 };
        let wet = !level.fluid(position).is_empty();
        let is_floor = if !joined {
            !def.ceiling
        } else if def.ceiling {
            from_center > 0.0
        } else {
            from_center < 0.0
        };
        let state = with(def.block.state(level, random, position), "size", &size.to_string());
        set(level, random, position, with_flag(with_flag(state, "waterlogged", wet), "is_floor", is_floor));
    }
    true
}

pub struct StalactiteClusterDef {
    pub radius: IntDef,
    pub density: FloatDef,
    pub pair_chance: f32,
    pub floor: FeatureId,
    pub ceiling: FeatureId,
}

pub fn stalactite_cluster<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], def: &StalactiteClusterDef) -> bool {
    let radius = def.radius.sample(random).max(1);
    let density = def.density.sample(random);
    let mut placed = false;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let squared = dx * dx + dz * dz;
            let column = offset(origin, dx, 0, dz);
            if squared > radius * radius || [0, 2].iter().any(|&axis| column[axis] >> 4 != origin[axis] >> 4) {
                continue;
            }
            let out = f64::from(squared).sqrt() / f64::from(radius);
            if random.next_float() >= density * (1.0 - out * out) as f32 {
                continue;
            }
            let floor = surface(level, column, -1);
            let ceiling = surface(level, column, 1);
            if let Some(floor) = floor {
                placed |= level.place_feature(random, def.floor, floor);
            }
            if let Some(ceiling) = ceiling
                && random.next_float() < def.pair_chance
            {
                placed |= level.place_feature(random, def.ceiling, ceiling);
            }
        }
    }
    placed
}

/// The last open block before end stone, up or down from here.
fn surface<L: LevelReader>(level: &L, column: [i32; 3], step: i32) -> Option<[i32; 3]> {
    let hit = (0..=SEARCH_RANGE).find(|distance| !level.block(offset(column, 0, distance * step, 0)).is_air())?;
    is_end_stone(level.block(offset(column, 0, hit * step, 0))).then(|| offset(column, 0, (hit - 1) * step, 0))
}
