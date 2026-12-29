//! `LakeFloorLife`: what grows on the floor of both kinds of lake.

use std::sync::LazyLock;

use calcite_data::BlockState;
use calcite_random::LegacyRandom;
use calcite_worldgen::Biome;
use calcite_worldgen::biome::biome_name;
use calcite_worldgen::feature::betterend::ground::{is_end_stone, is_water_block};
use calcite_worldgen::feature::betterend::{end_lotus_drawn, lotus_shape};
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::noise::OpenSimplexNoise;
use calcite_worldgen::template::TemplateLevel;
use calcite_worldgen::template::states::with;
use calcite_worldgen::{block, state};

use super::view::View;

const RATE: f64 = 0.7;
const RATE_IN_LAKE_BIOME: f64 = 0.2;
const RATE_SALT: i64 = 659_918;
const PICK_SALT: i64 = 61_696;
const LOTUS_SALT: i64 = 4213;
const TINY: f32 = 1.110_223e-16;

static CLUSTER: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(441_381_120));

#[derive(Clone, Copy)]
enum Life {
    Plant(BlockState),
    Sponge(BlockState),
    Lily,
    Lotus,
}

fn choices() -> [(i32, Life); 11] {
    [
        (115, Life::Plant(state!("betterend:charnia_cyan"))),
        (110, Life::Plant(state!("betterend:charnia_light_blue"))),
        (21, Life::Plant(state!("betterend:charnia_red"))),
        (12, Life::Plant(state!("betterend:charnia_green"))),
        (6, Life::Plant(state!("betterend:charnia_purple"))),
        (6, Life::Plant(state!("betterend:charnia_orange"))),
        (16, Life::Sponge(state!("betterend:menger_sponge_wet"))),
        (11, Life::Plant(state!("betterend:bubble_coral"))),
        (4, Life::Plant(state!("betterend:pond_anemone"))),
        (2, Life::Lily),
        (40, Life::Lotus),
    ]
}

pub fn hash([x, z]: [i32; 2], seed: i64) -> i64 {
    let mut hash = i64::from(x).wrapping_mul(-7_046_029_254_386_353_131)
        ^ i64::from(z).wrapping_mul(-4_417_276_706_812_531_889)
        ^ seed.wrapping_mul(1_609_587_929_392_839_161);
    hash ^= ((hash as u64) >> 31) as i64;
    hash = hash.wrapping_mul(-4_658_895_280_553_007_687);
    hash ^ ((hash as u64) >> 29) as i64
}

/// The hash as a share of one.
pub fn hash_share(column: [i32; 2], seed: i64) -> f64 {
    f64::from(((hash(column, seed) as u64) >> 11) as f32 * TINY)
}

/// `BlockPos.asLong`.
pub fn position_seed([x, y, z]: [i32; 3]) -> i64 {
    (i64::from(x) & 0x3FF_FFFF) << 38 | (i64::from(z) & 0x3FF_FFFF) << 12 | i64::from(y) & 0xFFF
}

pub struct FloorLife {
    pub surface: i32,
    pub biome: Option<Biome>,
    pub seed: i64,
}

impl FloorLife {
    pub fn place<L: TemplateLevel>(&self, view: &mut View<L>) {
        let choices = choices();
        let [min_x, min_z] = view.min;
        for x in 0..16 {
            for z in 0..16 {
                self.grow(view, &choices, [min_x + x, min_z + z]);
            }
        }
    }

    fn grow<L: TemplateLevel>(&self, view: &mut View<L>, choices: &[(i32, Life)], column: [i32; 2]) {
        let [x, z] = column;
        let surface = self.surface;
        let is_water = |view: &View<L>, y: i32| is_water_block(view.block([x, y, z]));
        if !is_water(view, surface) || !view.fluid([x, surface, z]).is_source() || !view.is_air([x, surface + 1, z]) {
            return;
        }
        let mut y = surface;
        while y > view.min_y() + 1 && is_water(view, y - 1) {
            y -= 1;
        }
        let at = [x, y, z];
        let biome = view.placing.level.biome(at);
        let is_covered = self.biome == Some(biome) && biome_name(biome).split_once(':').is_some_and(|(_, path)| path.starts_with("megalake"));
        let cluster = (CLUSTER.eval_2d(f64::from(x) * 0.05, f64::from(z) * 0.05) * 0.8 + 1.0).clamp(0.2, 1.8);
        let rate = if is_covered { RATE_IN_LAKE_BIOME } else { RATE };
        if hash_share(column, self.seed.wrapping_add(RATE_SALT)) >= rate * cluster {
            return;
        }
        let total: i32 = choices.iter().map(|(weight, _)| weight).sum();
        let mut pick = hash_share(column, self.seed.wrapping_add(PICK_SALT)) * f64::from(total);
        let chosen = choices.iter().find(|(weight, _)| {
            pick -= f64::from(*weight);
            pick < 0.0
        });
        let (_, life) = chosen.unwrap_or(&choices[choices.len() - 1]);
        self.plant(view, *life, at);
    }

    fn plant<L: TemplateLevel>(&self, view: &mut View<L>, life: Life, at: [i32; 3]) {
        let [x, y, z] = at;
        let is_deep = self.surface - y + 1 >= 2;
        match life {
            Life::Lotus => {
                let is_inside = [x & 15, z & 15].iter().all(|at| (2..=13).contains(at));
                if is_deep && is_inside {
                    let seed = hash([x, z], self.seed.wrapping_add(LOTUS_SALT));
                    end_lotus_drawn(view.placing.level, view.placing.random, at, |_| lotus_shape(&mut LegacyRandom::new(seed)));
                }
            }
            Life::Sponge(sponge) => {
                if is_end_stone(view.placing.level.block([x, y - 1, z])) {
                    view.set(at, sponge);
                }
            }
            Life::Plant(plant) => {
                if can_survive(plant, view.placing.level, at) {
                    view.set(at, plant);
                }
            }
            Life::Lily => {
                let shaped = |shape: &str| with(block!("betterend:end_lily").default_state(), "shape", shape);
                if !is_deep || !can_survive(shaped("bottom"), view.placing.level, at) {
                    return;
                }
                view.set(at, shaped("bottom"));
                for y in y + 1..=self.surface {
                    view.set([x, y, z], shaped("middle"));
                }
                view.set([x, self.surface + 1, z], shaped("top"));
            }
        }
    }
}
