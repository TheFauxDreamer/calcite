use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::is_out_of_bounds;
use crate::feature::blocks::{above, block, offset, relative, tag, with_flag};
use crate::feature::defs::{BlockSet, FeatureId, FloatDef, ProviderDef};
use crate::feature::level::FeatureLevel;

const UPDATE_ALL: u32 = 3;
const ISLAND_LAYERS: i32 = 3;
const SIDES: [Direction; 4] = [Direction::North, Direction::South, Direction::West, Direction::East];
const CANNOT_REPLACE: &str = "minecraft:features_cannot_replace";

pub struct AercloudDef {
    pub bounds: i32,
    pub blocks: ProviderDef,
}

pub struct AetherLakeDef {
    pub fluid: ProviderDef,
    pub top: ProviderDef,
}

pub struct ShelfDef {
    pub block: ProviderDef,
    pub radius: FloatDef,
    pub y_range: [i32; 2],
    pub valid: BlockSet,
}

pub fn can_replace(state: BlockState) -> bool {
    !tag(CANNOT_REPLACE).contains(state.block())
}

pub fn aercloud<L: FeatureLevel>(def: &AercloudDef, level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let northward = random.next_boolean();
    let dx = -random.next_int_bounded(8);
    let dz = if northward { 8 } else { 0 } - random.next_int_bounded(8);
    let mut corner = offset(origin, dx, 0, dz);
    let state = def.blocks.state(level, random, corner);
    for _ in 0..def.bounds {
        let dx = random.next_int_bounded(2);
        let dy = if random.next_boolean() { random.next_int_bounded(3) - 1 } else { 0 };
        let dz = random.next_int_bounded(2);
        corner = offset(corner, dx, dy, if northward { -dz } else { dz });
        let mut x = 0;
        while x < random.next_int_bounded(2) + 3 {
            let mut y = 0;
            while y < random.next_int_bounded(1) + 2 {
                let mut z = 0;
                while z < random.next_int_bounded(2) + 3 {
                    let position = offset(corner, x, y, z);
                    if level.is_empty_block(position) && x + y + z < 4 + random.next_int_bounded(2) {
                        level.set_block(random, position, state, UPDATE_ALL);
                    }
                    z += 1;
                }
                y += 1;
            }
            x += 1;
        }
    }
    true
}

pub fn shelf<L: FeatureLevel>(def: &ShelfDef, level: &mut L, random: &mut L::Random, [origin_x, _, origin_z]: [i32; 3]) -> bool {
    for x in origin_x..origin_x + 16 {
        for z in origin_z..origin_z + 16 {
            for y in def.y_range[0]..def.y_range[1] {
                let position = [x, y, z];
                if level.block(position).is_air() && def.valid.contains(level.block(above(position))) && level.block(offset(position, 0, 2, 0)).is_air() {
                    let radius = def.radius.sample(random);
                    disk(&def.block, level, random, position, radius);
                    break;
                }
            }
        }
    }
    true
}

fn disk<L: FeatureLevel>(provider: &ProviderDef, level: &mut L, random: &mut L::Random, center: [i32; 3], radius: f32) {
    let mut place = |position: [i32; 3]| {
        if level.block(position).is_air() {
            let state = provider.state(level, random, position);
            level.set_block(random, position, state, 2);
        }
    };
    place(center);
    let mut z = 0;
    while (z as f32) < radius {
        let mut x = 0;
        while (x as f32) < radius {
            if (x * x + z * z) as f32 <= radius * radius {
                for [dx, dz] in [[x, z], [-x, -z], [-z, x], [z, -x]] {
                    place(offset(center, dx, 0, dz));
                }
            }
            x += 1;
        }
        z += 1;
    }
}

/// The surface rule's top block is the island's own grass, so asking `AetherSurfaceRules` for it changes nothing here.
pub fn crystal_island<L: FeatureLevel>(tree: FeatureId, level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if !level.place_feature(random, tree, above(origin)) {
        return false;
    }
    let double_drops = |name: &str| with_flag(block(name).default_state(), "double_drops", true);
    let [grass, holystone] = [double_drops("aether:aether_grass_block"), double_drops("aether:holystone")];
    let center = level.generating_center();
    for layer in 0..ISLAND_LAYERS {
        let state = if layer == 0 { grass } else { holystone };
        let middle = offset(origin, 0, -layer, 0);
        let mut place = |position: [i32; 3]| {
            if center.is_none_or(|center| !is_out_of_bounds(position, center)) {
                level.set_block(random, position, state, UPDATE_ALL);
            }
        };
        place(middle);
        for side in SIDES {
            let next = side.relative(middle);
            place(next);
            if layer != ISLAND_LAYERS - 1 {
                place(relative(middle, side, 2));
                place(side.clockwise().relative(next));
            }
        }
    }
    true
}
