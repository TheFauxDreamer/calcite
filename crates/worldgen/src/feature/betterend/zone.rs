use super::maths::{Vec3, max, min};
use crate::feature::level::LevelReader;

const UNBOUNDED: Zone = Zone { min: [-1_073_741_824; 2], max: [1_073_741_823; 2] };
const FAR: f32 = 1.701_411_7e38;

/// World Weaver's `WriteZone`: the columns a feature may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub min: [i32; 2],
    pub max: [i32; 2],
}

impl Zone {
    /// The chunks around the one being decorated, or everything in a world that is running.
    pub fn of<L: LevelReader + ?Sized>(level: &L) -> Zone {
        level.generating_center().map_or(UNBOUNDED, |center| Zone {
            min: center.map(|chunk| (chunk - 1) << 4),
            max: center.map(|chunk| ((chunk + 1) << 4) + 15),
        })
    }

    pub fn is_unbounded(self) -> bool {
        self == UNBOUNDED
    }

    pub fn contains(self, [x, _, z]: [i32; 3]) -> bool {
        x >= self.min[0] && x <= self.max[0] && z >= self.min[1] && z <= self.max[1]
    }

    pub fn clamp_x(self, x: i32) -> i32 {
        x.max(self.min[0]).min(self.max[0])
    }

    pub fn clamp_z(self, z: i32) -> i32 {
        z.max(self.min[1]).min(self.max[1])
    }

    pub fn clamp(self, [x, y, z]: [i32; 3]) -> [i32; 3] {
        [self.clamp_x(x), y, self.clamp_z(z)]
    }

    pub fn is_disjoint(self, min: [i32; 2], max: [i32; 2]) -> bool {
        (0..2).any(|axis| max[axis] < self.min[axis] || min[axis] > self.max[axis])
    }

    pub fn headroom(self, x: i32, z: i32) -> f32 {
        if self.is_unbounded() {
            return FAR;
        }
        let room = |at: i32, axis: usize| (at as f32 - self.min[axis] as f32).min(self.max[axis] as f32 - at as f32);
        room(x, 0).min(room(z, 1)).max(0.0)
    }

    /// The radius that fits, or `None` when even the smallest does not.
    pub fn fit_radius(self, x: i32, z: i32, radius: f32, smallest: f32) -> Option<f32> {
        let room = self.headroom(x, z);
        (room >= smallest).then(|| radius.min(room))
    }

    pub fn fit_segment(self, start: Vec3, end: Vec3, origin: [i32; 3], radius: f32) -> Vec3 {
        if self.is_unbounded() {
            return end;
        }
        let low = self.min.map(|edge| edge as f32 + radius);
        let high = self.max.map(|edge| edge as f32 - radius);
        let flat = |at: Vec3| [origin[0] as f32 + at[0], origin[2] as f32 + at[2]];
        let from = flat(start);
        if (0..2).any(|axis| from[axis] < low[axis] || from[axis] > high[axis]) {
            return start;
        }
        let to = flat(end);
        let limit = |axis: usize| axis_limit(from[axis], to[axis], low[axis], high[axis]);
        let part = 1.0f32.min(limit(0).min(limit(1)));
        if part >= 1.0 {
            end
        } else if part <= 0.0 {
            start
        } else {
            std::array::from_fn(|axis| start[axis] + (end[axis] - start[axis]) * part)
        }
    }

    /// `EndTreeHelper.fitBallRadius`.
    pub fn fit_ball(self, [x, _, z]: [i32; 3], radius: f32, bulge: f32, smallest: f32) -> f32 {
        if self.is_unbounded() {
            return radius;
        }
        let fitted = self.fit_radius(x, z, radius + bulge, 0.0).unwrap_or(-1.0) - bulge;
        max(min(radius, fitted), smallest)
    }
}

fn axis_limit(start: f32, end: f32, low: f32, high: f32) -> f32 {
    let distance = end - start;
    if distance > 0.0 {
        (high - start) / distance
    } else if distance < 0.0 {
        (low - start) / distance
    } else {
        1.0
    }
}
