mod blended;
#[cfg(target_arch = "x86_64")]
mod doubles;
mod gradient;
#[cfg(target_arch = "x86_64")]
mod lanes;
mod normal;
mod open_simplex;
mod perlin;
#[cfg(target_arch = "x86_64")]
mod planes;
#[cfg(target_arch = "x86_64")]
mod points;
mod simplex;
mod stack;
mod volume;

pub use blended::{BlendedNoise, FbmSet, SEED as BLENDED_NOISE_SEED};
pub use gradient::GradientNoise;
pub use normal::{NormalNoise, parity_amplitude, parity_base_amplitude};
pub use volume::{NoiseScratch, VolumePoints};
pub use open_simplex::OpenSimplexNoise;
pub use simplex::SimplexNoise;
pub use stack::{Layer, NoiseStack, POINTS};
