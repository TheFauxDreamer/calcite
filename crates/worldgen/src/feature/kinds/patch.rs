use calcite_data::{BlockState, Direction};
use calcite_physics::SupportType;
use calcite_random::RandomSource;

use crate::chunk::HeightmapKind;
use crate::feature::blocks::{block, flag, offset, with_flag};
use crate::feature::defs::{PatchDef, RootSystemDef};
use crate::feature::java_set::PosSet;
use crate::feature::placement::place as place_placed;
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::survive::can_survive;
use crate::feature::traits::is_solid;

const UPDATE_CLIENTS: u32 = 2;
const EXPOSED: [Direction; 5] = [Direction::North, Direction::East, Direction::South, Direction::West, Direction::Down];
const CORNERS: [Direction; 4] = [Direction::South, Direction::West, Direction::North, Direction::East];

pub fn place_patch<L: FeatureLevel>(def: &PatchDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let x_radius = def.xz_radius.sample(random) + 1;
    let z_radius = def.xz_radius.sample(random) + 1;
    let mut surface = ground_patch(def, region, random, origin, x_radius, z_radius);
    if def.waterlogged {
        let mut water = PosSet::default();
        for position in surface.iter() {
            let exposed = EXPOSED.iter().any(|direction| {
                let neighbor = direction.relative(position);
                !region.face_sturdy(region.block(neighbor), neighbor, direction.opposite(), SupportType::Full)
            });
            if !exposed {
                water.insert(position);
            }
        }
        for position in water.iter() {
            region.set_block(random, position, block("minecraft:water").default_state(), UPDATE_CLIENTS);
        }
        surface = water;
    }
    for position in surface.to_vec() {
        if def.vegetation_chance > 0.0 && random.next_float() < def.vegetation_chance {
            vegetation(def, region, random, position);
        }
    }
    !surface.is_empty()
}

fn vegetation<L: FeatureLevel>(def: &PatchDef, region: &mut L, random: &mut L::Random, position: [i32; 3]) {
    let outwards = if def.ceiling { Direction::Down } else { Direction::Up };
    if !def.waterlogged {
        place_placed(region, random, def.vegetation, outwards.relative(position), None);
        return;
    }
    if place_placed(region, random, def.vegetation, outwards.relative(offset(position, 0, -1, 0)), None) {
        let placed = region.block(position);
        if placed.block().property("waterlogged").is_some() && !flag(placed, "waterlogged") {
            region.set_block(random, position, with_flag(placed, "waterlogged", true), UPDATE_CLIENTS);
        }
    }
}

fn ground_patch<L: FeatureLevel>(def: &PatchDef, region: &mut L, random: &mut L::Random, origin: [i32; 3], x_radius: i32, z_radius: i32) -> PosSet {
    let inwards = if def.ceiling { Direction::Up } else { Direction::Down };
    let outwards = inwards.opposite();
    let mut surface = PosSet::default();
    for dx in -x_radius..=x_radius {
        let x_edge = dx == -x_radius || dx == x_radius;
        for dz in -z_radius..=z_radius {
            let z_edge = dz == -z_radius || dz == z_radius;
            let corner = x_edge && z_edge;
            let edge_only = (x_edge || z_edge) && !corner;
            if corner || edge_only && (def.extra_edge == 0.0 || random.next_float() > def.extra_edge) {
                continue;
            }
            let mut position = offset(origin, dx, 0, dz);
            let mut steps = 0;
            while region.block(position).is_air() && steps < def.vertical_range {
                position = inwards.relative(position);
                steps += 1;
            }
            steps = 0;
            while !region.block(position).is_air() && steps < def.vertical_range {
                position = outwards.relative(position);
                steps += 1;
            }
            let below = inwards.relative(position);
            if region.is_empty_block(position) && region.face_sturdy(region.block(below), below, outwards, SupportType::Full) {
                let sampled = def.depth.sample(random);
                let extra = def.extra_bottom > 0.0 && random.next_float() < def.extra_bottom;
                let depth = sampled + i32::from(extra);
                let exposed = def.only_in_caves && is_exposed(def, region, below, depth);
                if !exposed && place_ground(def, region, random, below, depth, inwards) {
                    surface.insert(below);
                }
            }
        }
    }
    surface
}

/// `CaveVegetationPatchFeature.isExposed`: whether the ground is the land's own surface.
fn is_exposed<L: LevelReader>(def: &PatchDef, region: &L, [x, y, z]: [i32; 3], depth: i32) -> bool {
    let top = if def.ceiling { y + depth.max(1) - 1 } else { y };
    region.height(HeightmapKind::OceanFloorWg, x, z) <= top + 1
}

fn place_ground<L: FeatureLevel>(def: &PatchDef, region: &mut L, random: &mut L::Random, start: [i32; 3], depth: i32, inwards: Direction) -> bool {
    let mut position = start;
    for index in 0..depth {
        let state = def.ground.state(region, random, position);
        let below = region.block(position);
        if state.block() != below.block() {
            if !def.replaceable.contains(below) {
                return index != 0;
            }
            region.set_block(random, position, state, UPDATE_CLIENTS);
            position = inwards.relative(position);
        }
    }
    true
}

fn allowed_space(state: BlockState, region_fluid_water: bool, above_origin: i32, allowed_water: i32) -> bool {
    state.is_air() || above_origin < allowed_water && region_fluid_water
}

fn space_for_tree<L: LevelReader>(def: &RootSystemDef, region: &L, position: [i32; 3]) -> bool {
    for index in 1..=def.tree_space {
        let at = offset(position, 0, index, 0);
        if !allowed_space(region.block(at), region.fluid(at).is_water(), index, def.water_allowed) {
            return false;
        }
    }
    if def.level_distance > 0 {
        for direction in CORNERS {
            let [dx, _, dz] = direction.offset();
            let corner = offset(position, dx * def.level_distance, 0, dz * def.level_distance);
            let below = region.block(offset(corner, 0, -def.level_deviation, 0));
            let above = region.block(offset(corner, 0, def.level_deviation, 0));
            if below.is_air() || !above.is_air() {
                return false;
            }
        }
    }
    true
}

pub fn place_root_system<L: FeatureLevel>(def: &RootSystemDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if !region.block(origin).is_air() {
        return false;
    }
    let mut working = origin;
    if dirt_and_tree(def, region, random, &mut working, origin) {
        hanging_roots(def, region, random, origin);
    }
    true
}

fn dirt_and_tree<L: FeatureLevel>(def: &RootSystemDef, region: &mut L, random: &mut L::Random, working: &mut [i32; 3], origin: [i32; 3]) -> bool {
    for y in 0..def.column_max {
        working[1] += 1;
        if region.height(HeightmapKind::WorldSurface, working[0], working[2]) < working[1] {
            return false;
        }
        if def.allowed.test(region, *working) && space_for_tree(def, region, *working) {
            let below = offset(*working, 0, -1, 0);
            if region.fluid(below).is_lava() || !is_solid(region.block(below)) {
                return false;
            }
            if place_placed(region, random, def.tree, *working, None) {
                for dirt_y in origin[1]..origin[1] + y {
                    rooted_dirt(def, region, random, [origin[0], dirt_y, origin[2]]);
                }
                return true;
            }
        }
    }
    false
}

fn spread(random: &mut impl RandomSource, radius: i32) -> i32 {
    random.next_int_bounded(radius) - random.next_int_bounded(radius)
}

fn rooted_dirt<L: FeatureLevel>(def: &RootSystemDef, region: &mut L, random: &mut L::Random, center: [i32; 3]) {
    for _ in 0..def.root_attempts {
        let dx = spread(random, def.root_radius);
        let dz = spread(random, def.root_radius);
        let position = offset(center, dx, 0, dz);
        if def.root_replaceable.contains(region.block(position)) {
            let state = def.roots.state(region, random, position);
            region.set_block(random, position, state, UPDATE_CLIENTS);
        }
    }
}

fn hanging_roots<L: FeatureLevel>(def: &RootSystemDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) {
    for _ in 0..def.hanging_attempts {
        let dx = spread(random, def.hanging_radius);
        let dy = spread(random, def.hanging_span);
        let dz = spread(random, def.hanging_radius);
        let position = offset(origin, dx, dy, dz);
        if !region.is_empty_block(position) {
            continue;
        }
        let state = def.hanging.state(region, random, position);
        if can_survive(state, region, position) && region.face_sturdy(region.block(offset(position, 0, 1, 0)), position, Direction::Down, SupportType::Full) {
            region.set_block(random, position, state, UPDATE_CLIENTS);
        }
    }
}
