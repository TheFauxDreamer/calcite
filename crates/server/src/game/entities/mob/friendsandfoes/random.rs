//! F&F's `RandomGenerator`: one `java.util.Random` for the whole mod, which nothing seeds. It gives sound pitches and
//! an ice chunk its fall. A parity scene seeds it with 0 when the game freezes, as the harness's agent seeds Java's, so
//! both servers draw alike.

use std::sync::{LazyLock, Mutex};

use calcite_random::{LegacyRandom, RandomSource};

static RANDOM: LazyLock<Mutex<LegacyRandom>> = LazyLock::new(|| Mutex::new(LegacyRandom::new(calcite_random::unique_seed())));

fn with<T>(draw: impl FnOnce(&mut LegacyRandom) -> T) -> T {
    draw(&mut RANDOM.lock().expect("F&F's random is never poisoned"))
}

/// `generateInt`: `nextInt(max - min + 1) + min`.
pub fn generate_int(min: i32, max: i32) -> i32 {
    with(|random| random.next_int_bounded(max - min + 1) + min)
}

/// `generateFloat`: `min + nextFloat() * (max - min)`.
pub fn generate_float(min: f32, max: f32) -> f32 {
    with(|random| min + random.next_float() * (max - min))
}

/// For a seeded parity scene, as the game freezes.
pub fn reseed() {
    with(|random| random.set_seed(0));
}
