use calcite_java::mth;

use super::moving::view_vector;
use super::physique::Physique;
use super::{Body, Place, X, Y, Z};
use crate::physics::horizontal_squared;

const LIFT: f64 = 0.75;
const DIVE_CONVERSION: f64 = -0.1;
const CLIMB_CONVERSION: f64 = 0.04;
const CLIMB_LIFT: f64 = 3.2;
const STEERING: f64 = 0.1;
const HORIZONTAL_DRAG: f32 = 0.99;
const VERTICAL_DRAG: f32 = 0.98;
const IMPACT_SCALE: f64 = 10.0;
const IMPACT_THRESHOLD: f64 = 3.0;
const FALL_ACCUMULATION_SPEED: f64 = -0.5;
const FALL_ACCUMULATION_CAP: f64 = 1.0;

impl Body {
    pub fn cap_gliding_fall(&mut self) {
        if self.delta[Y] > FALL_ACCUMULATION_SPEED && self.fall_distance > FALL_ACCUMULATION_CAP {
            self.fall_distance = FALL_ACCUMULATION_CAP;
        }
    }

    pub fn take_wall_impact(&mut self) -> Option<f32> {
        self.wall_impact.take()
    }

    pub(super) fn travel_fall_flying(&mut self, place: &Place, physique: &Physique) {
        let last_speed = horizontal_squared(self.delta).sqrt();
        self.delta = self.fall_flying_movement(physique);
        if let Some(factor) = physique.glide_factor {
            self.delta[X] *= factor;
            self.delta[Z] *= factor;
        }
        self.move_by(place, physique, self.delta);
        let new_speed = horizontal_squared(self.delta).sqrt();
        if self.horizontal_collision {
            let damage = ((last_speed - new_speed) * IMPACT_SCALE - IMPACT_THRESHOLD) as f32;
            if damage > 0.0 {
                self.wall_impact = Some(damage);
            }
        }
    }

    fn fall_flying_movement(&self, physique: &Physique) -> [f64; 3] {
        let [x_rot, y_rot] = [self.rotation[1], self.rotation[0]];
        let look = view_vector(x_rot, y_rot);
        let lean = x_rot * mth::DEG_TO_RAD;
        let look_horizontal = (look[X] * look[X] + look[Z] * look[Z]).sqrt();
        let mut movement = self.delta;
        let move_horizontal = horizontal_squared(movement).sqrt();
        let gravity = self.effective_gravity(physique);
        let lift = calcite_math::cos(f64::from(lean));
        let lift = lift * lift;
        movement[Y] += gravity * (-1.0 + lift * LIFT);
        if movement[Y] < 0.0 && look_horizontal > 0.0 {
            let convert = movement[Y] * DIVE_CONVERSION * lift;
            movement = [movement[X] + look[X] * convert / look_horizontal, movement[Y] + convert, movement[Z] + look[Z] * convert / look_horizontal];
        }
        if lean < 0.0 && look_horizontal > 0.0 {
            let convert = move_horizontal * -f64::from(mth::sin(f64::from(lean))) * CLIMB_CONVERSION;
            movement = [
                movement[X] - look[X] * convert / look_horizontal,
                movement[Y] + convert * CLIMB_LIFT,
                movement[Z] - look[Z] * convert / look_horizontal,
            ];
        }
        if look_horizontal > 0.0 {
            movement[X] += (look[X] / look_horizontal * move_horizontal - movement[X]) * STEERING;
            movement[Z] += (look[Z] / look_horizontal * move_horizontal - movement[Z]) * STEERING;
        }
        let horizontal = f64::from(HORIZONTAL_DRAG);
        [movement[X] * horizontal, movement[Y] * f64::from(VERTICAL_DRAG), movement[Z] * horizontal]
    }
}
