use calcite_data::tags;
use calcite_physics::CollisionContext;

use super::entity::{Behavior, Entity};
use crate::physics::{self, Aabb, Dimensions, block_floor_height, no_collision_for};
use crate::world::World;
use crate::world::interaction::within_bounds;

const BLOCK_REGISTRY: &str = "minecraft:block";
const PORTALS: &str = "minecraft:portals";
const BORDER_MARGIN: f32 = 1.0e-5;
const SMALL_SIZE: f32 = 4.0;
const QUARTER_TURN: f64 = 90.0;
const STEED_JUMP_LIMIT: f64 = 0.75;
const STEPS: [[i32; 2]; 4] = [[0, 1], [-1, 0], [0, -1], [1, 0]];

pub struct Alighting<'a, P> {
    pub position: [f64; 3],
    pub yaw: f32,
    pub size: Dimensions,
    pub poses: &'a [(P, Dimensions)],
    pub right_handed: bool,
    pub player: bool,
    pub context: CollisionContext,
}

pub struct Dismounted<P> {
    pub position: [f64; 3],
    pub pose: Option<P>,
}

pub fn dismount_location<P: Copy>(world: &World, level: usize, vehicle: Option<&Entity>, rider: &Alighting<P>) -> Dismounted<P> {
    match vehicle {
        Some(vehicle) if !vehicle.removed && !in_portal(world, level, vehicle) => location_for_passenger(world, level, vehicle, rider),
        _ => Dismounted { position: free_position(world, level, vehicle, rider), pose: None },
    }
}

fn in_portal(world: &World, level: usize, vehicle: &Entity) -> bool {
    let state = world.block_state(level, vehicle.body.block_position());
    tags().get(BLOCK_REGISTRY, PORTALS).is_some_and(|blocks| blocks.contains(&u32::from(state.block().id())))
}

fn free_position<P>(world: &World, level: usize, vehicle: Option<&Entity>, rider: &Alighting<P>) -> [f64; 3] {
    let [x, y, z] = rider.position;
    let vehicle_y = vehicle.map_or(y, |vehicle| vehicle.body.position[1]);
    let target = [x, y.max(vehicle_y), z];
    let Dimensions { width, height, .. } = rider.size;
    if width > SMALL_SIZE || height > SMALL_SIZE {
        return target;
    }
    let half_height = f64::from(height) / 2.0;
    let center = [target[0], target[1] + half_height, target[2]];
    let half_width = f64::from(width) / 2.0;
    let allowed = Aabb::new(
        [center[0] - half_width, center[1] - half_height, center[2] - half_width],
        [center[0] + half_width, center[1] + half_height, center[2] + half_width],
    );
    let size = [f64::from(width), f64::from(height), f64::from(width)];
    physics::free_position(&world.levels[level], &rider.context, &allowed, center, size)
        .map_or(target, |[x, y, z]| [x, y - half_height, z])
}

fn location_for_passenger<P: Copy>(world: &World, level: usize, vehicle: &Entity, rider: &Alighting<P>) -> Dismounted<P> {
    if super::mob::aether::swet::drops_rider(vehicle) {
        return Dismounted { position: vehicle.body.position, pose: None };
    }
    if super::mob::equine::equine(vehicle).is_some() {
        return steed_location(world, level, vehicle, rider);
    }
    if super::mob::nether::is_strider(vehicle) {
        return super::mob::nether::strider_dismount_location(world, level, vehicle, rider);
    }
    if super::mob::is_happy_ghast(vehicle) {
        let [x, _, z] = vehicle.body.position;
        return Dismounted { position: [x, vehicle.bounding_box().max[1], z], pose: None };
    }
    if super::aether::parachute::is_parachute(vehicle) {
        return super::aether::parachute::dismount_location(world, level, vehicle, rider);
    }
    if super::sit::is_seat(vehicle)
        && let Some(landing) = super::sit::dismount_location(world, level, vehicle, rider)
    {
        return landing;
    }
    let animal = matches!(&vehicle.behavior, Behavior::Mob(mob) if mob.kind.animal().is_some());
    if animal && let Some(landing) = animal_location(world, level, vehicle, rider) {
        return landing;
    }
    if super::minecart::state(vehicle).is_some() {
        return super::minecart::dismount_location(world, level, vehicle, rider);
    }
    if super::aircraft::state(vehicle).is_some() && let Some(landing) = super::aircraft::dismount_location(world, level, vehicle, rider) {
        return landing;
    }
    if super::boat::state(vehicle).is_some() && let Some(landing) = super::boat::dismount_location(world, level, vehicle, rider) {
        return landing;
    }
    let [x, _, z] = vehicle.body.position;
    let top = vehicle.bounding_box().max[1];
    Dismounted { position: [x, top, z], pose: None }
}

fn animal_location<P: Copy>(world: &World, level: usize, vehicle: &Entity, rider: &Alighting<P>) -> Option<Dismounted<P>> {
    let forward = (((f64::from(vehicle.body.rotation[0]) / QUARTER_TURN + 0.5).floor() as i32) & 3) as usize;
    let [x, y, z] = vehicle.body.block_position();
    for &(pose, size) in rider.poses {
        for [dx, dz] in offsets(forward) {
            let block = [x + dx, y, z + dz];
            let floor = block_floor_height(world, level, block);
            if floor.is_infinite() || floor >= 1.0 {
                continue;
            }
            let location = [f64::from(block[0]) + 0.5, f64::from(block[1]) + floor, f64::from(block[2]) + 0.5];
            if can_dismount_to(world, level, &rider.context, size.area(location)) {
                return Some(Dismounted { position: location, pose: Some(pose) });
            }
        }
    }
    None
}

fn steed_location<P: Copy>(world: &World, level: usize, vehicle: &Entity, rider: &Alighting<P>) -> Dismounted<P> {
    let width = f64::from(vehicle.size().width);
    for turn in [rider_side(rider.right_handed), rider_side(!rider.right_handed)] {
        let direction = super::boat::escape_vector(width, f64::from(rider.size.width), vehicle.body.rotation[0] + turn);
        if let Some(landing) = steed_location_toward(world, level, vehicle, rider, direction) {
            return landing;
        }
    }
    Dismounted { position: vehicle.body.position, pose: None }
}

fn rider_side(right: bool) -> f32 {
    if right { QUARTER_TURN as f32 } else { -QUARTER_TURN as f32 }
}

fn steed_location_toward<P: Copy>(world: &World, level: usize, vehicle: &Entity, rider: &Alighting<P>, [dx, _, dz]: [f64; 3]) -> Option<Dismounted<P>> {
    let bounds = vehicle.bounding_box();
    let (target_x, target_y, target_z) = (vehicle.body.position[0] + dx, bounds.min[1], vehicle.body.position[2] + dz);
    let jump_limit = bounds.max[1] + STEED_JUMP_LIMIT;
    for &(pose, size) in rider.poses {
        let mut block = [calcite_java::mth::floor(target_x), calcite_java::mth::floor(target_y), calcite_java::mth::floor(target_z)];
        loop {
            let floor = block_floor_height(world, level, block);
            if f64::from(block[1]) + floor > jump_limit {
                break;
            }
            if !floor.is_infinite() && floor < 1.0 {
                let location = [target_x, f64::from(block[1]) + floor, target_z];
                if can_dismount_to(world, level, &rider.context, size.area(location)) {
                    return Some(Dismounted { position: location, pose: Some(pose) });
                }
            }
            block[1] += 1;
            if f64::from(block[1]) >= jump_limit {
                break;
            }
        }
    }
    None
}

pub(super) fn offsets(forward: usize) -> [[i32; 2]; 8] {
    let step = |turns: usize| STEPS[(forward + turns) & 3];
    let ([fx, fz], [rx, rz], [bx, bz], [lx, lz]) = (step(0), step(1), step(2), step(3));
    [[rx, rz], [lx, lz], [bx + rx, bz + rz], [bx + lx, bz + lz], [fx + rx, fz + rz], [fx + lx, fz + lz], [bx, bz], [fx, fz]]
}

pub(in crate::game) fn can_dismount_to(world: &World, level: usize, context: &CollisionContext, area: Aabb) -> bool {
    let border = &world.levels[level].border;
    let margin = f64::from(BORDER_MARGIN);
    no_collision_for(world, level, area, context)
        && within_bounds(border, area.min[0], area.min[2])
        && within_bounds(border, area.max[0] - margin, area.max[2] - margin)
}
