use std::cell::Cell;
use std::rc::Rc;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::{Fill, set};
use super::super::ground::{is_end_stone, is_water_block, known, on_surface};
use super::super::maths::{HORIZONTAL, Vec3, between, floor, length_2d, lerp, shuffle};
use super::super::sdf::{Block, Sdf};
use super::super::zone::Zone;
use super::fixer::fix_blocks_in_zone;
use super::sulphur::{BRIMSTONE, ROCK, VENT, floor_mix, is_deposit, sulphuric_lake};
use super::{named, stone_or_plant};
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, block, flag, offset, with, with_flag};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::traits::{FluidKind, fluid};
use crate::noise::OpenSimplexNoise;

const LOWEST: i32 = 10;
const THINNEST: i32 = 25;
const Y_AXIS: Vec3 = [0.0, 1.0, 0.0];

fn dug_through(state: BlockState) -> bool {
    stone_or_plant(state) || is_deposit(state) || state.block() == block(VENT) || state.block() == block("betterend:sulphur_crystal")
}

fn lined(state: BlockState) -> bool {
    state.is_air() || is_end_stone(state) || is_deposit(state)
}

fn passed_over(state: BlockState) -> bool {
    is_water_block(state) || is_deposit(state) || ["minecraft:cave_air", ROCK, BRIMSTONE].iter().any(|name| state.block() == block(name))
}

/// The rock over the ground, with bowls of water winding around it.
fn chimney<'a>(half_height: i32, radii: [f32; 2], random: &mut impl RandomSource) -> Sdf<'a> {
    let height = half_height as f32;
    let mut shape = Sdf::capped_cone(radii[0], radii[1], height, named(ROCK)).translate(0.0, height - 3.0, 0.0);
    for index in 0..half_height {
        let part = index as f32 / (half_height - 1) as f32;
        let radius = lerp(part, radii[0], radii[1]) * 1.3;
        shape = shape.union(bowl(radius, random).translate(radius, (index << 1) as f32 - radius, 0.0).rotate(Y_AXIS, index as f32 * 4.0));
    }
    shape
}

fn bowl<'a>(radius: f32, random: &mut impl RandomSource) -> Sdf<'a> {
    let cone = |name: &str| Sdf::capped_cone(0.0, radius, radius, named(name));
    let brimstone = cone(BRIMSTONE).translate(0.0, 2.0, 0.0);
    let bowl = brimstone.clone().union(cone(ROCK).subtract(brimstone));
    let water = cone("minecraft:water").translate(0.0, 4.0, 0.0);
    let bowl = water.clone().union(bowl.subtract(water));
    let noises: [OpenSimplexNoise; 2] = std::array::from_fn(|_| OpenSimplexNoise::new(random.next_long()));
    let bent = bowl.map_position(move |at| {
        let bend = |noise: &OpenSimplexNoise| super::scaled(noise, at, 0.1) as f32;
        [at[0] + bend(&noises[0]), at[1], at[2] + bend(&noises[1])]
    });
    let top = Sdf::flatland(BlockState::AIR).invert().translate(0.0, radius - 2.0, 0.0);
    bent.subtract(top)
}

/// Noise at positions that are scaled as floats.
fn float_scaled(noise: &OpenSimplexNoise, at: Vec3, scale: f32) -> f32 {
    let [x, y, z] = at.map(|axis| f64::from(axis * scale));
    noise.eval(x, y, z) as f32
}

/// The shaft and the cave under it, dug out as water and then lined with rock outwards.
fn dig<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], half_height: i32, radii: [f32; 2]) {
    let zone = Zone::of(level);
    let top = radii[1] * 0.5;
    let top = if top < 0.7 { 0.7 } else { top };
    let noise = Rc::new(OpenSimplexNoise::new(random.next_long()));
    let made_of = Rc::new(Cell::new(known().water));
    let changing = || Block::Changing(made_of.clone());
    let shaft_noise = noise.clone();
    let shaft = Sdf::capped_cone(radii[0] * 0.5, top, (half_height + 5) as f32, changing())
        .translate(0.0, (half_height - 13) as f32, 0.0)
        .displace(move |at| float_scaled(&shaft_noise, at, 0.3) * 0.5);
    let cave = Sdf::sphere(radii[0], changing())
        .scale3(1.5, 1.0, 1.5)
        .displace(move |at| float_scaled(&noise, at, 0.1) * 2.0)
        .translate(0.0, (-half_height - 10) as f32, 0.0);
    let whole = cave.clone().smooth_union(5.0, shaft);
    Fill::<L::Random>::new(whole.clone()).replacing(dug_through).within(zone).from(level, random, position);
    for (shape, thickness, lining) in [(whole, 2.0, BRIMSTONE), (cave.clone(), 4.0, ROCK), (cave, 6.0, "minecraft:end_stone")] {
        made_of.set(named(lining));
        Fill::<L::Random>::new(shape.displace(move |_| -thickness))
            .replacing(lined)
            .ignoring(passed_over)
            .within(zone)
            .from(level, random, position);
    }
}

/// Which of the cave's vents are placed.
struct Vents {
    count: i32,
    spread: f64,
    /// Whether they stand in water plants as well, keep clear of each other and have tube worms.
    outer: bool,
}

impl Vents {
    fn place<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, floor_center: [i32; 3], zone: Zone, sides: &mut [Direction; 4]) {
        for _ in 0..self.count {
            let dx = floor(random.next_gaussian() * self.spread + 0.5);
            let dz = floor(random.next_gaussian() * self.spread + 0.5);
            let out = length_2d(dx as f32, dz as f32);
            let height = floor(f64::from(6.0 - out)) + random.next_int_bounded(2);
            if height < 0 {
                continue;
            }
            let mut position = zone.clamp(offset(floor_center, dx, 0, dz));
            while self.is_wet(level.block(position)) {
                position = below(position);
            }
            if !is_end_stone(level.block(position)) || self.outer && level.block(above(position)).block() == block(VENT) {
                continue;
            }
            for _ in 0..=height {
                set(level, random, position, named(ROCK));
                if self.outer {
                    worms(level, random, position, zone, sides);
                }
                position = above(position);
            }
            let in_water = level.fluid(position).is_source_of(FluidKind::Water);
            set(level, random, position, with_flag(with_flag(named(VENT), "active", out < 2.0), "waterlogged", in_water));
            position = above(position);
            while is_water_block(level.block(position)) {
                set(level, random, position, named("betterend:vent_bubble_column"));
                position = above(position);
            }
        }
    }

    fn is_wet(&self, state: BlockState) -> bool {
        if self.outer { !fluid(state).is_empty() || known().water_plant.contains(state.block()) } else { is_water_block(state) }
    }
}

fn worms<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], zone: Zone, sides: &mut [Direction; 4]) {
    shuffle(sides, random);
    for &side in sides.iter() {
        let at = zone.clamp(side.relative(position));
        if random.next_boolean() && is_water_block(level.block(at)) {
            set(level, random, at, with(named("betterend:tube_worm"), "facing", side.name()));
        }
    }
}

/// How far down the ground goes on from here.
fn bottom<L: LevelReader>(level: &L, position: [i32; 3]) -> i32 {
    let mut at = below(position);
    loop {
        let state = level.block(at);
        if !is_end_stone(state) && (fluid(state).is_empty() || at[1] <= 5) {
            return at[1];
        }
        at = below(at);
    }
}

pub fn geyser<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let position = on_surface(level, HeightmapKind::WorldSurfaceWg, origin);
    let zone = Zone::of(level);
    if position[1] < LOWEST || position[1] - bottom(level, position) < THINNEST {
        return false;
    }
    let half_height = between(10, 20, random);
    let radii = [half_height as f32 * 0.5, half_height as f32 * 0.1 + 0.5];
    let chimney = chimney(half_height, radii, random);
    Fill::<L::Random>::new(chimney).replacing(dug_through).within(zone).from(level, random, position);
    dig(level, random, position, half_height, radii);
    let water = known().water;
    set(level, random, position, water);
    let top = level.height(HeightmapKind::WorldSurface, position[0], position[2]);
    for y in position[1]..top {
        let at = [position[0], y, position[2]];
        set(level, random, at, water);
        for side in HORIZONTAL {
            set(level, random, side.relative(at), water);
        }
    }
    let floor_center = offset(position, 0, -half_height - 10, 0);
    let mut sides = HORIZONTAL;
    Vents { count: 150, spread: 4.0, outer: true }.place(level, random, floor_center, zone, &mut sides);
    Vents { count: 10, spread: 0.7, outer: false }.place(level, random, floor_center, zone, &mut sides);
    sulphuric_lake(level, random, position);
    let reach = f64::from(radii[0]) * 1.7;
    let corner = |side: i32, up: f64| {
        let out = side * reach as i32;
        zone.clamp(offset(position, out, up as i32, out))
    };
    let from = corner(-1, f64::from(-half_height - 15) - reach);
    let to = corner(1, f64::from(-half_height - 5) + reach);
    fix_blocks_in_zone(level, random, from, to, zone);
    mix_floor(level, random, from, to, zone);
    true
}

/// Turns some of the brimstone that no water touches into sulphur and cinnabar.
fn mix_floor<L: FeatureLevel>(level: &mut L, random: &mut L::Random, from: [i32; 3], to: [i32; 3], zone: Zone) {
    for z in from[2]..=to[2] {
        for y in from[1]..=to[1] {
            for x in from[0]..=to[0] {
                let position = [x, y, z];
                let state = level.block(position);
                if state.block() != block(BRIMSTONE) || flag(state, "active") {
                    continue;
                }
                if let Some(mixed) = floor_mix(level, zone, position) {
                    set(level, random, position, mixed);
                }
            }
        }
    }
}
