use calcite_data::Block;
use calcite_java::mth::{ceil_double as ceil, floor};
use calcite_physics::{BoxShape, CollisionContext, collision_shape};

use crate::physics::{Aabb, LevelView};
use crate::world::{Level, World};

const SURFACE_MARGIN: f64 = 0.001;
const LILY_PAD: &str = "minecraft:lily_pad";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    InWater,
    UnderWater,
    UnderFlowingWater,
    OnLand,
    InAir,
}

impl Status {
    pub fn under_water(self) -> bool {
        matches!(self, Status::UnderWater | Status::UnderFlowingWater)
    }
}

pub struct Surroundings {
    pub status: Status,
    pub water_level: f64,
    pub land_friction: Option<f32>,
}

fn water_height(level: &Level, pos: [i32; 3]) -> Option<f32> {
    let fluid = level.fluid(pos);
    fluid.kind().is_water().then(|| level.fluid_height(fluid, pos))
}

pub fn surroundings(world: &World, level: usize, area: &Aabb, delta: [f64; 3]) -> Surroundings {
    let place = &world.levels[level];
    if let Some(status) = under_water(place, area) {
        return Surroundings { status, water_level: area.max[1], land_friction: None };
    }
    let (in_water, water_level) = check_in_water(place, area);
    if in_water {
        return Surroundings { status: Status::InWater, water_level, land_friction: None };
    }
    let friction = ground_friction(world, level, area, delta);
    if friction > 0.0 {
        return Surroundings { status: Status::OnLand, water_level, land_friction: Some(friction) };
    }
    Surroundings { status: Status::InAir, water_level, land_friction: None }
}

fn under_water(level: &Level, area: &Aabb) -> Option<Status> {
    let max_y = area.max[1] + SURFACE_MARGIN;
    let mut under = false;
    for x in floor(area.min[0])..ceil(area.max[0]) {
        for y in floor(area.max[1])..ceil(max_y) {
            for z in floor(area.min[2])..ceil(area.max[2]) {
                let Some(height) = water_height(level, [x, y, z]) else {
                    continue;
                };
                if max_y < f64::from(y) + f64::from(height) {
                    if !level.fluid([x, y, z]).is_source() {
                        return Some(Status::UnderFlowingWater);
                    }
                    under = true;
                }
            }
        }
    }
    under.then_some(Status::UnderWater)
}

fn check_in_water(level: &Level, area: &Aabb) -> (bool, f64) {
    let mut in_water = false;
    let mut water_level = -f64::MAX;
    for x in floor(area.min[0])..ceil(area.max[0]) {
        for y in floor(area.min[1])..ceil(area.min[1] + SURFACE_MARGIN) {
            for z in floor(area.min[2])..ceil(area.max[2]) {
                let Some(height) = water_height(level, [x, y, z]) else {
                    continue;
                };
                let top = f64::from(y as f32 + height);
                water_level = water_level.max(top);
                in_water |= area.min[1] < top;
            }
        }
    }
    (in_water, water_level)
}

pub fn water_level_above(level: &Level, area: &Aabb, last_yd: f64) -> f32 {
    let (min_x, max_x) = (floor(area.min[0]), ceil(area.max[0]));
    let (min_y, max_y) = (floor(area.max[1]), ceil(area.max[1] - last_yd));
    let (min_z, max_z) = (floor(area.min[2]), ceil(area.max[2]));
    'layers: for y in min_y..max_y {
        let mut block_height: f32 = 0.0;
        let mut last = [min_x, y, min_z];
        for x in min_x..max_x {
            for z in min_z..max_z {
                last = [x, y, z];
                if let Some(height) = water_height(level, last) {
                    block_height = block_height.max(height);
                }
                if block_height >= 1.0 {
                    continue 'layers;
                }
            }
        }
        if block_height < 1.0 {
            return last[1] as f32 + block_height;
        }
    }
    (max_y + 1) as f32
}

fn ground_friction(world: &World, level: usize, area: &Aabb, delta: [f64; 3]) -> f32 {
    let probe = Aabb::new([area.min[0], area.min[1] - SURFACE_MARGIN, area.min[2]], [area.max[0], area.min[1], area.max[2]]);
    let (x0, x1) = (floor(probe.min[0]) - 1, ceil(probe.max[0]) + 1);
    let (y0, y1) = (floor(probe.min[1]) - 1, ceil(probe.max[1]) + 1);
    let (z0, z1) = (floor(probe.min[2]) - 1, ceil(probe.max[2]) + 1);
    let boat = BoxShape::new(probe);
    let view = LevelView { world, level };
    let context = CollisionContext::empty();
    let lily_pad = Block::from_name(LILY_PAD);
    let mut friction: f32 = 0.0;
    let mut count = 0;
    for x in x0..x1 {
        for z in z0..z1 {
            let edges = i32::from(x == x0 || x == x1 - 1) + i32::from(z == z0 || z == z1 - 1);
            if edges == 2 {
                continue;
            }
            for y in y0..y1 {
                if edges > 0 && (y == y0 || y == y1 - 1) {
                    continue;
                }
                let state = world.block_state(level, [x, y, z]);
                if Some(state.block()) == lily_pad {
                    continue;
                }
                let shape = collision_shape(state, &view, [x, y, z], &context).moved_to_block([x, y, z]);
                if !shape.is_empty() && boat.overlaps(&shape) {
                    friction += crate::modded::aether::friction(state, delta);
                    count += 1;
                }
            }
        }
    }
    friction / count as f32
}
