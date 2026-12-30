use crate::mth::floor;

#[derive(Clone, Copy)]
pub struct Area {
    min: [i8; 2],
    max: [i8; 2],
}

impl Default for Area {
    fn default() -> Area {
        Area { min: [i8::MAX; 2], max: [i8::MIN; 2] }
    }
}

impl Area {
    pub fn cover(&mut self, source: [i32; 2], [x, z]: [f64; 2], horizontal_radius: f64) {
        for (axis, center) in [x, z].into_iter().enumerate() {
            let chunk = |block: i32| ((block >> 4) - source[axis]).clamp(i32::from(i8::MIN), i32::from(i8::MAX)) as i8;
            self.min[axis] = self.min[axis].min(chunk(floor(center - horizontal_radius) - 1));
            self.max[axis] = self.max[axis].max(chunk(floor(center + horizontal_radius)));
        }
    }

    pub fn holds(&self, chunk: [i32; 2]) -> bool {
        (0..2).all(|axis| chunk[axis] >= i32::from(self.min[axis]) && chunk[axis] <= i32::from(self.max[axis]))
    }
}
