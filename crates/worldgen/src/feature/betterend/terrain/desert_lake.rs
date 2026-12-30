use std::sync::LazyLock;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::{is_end_stone, known, on_surface, ray, replaceable_or_plant};
use super::super::maths::{double_between, floor};
use super::super::surface::sample_top;
use super::super::zone::Zone;
use super::fixer::fix_blocks_in_zone;
use super::named;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, block, offset, relative};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::traits::fluid;
use crate::noise::OpenSimplexNoise;

const DUST: &str = "betterend:endstone_dust";
const LOWEST: i32 = 10;
const UNEVEN: i32 = 5;
/// How far over the lake its banks are cut back and other water is looked for.
const OVERHEAD: i32 = 20;

static NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(15_152));

struct Lake {
    center: [i32; 3],
    radius: f64,
    depth: f64,
    water: i32,
    border: BlockState,
    min: [i32; 2],
    max: [i32; 2],
    /// The columns to leave alone, with a border of one around.
    wet: Vec<bool>,
}

fn can_replace(state: BlockState) -> bool {
    is_end_stone(state) || state.block() == block(DUST) || replaceable_or_plant(state)
}

fn noise_at(x: i32, y: i32, z: i32) -> f64 {
    let [x, y, z] = [x, y, z].map(|axis| f64::from(axis) * 0.2);
    NOISE.eval(x, y, z) * 0.25 + 0.75
}

impl Lake {
    fn column(&self, x: i32, z: i32) -> usize {
        ((x - self.min[0] + 1) * (self.max[1] - self.min[1] + 3) + z - self.min[1] + 1) as usize
    }

    fn is_wet(&self, x: i32, z: i32) -> bool {
        self.wet[self.column(x, z)]
    }

    fn squared_distance(&self, x: i32, z: i32) -> i32 {
        (x - self.center[0]) * (x - self.center[0]) + (z - self.center[2]) * (z - self.center[2])
    }

    /// Marks the columns beside water that is over the lake.
    fn find_water<L: LevelReader>(&mut self, level: &L) {
        for x in self.min[0]..=self.max[0] {
            for z in self.min[1]..=self.max[1] {
                if self.is_wet(x, z) || !(self.water + 1..=self.water + OVERHEAD).any(|y| !level.fluid([x, y, z]).is_empty()) {
                    continue;
                }
                for x in x - 1..=x + 1 {
                    for z in z - 1..=z + 1 {
                        let column = self.column(x, z);
                        self.wet[column] = true;
                    }
                }
            }
        }
    }

    fn cut_banks<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, x: i32, z: i32) {
        let mut size = 1.0;
        for up in 0..=OVERHEAD {
            let y = self.center[1] + up;
            let mut widening = f64::from(up);
            if widening > 5.0 {
                size *= 0.8;
                widening = 5.0;
            }
            let radius = widening * 1.8 + self.radius * noise_at(x, y, z) - 1.0 / size;
            if radius <= 0.0 {
                return;
            }
            if f64::from(self.squared_distance(x, z)) > radius * radius {
                continue;
            }
            let position = [x, y, z];
            if is_end_stone(level.block(position)) {
                set(level, random, position, BlockState::AIR);
            }
            if is_end_stone(level.block(below(position))) {
                let is_border = y > self.water + 1 || y > self.water && random.next_boolean();
                set(level, random, below(position), if is_border { self.border } else { named(DUST) });
            }
        }
    }

    fn dig<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, x: i32, z: i32) {
        let aspect = self.radius / self.depth;
        for y in self.center[1] - floor(self.depth)..self.center[1] {
            let down = f64::from(y - self.center[1]) * aspect;
            let out = down * down + f64::from((x - self.center[0]) * (x - self.center[0])) + f64::from((z - self.center[2]) * (z - self.center[2]));
            let edge = self.radius * noise_at(x, y, z);
            let bed = edge * 1.2;
            if out <= edge * edge {
                self.flood(level, random, [x, y, z]);
            } else if out <= bed * bed {
                self.lay_bed(level, random, [x, y, z]);
            }
        }
    }

    fn water_or_air(&self, y: i32) -> BlockState {
        if y < self.water { known().water } else { BlockState::AIR }
    }

    fn flood<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, position: [i32; 3]) {
        if can_replace(level.block(position)) {
            let over = level.block(above(position));
            let state = if can_replace(over) { self.water_or_air(position[1]) } else { over };
            set(level, random, position, state);
        }
        if is_end_stone(level.block(below(position))) {
            set(level, random, below(position), named(DUST));
        }
        let mut over = above(position);
        loop {
            let state = level.block(over);
            if !can_replace(state) || state.is_air() || !fluid(state).is_empty() {
                return;
            }
            set(level, random, over, self.water_or_air(over[1]));
            over = above(over);
        }
    }

    fn lay_bed<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, position: [i32; 3]) {
        let open = level.is_empty_block(above(position));
        if is_end_stone(level.block(position)) && open {
            set(level, random, position, known().end_moss.default_state());
        } else if position[1] < self.water {
            let state = if open && random.next_boolean() { self.border } else { named(DUST) };
            set(level, random, position, state);
            set(level, random, below(position), known().end_stone);
        }
    }
}

pub fn desert_lake<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let radius = double_between(8.0, 15.0, random);
    let depth = radius * 0.5 * double_between(0.8, 1.2, random);
    let (reach, far) = (floor(radius), floor(radius * 1.5));
    let center = on_surface(level, HeightmapKind::WorldSurfaceWg, origin);
    if center[1] < LOWEST {
        return false;
    }
    let mut water = center[1];
    for side in [Direction::North, Direction::South, Direction::East, Direction::West] {
        let over = offset(relative(center, side, reach), 0, 10, 0);
        let bank = over[1] - ray(level, over, Direction::Down, 20);
        if (center[1] - bank).abs() > UNEVEN {
            return false;
        }
        water = water.min(bank);
    }
    let border = sample_top(level, below(center));
    let zone = Zone::of(level);
    let min = [zone.clamp_x(center[0] - far), zone.clamp_z(center[2] - far)];
    let max = [zone.clamp_x(center[0] + far), zone.clamp_z(center[2] + far)];
    let wet = vec![false; ((max[0] - min[0] + 3) * (max[1] - min[1] + 3)) as usize];
    let mut lake = Lake { center, radius, depth, water, border, min, max, wet };
    lake.find_water(level);
    for x in min[0]..=max[0] {
        for z in min[1]..=max[1] {
            if !lake.is_wet(x, z) {
                lake.cut_banks(level, random, x, z);
            }
        }
    }
    for x in (center[0] - reach).max(min[0])..=(center[0] + reach).min(max[0]) {
        for z in (center[2] - reach).max(min[1])..=(center[2] + reach).min(max[1]) {
            if !lake.is_wet(x, z) {
                lake.dig(level, random, x, z);
            }
        }
    }
    let from = [min[0] - 2, water - 2, min[1] - 2];
    fix_blocks_in_zone(level, random, from, [max[0] + 2, center[1] + OVERHEAD, max[1] + 2], zone);
    true
}
