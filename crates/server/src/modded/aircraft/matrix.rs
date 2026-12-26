//! The parts of JOML 1.10.9 that Immersive Aircraft turns its aircraft with, in the same order of float operations, so
//! riders, wings and shots land on the same bits as on a Fabric server. JOML's `fma` is a plain `a * b + c` there.

use calcite_java::mth::DEG_TO_RAD;
use calcite_math::cos_from_sin;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quaternion {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

fn half(angle: f32) -> (f32, f32) {
    let half = angle * 0.5;
    let sin = calcite_math::sin(f64::from(half)) as f32;
    (sin, cos_from_sin(sin, half))
}

impl Quaternion {
    /// `Axis.XP.rotationDegrees`.
    pub fn about_x(degrees: f32) -> Quaternion {
        let (sin, cos) = half(degrees * DEG_TO_RAD);
        Quaternion { x: sin, y: 0.0, z: 0.0, w: cos }
    }

    /// `Axis.YP.rotationDegrees`.
    pub fn about_y(degrees: f32) -> Quaternion {
        let (sin, cos) = half(degrees * DEG_TO_RAD);
        Quaternion { x: 0.0, y: sin, z: 0.0, w: cos }
    }

    /// `Axis.ZP.rotationDegrees`.
    pub fn about_z(degrees: f32) -> Quaternion {
        let (sin, cos) = half(degrees * DEG_TO_RAD);
        Quaternion { x: 0.0, y: 0.0, z: sin, w: cos }
    }

    /// `Utils.fromXYZ`, which is `rotationZYX(roll, yaw, pitch)`, in radians.
    pub fn from_xyz([pitch, yaw, roll]: [f32; 3]) -> Quaternion {
        let (sx, cx) = half(pitch);
        let (sy, cy) = half(yaw);
        let (sz, cz) = half(roll);
        let (cycz, sysz, sycz, cysz) = (cy * cz, sy * sz, sy * cz, cy * sz);
        Quaternion { w: cx * cycz + sx * sysz, x: sx * cycz - cx * sysz, y: cx * sycz + sx * cysz, z: cx * cysz - sx * sycz }
    }

    pub fn transform(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let Quaternion { x: qx, y: qy, z: qz, w: qw } = *self;
        let (xx, yy, zz, ww) = (qx * qx, qy * qy, qz * qz, qw * qw);
        let (xy, xz, yz, xw, zw, yw) = (qx * qy, qx * qz, qy * qz, qx * qw, qz * qw, qy * qw);
        let k = 1.0 / (xx + yy + zz + ww);
        [
            (xx - yy - zz + ww) * k * x + (2.0 * (xy - zw) * k * y + 2.0 * (xz + yw) * k * z),
            2.0 * (xy + zw) * k * x + ((yy - xx - zz + ww) * k * y + 2.0 * (yz - xw) * k * z),
            2.0 * (xz - yw) * k * x + (2.0 * (yz + xw) * k * y + (zz - xx - yy + ww) * k * z),
        ]
    }

    /// The columns of the rotation matrix, as every JOML `rotate` works them out first.
    fn columns(&self) -> Matrix3 {
        let Quaternion { x, y, z, w } = *self;
        let (w2, x2, y2, z2) = (w * w, x * x, y * y, z * z);
        let (zw, xy, xz, yw, yz, xw) = (z * w, x * y, x * z, y * w, y * z, x * w);
        let (dzw, dxy, dxz, dyw, dyz, dxw) = (zw + zw, xy + xy, xz + xz, yw + yw, yz + yz, xw + xw);
        Matrix3([
            [w2 + x2 - z2 - y2, dxy + dzw, dxz - dyw],
            [dxy - dzw, y2 - z2 + w2 - x2, dyz + dxw],
            [dyw + dxz, dyz - dxw, z2 - y2 - x2 + w2],
        ])
    }
}

/// `Matrix3f`, by columns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix3(pub [[f32; 3]; 3]);

impl Matrix3 {
    pub const IDENTITY: Matrix3 = Matrix3([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    #[must_use]
    pub fn rotate(&self, turn: Quaternion) -> Matrix3 {
        let own = &self.0;
        Matrix3(turn.columns().0.map(|column| [0, 1, 2].map(|row| own[0][row] * column[0] + own[1][row] * column[1] + own[2][row] * column[2])))
    }

    /// `Vector3f.mul(Matrix3fc)`.
    pub fn transform(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let own = &self.0;
        [0, 1, 2].map(|row| own[0][row] * x + (own[1][row] * y + own[2][row] * z))
    }

    /// `Vector3f.mul` of a vehicle's yaw, pitch and roll, in the order the mod turns by them.
    pub fn turned([yaw, pitch, roll]: [f32; 3]) -> Matrix3 {
        Matrix3::IDENTITY.rotate(Quaternion::about_y(-yaw)).rotate(Quaternion::about_x(pitch)).rotate(Quaternion::about_z(roll))
    }
}

/// `Matrix4f`, which the mod only moves and then turns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix4 {
    pub turn: Matrix3,
    pub shift: [f32; 3],
}

impl Matrix4 {
    pub const IDENTITY: Matrix4 = Matrix4 { turn: Matrix3::IDENTITY, shift: [0.0; 3] };

    /// `translate` then `rotate` on a new matrix, which copies the rotation instead of multiplying by it.
    pub fn placed(shift: [f32; 3], turn: Quaternion) -> Matrix4 {
        Matrix4 { turn: turn.columns(), shift }
    }

    #[must_use]
    pub fn rotate(&self, turn: Quaternion) -> Matrix4 {
        Matrix4 { turn: self.turn.rotate(turn), shift: self.shift }
    }

    /// `VehicleEntity.getVehicleTransform`.
    pub fn of_vehicle(position: [f64; 3], [yaw, pitch, roll]: [f32; 3]) -> Matrix4 {
        Matrix4::placed(position.map(|axis| axis as f32), Quaternion::about_y(-yaw)).rotate(Quaternion::about_x(pitch)).rotate(Quaternion::about_z(roll))
    }

    /// `Vector4f.mul(Matrix4fc)` of a point.
    pub fn transform(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let turn = &self.turn.0;
        [0, 1, 2].map(|row| turn[0][row] * x + (turn[1][row] * y + (turn[2][row] * z + self.shift[row])))
    }

    /// `Matrix4f.get(float[])`.
    pub fn floats(&self) -> [f32; 16] {
        let [a, b, c] = self.turn.0;
        let [x, y, z] = self.shift;
        [a[0], a[1], a[2], 0.0, b[0], b[1], b[2], 0.0, c[0], c[1], c[2], 0.0, x, y, z, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(found: [f32; 3], wanted: [f32; 3]) {
        for axis in 0..3 {
            assert!((found[axis] - wanted[axis]).abs() < 1.0e-5, "{found:?} is not {wanted:?}");
        }
    }

    #[test]
    fn a_vehicle_looks_along_its_yaw() {
        near(Matrix3::turned([0.0, 0.0, 0.0]).transform([0.0, 0.0, 1.0]), [0.0, 0.0, 1.0]);
        near(Matrix3::turned([90.0, 0.0, 0.0]).transform([0.0, 0.0, 1.0]), [-1.0, 0.0, 0.0]);
        near(Matrix3::turned([0.0, 90.0, 0.0]).transform([0.0, 0.0, 1.0]), [0.0, -1.0, 0.0]);
    }

    #[test]
    fn a_seat_moves_and_turns_with_the_vehicle() {
        near(Matrix4::of_vehicle([10.0, 64.0, -5.0], [90.0, 0.0, 0.0]).transform([0.0, 0.5, 2.0]), [8.0, 64.5, -5.0]);
    }

    #[test]
    fn quaternions_turn_as_their_matrices_do() {
        let turn = Quaternion::from_xyz([0.3, -1.1, 0.7]);
        near(turn.transform([1.0, 2.0, 3.0]), turn.columns().transform([1.0, 2.0, 3.0]));
    }
}
