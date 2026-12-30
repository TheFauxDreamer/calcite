use crate::LegacyRandom;

#[derive(Clone, Copy, Debug)]
pub struct Bound {
    bound: i32,
    reciprocal: u64,
}

impl Bound {
    pub const fn new(bound: i32) -> Bound {
        assert!(bound > 0, "Bound must be positive");
        let reciprocal = if bound & (bound - 1) == 0 { 0 } else { u64::MAX / bound as u64 + 1 };
        Bound { bound, reciprocal }
    }

    pub fn draw(&self, random: &mut LegacyRandom) -> i32 {
        loop {
            let sample = random.next(31);
            if self.reciprocal == 0 {
                return ((i64::from(self.bound) * i64::from(sample)) >> 31) as i32;
            }
            let quotient = ((u128::from(self.reciprocal) * u128::from(sample as u32)) >> 64) as i32;
            let below = quotient * self.bound;
            if below.wrapping_add(self.bound - 1) >= 0 {
                return sample - below;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Bound;
    use crate::{LegacyRandom, RandomSource};

    #[test]
    fn a_bound_draws_what_dividing_does() {
        let bounds = (1..200).chain([1 << 20, (1 << 30) + 1, i32::MAX - 1, i32::MAX]);
        for bound in bounds {
            let mut divided = LegacyRandom::new(i64::from(bound));
            let mut multiplied = divided.clone();
            let kept = Bound::new(bound);
            for _ in 0..2000 {
                assert_eq!(kept.draw(&mut multiplied), divided.next_int_bounded(bound), "{bound}");
            }
            assert_eq!(multiplied.state(), divided.state());
        }
    }
}
