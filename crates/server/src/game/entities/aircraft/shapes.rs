//! The boxes of wings and balloons, which are hit but never collided with.

use calcite_java::mth;

use super::vehicle;
use crate::game::entities::entity::Entity;
use crate::modded::aircraft::matrix::Matrix3;
use crate::physics::Aabb;

/// An angle as its packets round it, so both sides have the boxes in the same places.
fn quantized(angle: f32) -> f32 {
    (mth::floor(f64::from(angle * 256.0 / 360.0)).wrapping_mul(360)) as f32 / 256.0
}

/// `getAdditionalShapes`.
pub fn additional_shapes(entity: &Entity) -> Vec<Aabb> {
    let vehicle = vehicle(entity);
    let [yaw, pitch] = entity.body.rotation;
    let turn = Matrix3::turned([quantized(yaw), quantized(pitch), 0.0]);
    let at = entity.body.position;
    let area = |shape: &crate::modded::aircraft::data::Shape| {
        let center = turn.transform(shape.center).map(f64::from);
        let half = [shape.width, shape.height, shape.width].map(|size| f64::from(size) / 2.0);
        Aabb::new([0, 1, 2].map(|axis| center[axis] - half[axis] + at[axis]), [0, 1, 2].map(|axis| center[axis] + half[axis] + at[axis]))
    };
    vehicle.shapes.iter().map(area).collect()
}

/// The box around the aircraft and its wings, `getBoundingBoxForCulling`: what a player must reach to use it.
pub fn reach_box(entity: &Entity) -> Aabb {
    if super::state(entity).is_none() {
        return entity.bounding_box();
    }
    additional_shapes(entity).into_iter().fold(entity.bounding_box(), |around, shape| around.minmax(&shape))
}

/// `getShapes`.
pub fn shapes(entity: &Entity) -> Vec<Aabb> {
    let mut shapes = additional_shapes(entity);
    shapes.push(entity.bounding_box());
    shapes
}
