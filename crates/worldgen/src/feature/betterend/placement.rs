//! World Weaver's placement modifiers and features (`de.ambertation.wover.feature`).

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use crate::biome::biome_name;
use crate::chunk::HeightmapKind;
use crate::feature::defs::{EveryLayerDef, FindInDirectionDef, ModifierDef, PlacedId, RandomPatchDef};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::placement::{bedrock, passes, place};
use crate::feature::survive::has;

/// `EveryLayer.modify`: each surface of a column between two heights, or each underside.
pub fn every_layer<L: LevelReader + ?Sized>(def: &EveryLayerDef, region: &L, [x, _, z]: [i32; 3], out: &mut Vec<[i32; 3]>) {
    let bottom = region.min_y().max(def.min);
    let mut start = region.height(HeightmapKind::MotionBlocking, x, z).min(def.max);
    while let Some(y) = next_layer(region, [x, start, z], bottom, def.top) {
        out.push([x, y, z]);
        start = y - 1;
    }
}

fn next_layer<L: LevelReader + ?Sized>(region: &L, [x, start, z]: [i32; 3], bottom: i32, top: bool) -> Option<i32> {
    let mut now = region.block([x, start, z]);
    for y in (bottom.saturating_add(1)..=start).rev() {
        let below = region.block([x, y - 1, z]);
        if top && is_free_or_fluid(now) && is_ground(below) {
            return Some(y);
        }
        if !top && is_free_or_fluid(below) && is_ground(now) {
            return Some(y - 1);
        }
        now = below;
    }
    None
}

fn is_ground(state: BlockState) -> bool {
    has(state, "wunder:surfaces/terrain") && state.block() != bedrock()
}

/// `BlockHelper.isFreeOrFluid`.
fn is_free_or_fluid(state: BlockState) -> bool {
    state.is_air() || state.is_liquid_block()
}

/// `FindInDirection.modify`.
pub fn find_in_direction<L: LevelReader + ?Sized>(
    def: &FindInDirectionDef,
    region: &L,
    random: &mut impl RandomSource,
    origin: [i32; 3],
    out: &mut Vec<[i32; 3]>,
) {
    if def.random_select {
        let picked = def.directions[random.next_int_between_inclusive(0, def.directions.len() as i32 - 1) as usize];
        out.extend(find_surface(def, region, origin, picked));
    } else {
        out.extend(def.directions.iter().filter_map(|&direction| find_surface(def, region, origin, direction)));
    }
}

/// How far a position can move without leaving its chunk.
fn room_in_chunk([x, _, z]: [i32; 3], direction: Direction) -> i32 {
    match direction {
        Direction::East => 15 - (x & 15),
        Direction::West => x & 15,
        Direction::South => 15 - (z & 15),
        Direction::North => z & 15,
        Direction::Up | Direction::Down => i32::MAX,
    }
}

/// `BlockHelper.findOnSurroundingSurface`: the last position before the surface, or behind the start when it is inside.
fn find_surface<L: LevelReader + ?Sized>(def: &FindInDirectionDef, region: &L, origin: [i32; 3], direction: Direction) -> Option<[i32; 3]> {
    let back = direction.opposite();
    let reach = def.distance.min(room_in_chunk(origin, direction));
    let behind = def.distance.min(room_in_chunk(origin, back));
    let mut position = origin;
    let mut found = None;
    for step in 0..reach {
        if def.surface.test(region, position) {
            found = if step == 0 {
                (0..behind).find_map(|_| {
                    position = back.relative(position);
                    (!def.surface.test(region, position)).then_some(position)
                })
            } else {
                Some(back.relative(position))
            };
            break;
        }
        position = direction.relative(position);
    }
    let step = direction.offset();
    found.map(|at| std::array::from_fn(|axis| at[axis] + step[axis] * def.offset))
}

/// `InBiome.shouldPlace`.
pub fn in_biome<L: LevelReader + ?Sized>(biomes: &[&str], negate: bool, region: &L, position: [i32; 3]) -> bool {
    negate != biomes.contains(&biome_name(region.biome(position)))
}

/// `ConditionFeature.place`.
pub fn condition<L: FeatureLevel>(
    (filter, pass, fail): (&ModifierDef, PlacedId, Option<PlacedId>),
    region: &mut L,
    random: &mut L::Random,
    origin: [i32; 3],
) -> bool {
    let chosen = if passes(filter, region, random, origin) { Some(pass) } else { fail };
    chosen.is_some_and(|placed| place(region, random, placed, origin, None))
}

/// `RandomPatchFeature.place`.
pub fn random_patch<L: FeatureLevel>(def: &RandomPatchDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let mut placed = false;
    for _ in 0..def.tries {
        let mut spread = |by: i32| random.next_int_bounded(by + 1) - random.next_int_bounded(by + 1);
        let position = [origin[0] + spread(def.xz_spread), origin[1] + spread(def.y_spread), origin[2] + spread(def.xz_spread)];
        placed |= place(region, random, def.feature, position, None);
    }
    placed
}
