use crate::noise::NoiseStack;
use crate::volume::Volume;

const RUN_BITS: i32 = 64;

#[derive(Clone, Default)]
pub(super) struct Plane(Option<Vec<f32>>);

impl Plane {
    pub(super) fn at(&mut self, noise: &NoiseStack, area: &Volume, [x, z]: [i32; 2]) -> f32 {
        match area.index_of_block(x, 0, z) {
            Some(index) => self.0.get_or_insert_with(|| noise.plane(area))[index],
            None => noise.get_2d(f64::from(x), f64::from(z)),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct GradientRun {
    stamp: u64,
    held: u64,
}

impl GradientRun {
    pub(super) fn fits(true_at: i32, false_at: i32) -> bool {
        false_at - true_at <= RUN_BITS
    }

    pub(super) fn at(&mut self, stamp: u64, y: i32, [true_at, false_at]: [i32; 2], holds: impl Fn(i32) -> bool) -> (bool, i32) {
        if self.stamp != stamp {
            let held = (true_at + 1..false_at).fold(0, |held, y| held | u64::from(holds(y)) << (y - true_at - 1));
            *self = GradientRun { stamp, held };
        }
        let at = y - true_at - 1;
        let value = self.held >> at & 1 != 0;
        let other = if value { !self.held } else { self.held };
        let below = other & ((1 << at) - 1);
        let lowest = match below {
            0 if value => i32::MIN,
            0 => true_at + 1,
            _ => y - at + (u64::BITS - below.leading_zeros()) as i32,
        };
        (value, lowest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_ends_where_the_value_changes() {
        let held = |y: i32| [3, 4, 5, 7].contains(&y);
        let mut run = GradientRun::default();
        let found: Vec<(bool, i32)> = (3..10).map(|y| run.at(1, y, [2, 10], held)).collect();
        assert_eq!(found, [(true, i32::MIN), (true, i32::MIN), (true, i32::MIN), (false, 6), (true, 7), (false, 8), (false, 8)]);
        assert_eq!(run.at(2, 4, [2, 10], |_| false), (false, 3));
    }
}
