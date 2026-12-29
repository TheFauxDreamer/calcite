//! The sulphur springs: their lakes, hills and vents, and what lies on their floor (`SulphurFloorMix`).

use std::sync::LazyLock;

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::{is_end_stone, is_water_block, on_surface};
use super::super::maths::{HORIZONTAL, between, double_between, floor, length_2d};
use super::super::zone::Zone;
use super::named;
use super::obsidian::scattered;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{above, below, block, offset, with, with_flag};
use crate::feature::java_set::PosSet;
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::traits::{FluidKind, can_be_replaced, fluid};
use crate::noise::OpenSimplexNoise;

pub(super) const ROCK: &str = "betterend:sulphuric_rock";
pub(super) const BRIMSTONE: &str = "betterend:brimstone";
pub(super) const VENT: &str = "betterend:hydrothermal_vent";
const LOWEST_LAKE: i32 = 57;
const HIGHEST_HILL: i32 = 70;
/// How far under something open sulphur starts to show.
const BURIED: i32 = 3;

static LAKE_NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(15_152));
static KIND_NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(70_021));
static CINNABAR_NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(70_022));

pub fn is_deposit(state: BlockState) -> bool {
    state.block() == block("minecraft:sulfur") || state.block() == block("minecraft:cinnabar")
}

fn is_floor(state: BlockState) -> bool {
    is_end_stone(state) || is_deposit(state)
}

/// The block beside, or the edge of what may be changed.
fn beside(zone: Zone, position: [i32; 3], direction: Direction) -> [i32; 3] {
    zone.clamp(direction.relative(position))
}

/// The sulphur or cinnabar that brimstone here gives way to, deep enough under the open.
pub(super) fn floor_mix<L: LevelReader>(level: &L, zone: Zone, position: [i32; 3]) -> Option<BlockState> {
    let is_open = |at: [i32; 3]| level.block(at).is_air();
    if (1..=BURIED).any(|up| is_open(offset(position, 0, up, 0))) || Direction::ALL.iter().any(|&side| is_open(beside(zone, position, side))) {
        return None;
    }
    let current = level.block(position);
    if current.is_air() || !fluid(current).is_empty() {
        return None;
    }
    deposit(position)
}

/// `SulphurFloorMix.pickByNoise`.
pub fn deposit(position: [i32; 3]) -> Option<BlockState> {
    let sample = |noise: &OpenSimplexNoise, scale: f64| {
        let [x, y, z] = position.map(|axis| f64::from(axis) * scale);
        noise.eval(x, y, z)
    };
    if sample(&CINNABAR_NOISE, 0.14) > 0.45 {
        Some(named("minecraft:cinnabar"))
    } else {
        (sample(&KIND_NOISE, 0.11) > 0.0).then(|| named("minecraft:sulfur"))
    }
}

struct Lake {
    zone: Zone,
    brimstone: PosSet,
}

impl Lake {
    /// Adds the block that many below and, each as likely as not, up to two more under it.
    fn line(&mut self, position: [i32; 3], from: i32, random: &mut impl RandomSource) {
        self.brimstone.insert(offset(position, 0, -from, 0));
        for deeper in from + 1..=from + 2 {
            if !random.next_boolean() {
                return;
            }
            self.brimstone.insert(offset(position, 0, -deeper, 0));
        }
    }

    /// Whether the ground is lower than that somewhere at these distances around.
    fn drops<L: LevelReader>(&self, level: &L, position: [i32; 3], height: i32, distances: &[i32]) -> bool {
        Direction::ALL.iter().any(|side| {
            distances.iter().any(|distance| {
                let [dx, _, dz] = side.offset();
                let [x, _, z] = self.zone.clamp(offset(position, dx * distance, 0, dz * distance));
                level.height(HeightmapKind::WorldSurface, x, z) < height
            })
        })
    }

    fn water<L: FeatureLevel>(&mut self, level: &mut L, random: &mut L::Random, position: [i32; 3]) {
        set(level, random, position, named("minecraft:water"));
        self.brimstone.remove(position);
        for side in HORIZONTAL {
            let at = beside(self.zone, position, side);
            if is_floor(level.block(at)) {
                self.brimstone.insert(at);
            }
        }
    }

    fn inside<L: FeatureLevel>(&mut self, level: &mut L, random: &mut L::Random, position: [i32; 3]) {
        let y = position[1];
        if !self.drops(level, position, y + 1, &[1]) {
            self.water(level, random, position);
            let mut bottom = position;
            if !self.drops(level, position, y + 1, &[1, 2, 3]) {
                bottom = below(position);
                self.water(level, random, bottom);
            }
            self.line(bottom, 1, random);
        } else if random.next_int_bounded(8) > 0 {
            self.line(position, 0, random);
        } else if !self.drops(level, position, y - 2, &[3]) {
            set(level, random, position, named("minecraft:water"));
            level.schedule_fluid_tick(position, FluidKind::Water, 0);
            self.line(position, 1, random);
        } else {
            self.brimstone.insert(position);
            if random.next_boolean() {
                self.brimstone.insert(below(position));
            }
        }
    }

    fn place_brimstone<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, position: [i32; 3]) {
        let is_wet = Direction::ALL.iter().any(|&side| is_water_block(level.block(beside(self.zone, position, side))));
        let brimstone = named(BRIMSTONE);
        if !is_wet {
            let state = floor_mix(level, self.zone, position).unwrap_or(brimstone);
            set(level, random, position, state);
            return;
        }
        set(level, random, position, with_flag(brimstone, "active", true));
        for side in Direction::ALL {
            if random.next_int_bounded(16) != 0 {
                continue;
            }
            let at = beside(self.zone, position, side);
            let replaced = level.block(at);
            if is_water_block(replaced) {
                let crystal = with_flag(named("betterend:sulphur_crystal"), "waterlogged", fluid(replaced).is_source_of(FluidKind::Water));
                let age = random.next_int_bounded(3).to_string();
                set(level, random, at, with(with(crystal, "facing", side.name()), "age", &age));
            }
        }
    }
}

pub fn sulphuric_lake<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let center = on_surface(level, HeightmapKind::WorldSurfaceWg, origin);
    if center[1] < LOWEST_LAKE {
        return false;
    }
    let radius = double_between(10.0, 20.0, random);
    let reach = floor(radius * 1.5);
    let zone = Zone::of(level);
    let mut lake = Lake { zone, brimstone: PosSet::default() };
    for x in zone.clamp_x(center[0] - reach)..=zone.clamp_x(center[0] + reach) {
        for z in zone.clamp_z(center[2] - reach)..=zone.clamp_z(center[2] + reach) {
            let edge = radius * (LAKE_NOISE.eval_2d(f64::from(x) * 0.2, f64::from(z) * 0.2) * 0.25 + 0.75);
            let rim = edge * 1.5;
            let out = f64::from((x - center[0]) * (x - center[0]) + (z - center[2]) * (z - center[2]));
            if out > edge * edge && out >= rim * rim {
                continue;
            }
            let position = below(on_surface(level, HeightmapKind::WorldSurface, [x, 0, z]));
            if !is_floor(level.block(position)) {
                continue;
            }
            if out <= edge * edge {
                lake.inside(level, random, position);
            } else {
                lake.line(position, 0, random);
            }
        }
    }
    for position in lake.brimstone.to_vec() {
        lake.place_brimstone(level, random, position);
    }
    true
}

pub fn sulphur_hill<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let position = on_surface(level, HeightmapKind::WorldSurfaceWg, origin);
    if !(LOWEST_LAKE..=HIGHEST_HILL).contains(&position[1]) {
        return false;
    }
    let count = between(5, 13, random);
    let noise = OpenSimplexNoise::new(random.next_long());
    for index in 0..count {
        let spread = f64::from(count - index);
        let dx = floor(random.next_gaussian() * spread * 0.6 + 0.5);
        let dz = floor(random.next_gaussian() * spread * 0.6 + 0.5);
        let pool = on_surface(level, HeightmapKind::WorldSurface, offset(position, dx, 0, dz));
        if pool[1] >= LOWEST_LAKE && pool[1] - position[1] <= count {
            hill_pool(level, random, pool, &noise);
        }
    }
    true
}

fn hill_pool<L: FeatureLevel>(level: &mut L, random: &mut L::Random, center: [i32; 3], noise: &OpenSimplexNoise) {
    let radius = between(5, 9, random);
    let brimstone = with_flag(named(BRIMSTONE), "active", true);
    let water = named("minecraft:water");
    for dx in -radius - 3..radius + 4 {
        for dz in -radius - 3..radius + 4 {
            let mut position = offset(center, dx, 0, dz);
            let [x, _, z] = position.map(f64::from);
            let edge = f64::from(radius) * (noise.eval_2d(x * 0.1, z * 0.1) * 0.2 + 0.8);
            let out = f64::from(dx * dx + dz * dz);
            let state = level.block(position);
            let within = |radius: f64| out < radius * radius;
            let open = can_be_replaced(state) || state.block() == block(VENT);
            if !open || !within(edge) {
                continue;
            }
            if within(edge - 1.5) {
                set(level, random, position, water);
                position = below(position);
                if within(edge - 3.0) {
                    set(level, random, position, water);
                    position = below(position);
                }
            }
            set(level, random, position, brimstone);
            position = below(position);
            let is_open = can_be_replaced(level.block(position));
            let deepest = floor(10.0 - out.sqrt()) + random.next_int_bounded(1);
            for _ in 0..if is_open { deepest } else { 0 } {
                set(level, random, position, named(ROCK));
                position = below(position);
            }
        }
    }
}

pub fn surface_vent<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let center = scattered(level, random, origin);
    if !is_end_stone(level.block(offset(center, 0, -3, 0))) {
        return false;
    }
    let vent = with_flag(named(VENT), "waterlogged", false);
    for _ in 0..between(15, 30, random) {
        let dx = floor(random.next_gaussian() * 2.0 + 0.5);
        let dz = floor(random.next_gaussian() * 2.0 + 0.5);
        let height = floor(f64::from(2.0 - length_2d(dx as f32, dz as f32))) + random.next_int_bounded(2);
        if height <= 0 {
            continue;
        }
        let mut position = offset(center, dx, 5, dz);
        for _ in 0..10 {
            if !level.block(position).is_air() {
                break;
            }
            position = below(position);
        }
        if !is_end_stone(level.block(position)) || level.block(above(position)).block() == vent.block() {
            continue;
        }
        for _ in 0..=height {
            set(level, random, position, named(ROCK));
            position = above(position);
        }
        set(level, random, position, vent);
    }
    true
}
