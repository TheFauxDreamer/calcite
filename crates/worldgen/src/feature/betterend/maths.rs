//! BCLib's `MHelper`, and the parts of JOML its features use.

use calcite_data::Direction;
use calcite_java::mth;
use calcite_math::{cos, cos_from_sin, sin};
use calcite_random::RandomSource;

pub type Vec3 = [f32; 3];

pub const TAU: f32 = std::f32::consts::TAU;
/// `BlocksHelper.HORIZONTAL`.
pub const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

/// `MHelper.randRange` of ints, both ends included.
pub fn between(min: i32, max: i32, random: &mut impl RandomSource) -> i32 {
    min + random.next_int_bounded(max - min + 1)
}

pub fn float_between(min: f32, max: f32, random: &mut impl RandomSource) -> f32 {
    min + random.next_float() * (max - min)
}

pub fn double_between(min: f64, max: f64, random: &mut impl RandomSource) -> f64 {
    min + random.next_double() * (max - min)
}

/// `MHelper.floor`, which is one too low for a negative whole number.
pub fn floor(x: f64) -> i32 {
    if x < 0.0 { (x - 1.0) as i32 } else { x as i32 }
}

/// `MHelper.getSeed` of a column.
pub fn column_seed(seed: i32, x: i32, z: i32) -> i32 {
    crate::material::wover::hash([x, z, 0], seed)
}

pub fn min(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

pub fn max(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

pub fn length_squared([x, y, z]: Vec3) -> f32 {
    x * x + y * y + z * z
}

pub fn length(vector: Vec3) -> f32 {
    f64::from(length_squared(vector)).sqrt() as f32
}

pub fn length_2d(x: f32, y: f32) -> f32 {
    f64::from(x * x + y * y).sqrt() as f32
}

pub fn length_2d_double(x: f64, y: f64) -> f64 {
    (x * x + y * y).sqrt()
}

pub fn dot([x1, y1, z1]: Vec3, [x2, y2, z2]: Vec3) -> f32 {
    x1 * x2 + y1 * y2 + z1 * z2
}

pub fn dot_2d(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    x1 * x2 + y1 * y2
}

pub fn lerp(delta: f32, from: f32, to: f32) -> f32 {
    from + delta * (to - from)
}

pub fn float_sin(angle: f32) -> f32 {
    sin(f64::from(angle)) as f32
}

pub fn float_cos(angle: f32) -> f32 {
    cos(f64::from(angle)) as f32
}

/// `MHelper.shuffle`, which swaps every place with any place.
pub fn shuffle<T>(items: &mut [T], random: &mut impl RandomSource) {
    for at in 0..items.len() {
        let other = random.next_int_bounded(items.len() as i32) as usize;
        items.swap(at, other);
    }
}

pub fn random_horizontal(random: &mut impl RandomSource) -> Direction {
    HORIZONTAL[random.next_int_bounded(4) as usize]
}

/// `MHelper.randomHorizontal`, a vector.
pub fn random_flat_vector(random: &mut impl RandomSource) -> Vec3 {
    let angle = float_between(0.0, TAU, random);
    [float_sin(angle), 0.0, float_cos(angle)]
}

/// `MutableBlockPos.set` of doubles.
pub fn block_pos(position: [f64; 3]) -> [i32; 3] {
    position.map(mth::floor)
}

/// The block a float offset from a position is in; the sum is a float's, as in Java.
pub fn block_at(origin: [i32; 3], offset: Vec3) -> [i32; 3] {
    std::array::from_fn(|axis| mth::floor(f64::from(offset[axis] + origin[axis] as f32)))
}

/// `pos.offset((int)x, (int)y, (int)z)`.
pub fn offset_cut(origin: [i32; 3], offset: Vec3) -> [i32; 3] {
    std::array::from_fn(|axis| origin[axis] + offset[axis] as i32)
}

/// A JOML `Quaternionf`.
#[derive(Clone, Copy, Debug)]
pub struct Quaternion {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

impl Quaternion {
    /// `Quaternionf.setAngleAxis`.
    pub fn around([x, y, z]: Vec3, angle: f32) -> Quaternion {
        let half = angle * 0.5;
        let sin = float_sin(half);
        Quaternion { x: x * sin, y: y * sin, z: z * sin, w: cos_from_sin(sin, half) }
    }

    /// `Quaternionf.transform`.
    pub fn transform(self, [x, y, z]: Vec3) -> Vec3 {
        let (xx, yy, zz, ww) = (self.x * self.x, self.y * self.y, self.z * self.z, self.w * self.w);
        let (xy, xz, yz) = (self.x * self.y, self.x * self.z, self.y * self.z);
        let (xw, zw, yw) = (self.x * self.w, self.z * self.w, self.y * self.w);
        let k = 1.0 / (xx + yy + zz + ww);
        [
            (xx - yy - zz + ww) * k * x + (2.0 * (xy - zw) * k * y + 2.0 * (xz + yw) * k * z),
            2.0 * (xy + zw) * k * x + ((yy - xx - zz + ww) * k * y + 2.0 * (yz - xw) * k * z),
            2.0 * (xz - yw) * k * x + (2.0 * (yz + xw) * k * y + (zz - xx - yy + ww) * k * z),
        ]
    }
}
