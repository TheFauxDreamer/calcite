use calcite_data::BlockState;
use calcite_java::mth;
use calcite_math::pow;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::feature::betterend::ground::is_end_stone;
use calcite_worldgen::feature::betterend::maths::{between, float_between, floor};
use calcite_worldgen::feature::betterend::surface::split_noise;
use calcite_worldgen::noise::OpenSimplexNoise;
use calcite_worldgen::template::TemplateLevel;
use calcite_worldgen::{block, state};

use super::view::View;
use crate::betterend::mountain::Mountain;
use crate::geometry::java_round;

const TAU: f32 = std::f32::consts::TAU;
const NOT_HERE: i32 = -10;
const CROWN_SEED: i64 = 427_121_669_998;
const PEAK_SEARCH: i32 = 8;
const LOWEST_CRYSTAL: i32 = 55;
const LOWEST_BIG_CRYSTAL: i32 = 60;

fn round(value: f32) -> i32 {
    java_round(f64::from(value)) as i32
}

impl Mountain {
    fn surface_at<L: TemplateLevel>(&mut self, view: &View<L>, x: i32, z: i32) -> i32 {
        if let Some(height) = self.surface.get(x, z) {
            return height;
        }
        let height = view.terrain_height(x, z);
        self.surface.put(x, z, height);
        height
    }

    /// How much of a mountain a column lets grow, going by its biome and by how even the ground is.
    fn height_at<L: TemplateLevel>(&mut self, view: &View<L>, x: i32, z: i32) -> i32 {
        if let Some(height) = self.heights.get(x, z) {
            return height;
        }
        let height = self.column_height(view, x, z);
        self.heights.put(x, z, height);
        height
    }

    fn column_height<L: TemplateLevel>(&mut self, view: &View<L>, x: i32, z: i32) -> i32 {
        if !self.biome.is(view.placing.level.biome([x, self.center[1], z])) {
            return NOT_HERE;
        }
        let slope = (self.surface_at(view, x, z) - self.center[1]).abs();
        if slope > 4 {
            return 4 - slope;
        }
        let noise = |frequency: f64| self.noises[1].eval_2d(f64::from(x) * frequency, f64::from(z) * frequency);
        floor(noise(0.01) * noise(0.002) * 8.0 + 8.0).max(0)
    }

    fn height_clamp<L: TemplateLevel>(&mut self, view: &View<L>, radius: i32, x: i32, z: i32) -> f32 {
        let (mut height, mut max) = (0.0f32, 0.0f32);
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let share = 1.0 - f64::from(dx * dx + dz * dz).sqrt() as f32 / radius as f32;
                if share > 0.0 {
                    max += share;
                    height += self.height_at(view, x + dx, z + dz) as f32 * share;
                }
            }
        }
        (height / max / radius as f32).clamp(0.0, 1.0)
    }

    fn from_center(&self, x: i32, z: i32) -> i32 {
        let (dx, dz) = (x - self.center[0], z - self.center[2]);
        dx * dx + dz * dz
    }

    fn holds(&self, x: i32, z: i32) -> bool {
        (self.from_center(x, z) as f32) < self.radius * self.radius
    }

    fn rough(&self, x: i32, z: i32, height: f32, base: f32) -> f32 {
        let height = height * (noise_2d(&self.noises[0], x, z, 0.05) * 0.3 + 0.7);
        height * (noise_2d(&self.noises[0], x, z, 0.1) * 0.1 + base)
    }

    fn peak(&mut self) -> [i32; 2] {
        if let Some(peak) = self.peak {
            return peak;
        }
        let [center_x, _, center_z] = self.center;
        let (mut peak, mut best) = ([center_x, center_z], -1.0f32);
        for dx in -PEAK_SEARCH..=PEAK_SEARCH {
            for dz in -PEAK_SEARCH..=PEAK_SEARCH {
                let [x, z] = [center_x + dx, center_z + dz];
                let share = (dx * dx + dz * dz) as f32 / (self.radius * self.radius);
                let height = self.rough(x, z, 1.0 - pow(f64::from(share), 0.3) as f32, 0.8);
                if height > best {
                    (peak, best) = ([x, z], height);
                }
            }
        }
        self.peak = Some(peak);
        peak
    }
}

fn noise_2d(noise: &OpenSimplexNoise, x: i32, z: i32, frequency: f64) -> f32 {
    noise.eval_2d(f64::from(x) * frequency, f64::from(z) * frequency) as f32
}

fn is_moss(state: BlockState) -> bool {
    state.block() == block!("betterend:crystal_moss")
}

fn holds_crystal(state: BlockState) -> bool {
    state.block() == block!("minecraft:end_stone") || is_moss(state)
}

pub fn painted<L: TemplateLevel>(mountain: &mut Mountain, view: &mut View<L>) {
    let slices = mountain.slices.clone().unwrap_or_default();
    let [min_x, min_z] = view.min;
    let center_y = mountain.center[1];
    for x in min_x..min_x + 16 {
        for z in min_z..min_z + 16 {
            if !mountain.holds(x, z) {
                continue;
            }
            let share = 1.0 - mountain.from_center(x, z) as f32 / (mountain.radius * mountain.radius);
            let mut next = view.top(x, z);
            let mut y = next - 1;
            while view.is_air([x, y, z]) && y > 50 {
                y = next;
                next -= 1;
            }
            let from = y.max(mountain.surface_at(view, x, z));
            if from <= center_y - 8 {
                continue;
            }
            let height = share * mountain.height * mountain.height_clamp(view, 10, x, z);
            if height <= 0.0 {
                continue;
            }
            let top = mountain.rough(x, z, height, 0.9) + center_y as f32;
            let noise = |frequency: f64| mountain.noises[0].eval_2d(f64::from(x) * frequency, f64::from(z) * frequency);
            let offset = (noise(0.07) * 5.0 + noise(0.2) * 2.0 + 7.0) as f32;
            for y in (from - 1..).take_while(|&y| (y as f32) < top) {
                let slice = floor(f64::from((y as f32 + offset) * 0.65)) % slices.len() as i32;
                view.set([x, y, z], slices[slice as usize]);
            }
        }
    }
}

fn place_mountain<L: TemplateLevel>(mountain: &mut Mountain, view: &mut View<L>) {
    let [min_x, min_z] = view.min;
    let center_y = mountain.center[1];
    for x in min_x..min_x + 16 {
        for z in min_z..min_z + 16 {
            if !mountain.holds(x, z) {
                continue;
            }
            let share = mountain.from_center(x, z) as f32 / (mountain.radius * mountain.radius);
            let share = 1.0 - pow(f64::from(share), 0.3) as f32;
            let mut from = view.top(x, z);
            if from < 10 {
                continue;
            }
            while !is_end_stone(view.block([x, from, z])) && from > 56 && view.block([x, from - 1, z]).block() == block!("minecraft:cave_air") {
                from -= 1;
            }
            let from = from.max(mountain.surface_at(view, x, z));
            if from <= center_y - 8 {
                continue;
            }
            let height = share * mountain.height * mountain.height_clamp(view, 12, x, z);
            if height <= 0.0 {
                continue;
            }
            let top = (mountain.rough(x, z, height, 0.8) + center_y as f32) as i32;
            let is_covered = f64::from(split_noise(x, z)) > -0.5;
            for y in from - 1..top {
                let state = if is_covered && y == top - 1 { state!("betterend:crystal_moss") } else { state!("minecraft:end_stone") };
                view.set([x, y, z], state);
            }
        }
    }
}

fn crystal_height(radius: i32, y: i32, random: &mut impl RandomSource) -> i32 {
    let altitude = (radius - 1) as f32 * 0.9;
    floor(f64::from(radius as f32 * float_between(1.5, 3.0, random) + (y - 80) as f32 * 0.3 * altitude))
}

pub fn crystal<L: TemplateLevel>(mountain: &mut Mountain, view: &mut View<L>) {
    place_mountain(mountain, view);
    let [min_x, min_z] = view.min;
    for x in 0..16 {
        for z in 0..16 {
            if !mountain.holds(min_x + x, min_z + z) {
                continue;
            }
            let y = view.top(x, z);
            if y <= LOWEST_CRYSTAL {
                continue;
            }
            let below = view.block([x, y - 1, z]);
            let chance = if is_moss(below) { 0.02 } else { 0.03 };
            if !holds_crystal(below) || view.random().next_float() >= chance {
                continue;
            }
            let fill = if view.random().next_boolean() { 0.0 } else { 1.0 };
            let height = crystal_height(1, y, view.random());
            Crystal { base: [x, y, z], radius: 1, height, fill, is_straight: false }.place_with_level_random(view);
        }
    }
    let count = ((view.top(8, 8) - (mountain.center[1] + 24)) / 5).clamp(0, 6);
    for _ in 0..count {
        let radius = between(2, 3, view.random());
        let x = between(radius, 15 - radius, view.random());
        let z = between(radius, 15 - radius, view.random());
        if !mountain.holds(min_x + x, min_z + z) {
            continue;
        }
        let y = view.top(x, z);
        if y > LOWEST_BIG_CRYSTAL && holds_crystal(view.block([x, y - 1, z])) {
            let fill = float_between(0.0, 1.0, view.random());
            let height = crystal_height(radius, y, view.random());
            Crystal { base: [x, y, z], radius, height, fill, is_straight: false }.place_with_level_random(view);
        }
    }
    place_crown(mountain, view);
}

/// The crystals on the mountain's highest point.
fn place_crown<L: TemplateLevel>(mountain: &mut Mountain, view: &mut View<L>) {
    let [peak_x, peak_z] = mountain.peak();
    let [first, second] = mountain.seeds;
    let mut random = LegacyRandom::new(i64::from(first) << 32 ^ i64::from(second as u32) ^ CROWN_SEED);
    let [min_x, min_z] = view.min;
    for index in 0..between(3, 5, &mut random) {
        let is_first = index == 0;
        let angle = float_between(0.0, TAU, &mut random);
        let spread = if is_first { 0.0 } else { float_between(3.5, 6.0, &mut random) };
        let radius = if is_first { 3 } else { between(2, 3, &mut random) };
        let fill = float_between(0.3, 1.0, &mut random);
        let size = float_between(2.5, 4.0, &mut random) * if is_first { 1.25 } else { 1.0 };
        let seed = random.next_long();
        let x = peak_x + round(mth::sin(f64::from(angle)) * spread);
        let z = peak_z + round(mth::cos(f64::from(angle)) * spread);
        if [x >> 4, z >> 4] != view.chunk() {
            continue;
        }
        let [x, z] = [x - min_x, z - min_z].map(|at| at.clamp(radius, 15 - radius));
        if !mountain.holds(min_x + x, min_z + z) {
            continue;
        }
        let mut y = view.top(x, z);
        while y > LOWEST_BIG_CRYSTAL && view.block([x, y - 1, z]).block() == block!("betterend:aurora_crystal") {
            y -= 1;
        }
        if y > LOWEST_BIG_CRYSTAL && y >= mountain.center[1] + 12 && holds_crystal(view.block([x, y - 1, z])) {
            let height = floor(f64::from(radius as f32 * size + (y - 80).max(0) as f32 * 0.3));
            Crystal { base: [x, y, z], radius, height, fill, is_straight: true }.place(view, &mut LegacyRandom::new(seed));
        }
    }
}

struct Crystal {
    /// Within the chunk, which the crystal does not leave.
    base: [i32; 3],
    radius: i32,
    height: i32,
    fill: f32,
    is_straight: bool,
}

/// What a crystal draws, before it places anything.
struct Lean {
    direction: [f32; 2],
    leans: i32,
    slants: i32,
}

impl Lean {
    fn draw(crystal: &Crystal, span: i32, random: &mut impl RandomSource) -> Lean {
        let angle = float_between(0.0, TAU, random);
        let direction = [mth::sin(f64::from(angle)), mth::cos(f64::from(angle))];
        let mut reach = || between(crystal.radius, crystal.radius * 2, random).min((span / 2).max(1));
        let (leans, slants) = (reach(), reach());
        if crystal.is_straight { Lean { direction, leans: 0, slants: slants.min(crystal.radius) } } else { Lean { direction, leans, slants } }
    }
}

impl Crystal {
    fn place_with_level_random<L: TemplateLevel>(&self, view: &mut View<L>) {
        let ground = view.top(self.base[0], self.base[2]);
        let drawn = self.draw(ground, view.random());
        self.build(view, drawn);
    }

    fn place<L: TemplateLevel>(&self, view: &mut View<L>, random: &mut LegacyRandom) {
        let ground = view.top(self.base[0], self.base[2]);
        let drawn = self.draw(ground, random);
        self.build(view, drawn);
    }

    /// Where the crystal starts, and how it leans; none if it would have no height.
    fn draw(&self, ground: i32, random: &mut impl RandomSource) -> Option<(i32, Lean)> {
        let y = self.base[1];
        let sunk = (3 - self.radius).max(0);
        let root = (ground.min(y) - between(3 + sunk, 7 + sunk, random)).max(y - 8);
        let span = self.height + y - root;
        (span > 0).then(|| (root, Lean::draw(self, span, random)))
    }

    fn build<L: TemplateLevel>(&self, view: &mut View<L>, drawn: Option<(i32, Lean)>) {
        let Some((root, lean)) = drawn else {
            return;
        };
        let [base_x, base_y, base_z] = self.base;
        let [towards_x, towards_z] = lean.direction;
        let radius = self.radius;
        let width = floor(f64::from(self.fill * radius as f32 + radius as f32 + 0.5));
        let top = self.height + base_y;
        let span = top - root;
        for y in root..top + lean.slants + 1 {
            let along = (y - root) as f32 / span as f32;
            let center_x = base_x + round(towards_x * lean.leans as f32 * along);
            let center_z = base_z + round(towards_z * lean.leans as f32 * along);
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let [x, z] = [center_x + dx, center_z + dz];
                    if !(0..16).contains(&x) || !(0..16).contains(&z) || dx.abs() + dz.abs() >= width {
                        continue;
                    }
                    let slant = (towards_x * dx as f32 + towards_z * dz as f32) / radius as f32 * lean.slants as f32;
                    if y < top + round(slant) {
                        view.set([x, y, z], state!("betterend:aurora_crystal"));
                    }
                }
            }
        }
    }
}
