use calcite_java::string_hash;

use crate::seed::position_seed;
use crate::{PositionalRandomFactory, RandomSource, marsaglia_polar_pair};

const MULTIPLIER: i64 = 25_214_903_917;
const INCREMENT: i64 = 11;
const MODULUS_MASK: i64 = (1 << 48) - 1;
const FLOAT_MULTIPLIER: f32 = 5.960_464_5e-8;
const DOUBLE_MULTIPLIER: f64 = 1.110_223_024_625_156_5e-16;

const SAMPLE_SHIFT: u32 = 17;
const SAMPLES: i64 = 1 << 31;

#[derive(Clone, Debug)]
pub struct LegacyRandom {
    seed: i64,
    next_next_gaussian: Option<f64>,
}

#[derive(Clone, Copy)]
struct Step {
    multiplier: i64,
    increment: i64,
    refused: i64,
}

pub struct Leap<const N: usize>([Step; N]);

impl<const N: usize> Leap<N> {
    pub const fn over(bounds: [i32; N]) -> Leap<N> {
        let mut steps = [Step { multiplier: 1, increment: 0, refused: 0 }; N];
        let (mut multiplier, mut increment) = (1i64, 0i64);
        let mut at = 0;
        while at < N {
            multiplier = multiplier.wrapping_mul(MULTIPLIER) & MODULUS_MASK;
            increment = increment.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT) & MODULUS_MASK;
            steps[at] = Step { multiplier, increment, refused: first_refused(bounds[at]) };
            at += 1;
        }
        Leap(steps)
    }
}

const fn first_refused(bound: i32) -> i64 {
    SAMPLES - SAMPLES % bound as i64
}

impl LegacyRandom {
    pub fn new(seed: i64) -> LegacyRandom {
        LegacyRandom {
            seed: scramble(seed),
            next_next_gaussian: None,
        }
    }

    pub(crate) fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT) & MODULUS_MASK;
        (self.seed >> (48 - bits)) as i32
    }

    #[must_use]
    pub fn leap<const N: usize>(&mut self, leap: &Leap<N>) -> bool {
        let mut landed = self.seed;
        let mut refused = false;
        for step in &leap.0 {
            landed = self.seed.wrapping_mul(step.multiplier).wrapping_add(step.increment) & MODULUS_MASK;
            refused |= landed >> SAMPLE_SHIFT >= step.refused;
        }
        if !refused {
            self.seed = landed;
        }
        !refused
    }

    #[inline(always)]
    #[must_use]
    pub fn misses<const BOUND: i32>(&mut self, draws: i32) -> bool {
        const { assert!(BOUND > 0 && BOUND & (BOUND - 1) != 0, "a power of two draws from the high bits") };
        let mut seed = self.seed;
        let mut stopped = false;
        for _ in 0..draws {
            seed = seed.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT) & MODULUS_MASK;
            let sample = (seed >> SAMPLE_SHIFT) as u32;
            stopped |= (sample % BOUND as u32 == 0) | (i64::from(sample) >= const { first_refused(BOUND) });
        }
        if !stopped {
            self.seed = seed;
        }
        !stopped
    }

    pub fn state(&self) -> i64 {
        self.seed
    }

    pub fn with_pending_gaussian(pending: f64) -> LegacyRandom {
        LegacyRandom {
            seed: scramble(0),
            next_next_gaussian: Some(pending),
        }
    }

    pub fn pending_gaussian(&self) -> Option<f64> {
        self.next_next_gaussian
    }

    pub fn set_wrapped_seed(&mut self, seed: i64) {
        self.seed = scramble(seed);
    }
}

fn scramble(seed: i64) -> i64 {
    (seed ^ MULTIPLIER) & MODULUS_MASK
}

impl RandomSource for LegacyRandom {
    type Positional = LegacyPositionalRandomFactory;

    fn fork(&mut self) -> LegacyRandom {
        LegacyRandom::new(self.next_long())
    }

    fn fork_positional(&mut self) -> LegacyPositionalRandomFactory {
        LegacyPositionalRandomFactory {
            seed: self.next_long(),
        }
    }

    fn set_seed(&mut self, seed: i64) {
        self.seed = scramble(seed);
        self.next_next_gaussian = None;
    }

    fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "Bound must be positive");
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let sample = self.next(31);
            let modulo = sample % bound;
            if sample.wrapping_sub(modulo).wrapping_add(bound - 1) >= 0 {
                return modulo;
            }
        }
    }

    fn next_long(&mut self) -> i64 {
        let upper = self.next(32);
        let lower = self.next(32);
        (i64::from(upper) << 32).wrapping_add(i64::from(lower))
    }

    fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    fn next_float(&mut self) -> f32 {
        self.next(24) as f32 * FLOAT_MULTIPLIER
    }

    fn next_double(&mut self) -> f64 {
        let upper = self.next(26);
        let lower = self.next(27);
        ((i64::from(upper) << 27) + i64::from(lower)) as f64 * DOUBLE_MULTIPLIER
    }

    fn next_gaussian(&mut self) -> f64 {
        if let Some(value) = self.next_next_gaussian.take() {
            return value;
        }
        let (value, next) = marsaglia_polar_pair(self);
        self.next_next_gaussian = Some(next);
        value
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LegacyPositionalRandomFactory {
    seed: i64,
}

impl PositionalRandomFactory for LegacyPositionalRandomFactory {
    type Random = LegacyRandom;

    fn at(&self, x: i32, y: i32, z: i32) -> LegacyRandom {
        LegacyRandom::new(position_seed(x, y, z) ^ self.seed)
    }

    fn from_hash_of(&self, name: &str) -> LegacyRandom {
        LegacyRandom::new(i64::from(string_hash(name)) ^ self.seed)
    }

    fn from_seed(&self, seed: i64) -> LegacyRandom {
        LegacyRandom::new(seed)
    }
}

#[cfg(test)]
mod tests {
    use super::{LegacyRandom, Leap, MODULUS_MASK, MULTIPLIER, SAMPLE_SHIFT};
    use crate::RandomSource;

    const BOUNDS: [i32; 5] = [3, 5, 16, 48, 7];
    const LEAP: Leap<5> = Leap::over(BOUNDS);

    fn before(sample: i64, draw: u32) -> LegacyRandom {
        let mut inverse = 1i64;
        for _ in 0..6 {
            inverse = inverse.wrapping_mul(2i64.wrapping_sub(MULTIPLIER.wrapping_mul(inverse)));
        }
        let mut seed = sample << SAMPLE_SHIFT;
        for _ in 0..draw {
            seed = seed.wrapping_sub(11).wrapping_mul(inverse) & MODULUS_MASK;
        }
        LegacyRandom { seed, next_next_gaussian: None }
    }

    fn check(random: LegacyRandom) -> (bool, bool) {
        let (mut leapt, mut stepped, mut missed) = (random.clone(), random.clone(), random.clone());
        BOUNDS.into_iter().for_each(|bound| {
            stepped.next_int_bounded(bound);
        });
        let landed = leapt.leap(&LEAP);
        assert_eq!(leapt.state(), if landed { stepped.state() } else { random.state() });
        let mut walked = random.clone();
        let all_miss = (0..3).fold(true, |all, _| all & (walked.next_int_bounded(48) != 0));
        let misses = missed.misses::<48>(3);
        assert!(all_miss || !misses);
        assert_eq!(missed.state(), if misses { walked.state() } else { random.state() });
        (landed, misses)
    }

    #[test]
    fn a_leap_lands_where_the_draws_do() {
        let mut seeds = LegacyRandom::new(3);
        let (mut leapt, mut missed) = (0, 0);
        for _ in 0..20_000 {
            let (landed, misses) = check(LegacyRandom::new(seeds.next_long()));
            leapt += u32::from(landed);
            missed += u32::from(misses);
        }
        assert_eq!(leapt, 20_000);
        assert!((18_000..19_200).contains(&missed), "{missed}");
        for draw in 1..=5 {
            for back in 1..=40 {
                check(before((1 << 31) - back, draw));
            }
        }
        assert!(!before((1 << 31) - 1, 1).leap(&LEAP));
        assert!(before((1 << 31) - 1, 3).leap(&LEAP));
        assert!(!before((1 << 31) - 32, 2).misses::<48>(3));
    }
}
