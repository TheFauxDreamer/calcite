use crate::aabb::Aabb;
use crate::blocks::collision_always_empty;
use crate::collisions::visit_block_collisions;
use crate::context::CollisionContext;
use crate::getter::{BlockGetter, CollisionGetter};
use crate::shape::{EPSILON, VoxelShape, collide_all};
use crate::vec::{horizontal_squared, length_squared};

const X: usize = 0;
const Y: usize = 1;
const Z: usize = 2;
const STEP_DOWN_PROBE: f32 = 1.0e-5;

pub type BorderShape<'a> = &'a dyn Fn(&Aabb) -> Option<VoxelShape>;

pub struct Mover<'a, G: CollisionGetter> {
    pub getter: G,
    pub context: &'a CollisionContext,
    pub area: Aabb,
    pub on_ground: bool,
    pub max_up_step: f32,
    pub support: Option<[i32; 3]>,
    pub entity_colliders: &'a [VoxelShape],
    pub border: Option<BorderShape<'a>>,
}

pub fn collide<G: CollisionGetter>(mover: &Mover<G>, movement: [f64; 3]) -> [f64; 3] {
    if held_by_support(mover, movement) {
        return [0.0; 3];
    }
    let area = mover.area;
    let step = if length_squared(movement) == 0.0 {
        movement
    } else {
        collide_with_shapes(movement, &area, &colliders(mover, &area.expand_towards(movement)))
    };
    let collided = [X, Y, Z].map(|axis| movement[axis] != step[axis]);
    let landed = collided[Y] && movement[Y] < 0.0;
    if mover.max_up_step > 0.0 && (landed || mover.on_ground) && (collided[X] || collided[Z]) {
        let grounded = if landed { area.moved([0.0, step[Y], 0.0]) } else { area };
        let mut reach = grounded.expand_towards([movement[X], f64::from(mover.max_up_step), movement[Z]]);
        if !landed {
            reach = reach.expand_towards([0.0, -f64::from(STEP_DOWN_PROBE), 0.0]);
        }
        let colliders = colliders(mover, &reach);
        for height in step_heights(&grounded, &colliders, mover.max_up_step, step[Y] as f32) {
            let stepped = collide_with_shapes([movement[X], f64::from(height), movement[Z]], &grounded, &colliders);
            if horizontal_squared(stepped) > horizontal_squared(step) {
                let to_ground = area.min[Y] - grounded.min[Y];
                return [stepped[X], stepped[Y] - to_ground, stepped[Z]];
            }
        }
    }
    step
}

fn held_by_support<G: CollisionGetter>(mover: &Mover<G>, movement: [f64; 3]) -> bool {
    if movement[X] != 0.0 || movement[Z] != 0.0 || !(movement[Y] <= -EPSILON) {
        return false;
    }
    let Some(pos) = mover.support else {
        return false;
    };
    let Some(chunk) = mover.getter.chunk_for_collisions(pos[0] >> 4, pos[2] >> 4) else {
        return false;
    };
    let state = chunk.block_state(pos);
    if collision_always_empty(state) {
        return false;
    }
    let shape = mover.context.collision_shape(state, &mover.getter, pos).moved_to_block(pos);
    shape.collide(Y, &mover.area, movement[Y]) == 0.0
}

fn colliders<G: CollisionGetter>(mover: &Mover<G>, area: &Aabb) -> Vec<VoxelShape> {
    let mut colliders = mover.entity_colliders.to_vec();
    if let Some(border) = mover.border.and_then(|border| border(area)) {
        colliders.push(border);
    }
    visit_block_collisions(mover.getter, mover.context, *area, |_, shape| colliders.push(shape));
    colliders
}

fn step_heights(area: &Aabb, colliders: &[VoxelShape], max_step: f32, skipped: f32) -> Vec<f32> {
    let mut heights: Vec<f32> = Vec::new();
    for collider in colliders {
        for coord in collider.coords(Y) {
            let relative = (coord - area.min[Y]) as f32;
            if relative < 0.0 || relative == skipped {
                continue;
            }
            if relative > max_step {
                break;
            }
            if !heights.iter().any(|known| known.to_bits() == relative.to_bits()) {
                heights.push(relative);
            }
        }
    }
    heights.sort_by(f32::total_cmp);
    heights
}

pub fn collide_with_shapes(movement: [f64; 3], area: &Aabb, shapes: &[VoxelShape]) -> [f64; 3] {
    if shapes.is_empty() {
        return movement;
    }
    let order = if movement[X].abs() < movement[Z].abs() { [Y, Z, X] } else { [Y, X, Z] };
    let mut resolved = [0.0; 3];
    for axis in order {
        if movement[axis] != 0.0 {
            resolved[axis] = collide_all(axis, &area.moved(resolved), shapes, movement[axis]);
        }
    }
    resolved
}
