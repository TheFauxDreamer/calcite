use std::sync::LazyLock;

use calcite_data::BlockState;
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::fix_blocks;
use calcite_worldgen::feature::betterend::ground::{is_end_stone, known, replaceable_or_plant};
use calcite_worldgen::feature::betterend::maths::floor;
use calcite_worldgen::feature::betterend::surface::top_material;
use calcite_worldgen::noise::OpenSimplexNoise;
use calcite_worldgen::template::TemplateLevel;
use calcite_worldgen::template::states::{value, with};
use calcite_worldgen::{block, state};

use super::floor_life::{self, FloorLife};
use super::skirt::{Below, close_under_water, fill_down, find_below};
use super::view::View;
use crate::betterend::lakes::EndLake;
use crate::geometry::java_round;

const DUST_CHANCE: f32 = 0.05;
const SHORE: i32 = 8;
const GROUND_SEARCH: i32 = 24;
const HEADROOM: i32 = 20;

static NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(15152));

fn wobble([x, y, z]: [i32; 3]) -> f64 {
    let [x, y, z] = [x, y, z].map(|at| f64::from(at) * 0.2);
    NOISE.eval(x, y, z) * 0.25 + 0.75
}

fn gives_way(state: BlockState) -> bool {
    is_end_stone(state) || state.block() == block!("betterend:endstone_dust") || replaceable_or_plant(state) || known().water_plant.contains(state.block())
}

/// What the lake is edged with: the ground it last cut into, or else its biome's.
struct Border(BlockState);

impl Border {
    fn sample(&mut self, state: BlockState) {
        let block = state.block();
        if known().terrain.contains(block) && block != block!("minecraft:end_stone") && block != block!("betterend:endstone_dust") {
            self.0 = state;
        }
    }

    fn shore(&self, random: &mut impl RandomSource) -> BlockState {
        if random.next_float() < DUST_CHANCE { state!("betterend:endstone_dust") } else { self.0 }
    }
}

/// Columns that are left alone because there is water above the lake, or beside them.
struct Mask {
    from: [i32; 2],
    width: usize,
    wet: Vec<bool>,
}

impl Mask {
    fn of<L: TemplateLevel>(view: &View<L>, xs: std::ops::RangeInclusive<i32>, zs: std::ops::RangeInclusive<i32>, water_level: i32) -> Mask {
        let from = [xs.start() - 1, zs.start() - 1];
        let width = (zs.end() - zs.start() + 3) as usize;
        let mut mask = Mask { from, width, wet: vec![false; (xs.end() - xs.start() + 3) as usize * width] };
        for x in xs {
            for z in zs.clone() {
                if (water_level + 1..=water_level + HEADROOM).any(|y| !view.fluid([x, y, z]).is_empty()) {
                    for beside_x in x - 1..=x + 1 {
                        for beside_z in z - 1..=z + 1 {
                            let slot = mask.slot(beside_x, beside_z);
                            mask.wet[slot] = true;
                        }
                    }
                }
            }
        }
        mask
    }

    fn slot(&self, x: i32, z: i32) -> usize {
        (x - self.from[0]) as usize * self.width + (z - self.from[1]) as usize
    }

    fn covers(&self, x: i32, z: i32) -> bool {
        self.wet[self.slot(x, z)]
    }
}

pub fn place<L: TemplateLevel>(lake: &EndLake, view: &mut View<L>) {
    let [center_x, center_y, center_z] = lake.center;
    let reach = floor(f64::from(lake.radius) * 1.5);
    let xs = view.clip(0, center_x - reach, center_x + reach);
    let zs = view.clip(1, center_z - reach, center_z + reach);
    if xs.is_empty() || zs.is_empty() {
        return;
    }
    let mask = Mask::of(view, xs.clone(), zs.clone(), lake.water_level);
    let mut border = Border(lake.biome.id().map_or(known().end_stone, top_material));
    for x in xs.clone() {
        for z in zs.clone() {
            if !mask.covers(x, z) {
                clear_above(lake, view, &mut border, [x, z]);
            }
        }
    }
    let within = floor(f64::from(lake.radius));
    for x in view.clip(0, center_x - within, center_x + within) {
        for z in view.clip(1, center_z - within, center_z + within) {
            if !mask.covers(x, z) {
                dig(lake, view, &mut border, [x, z]);
            }
        }
    }
    let shore = reach + SHORE;
    for x in view.clip(0, center_x - shore, center_x + shore) {
        for z in view.clip(1, center_z - shore, center_z + shore) {
            ground_column(lake, view, &border, [x, z]);
        }
    }
    let from = [*xs.start(), lake.water_level - floor(f64::from(lake.depth)) - 2, *zs.start()];
    let to = [*xs.end(), center_y + HEADROOM, *zs.end()];
    let bounds = view.write_bounds();
    fix_blocks(view.placing.level, view.placing.random, from, to, bounds);
    let life = FloorLife { surface: lake.water_level - 1, biome: lake.biome.id(), seed: floor_life::position_seed(lake.center) };
    life.place(view);
}

fn squared(lake: &EndLake, [x, z]: [i32; 2]) -> f64 {
    let (dx, dz) = (x - lake.center[0], z - lake.center[2]);
    f64::from(dx * dx + dz * dz)
}

/// Takes away the ground over the lake.
fn clear_above<L: TemplateLevel>(lake: &EndLake, view: &mut View<L>, border: &mut Border, [x, z]: [i32; 2]) {
    let center_y = lake.center[1];
    let out = squared(lake, [x, z]);
    let mut size = 1.0f64;
    for y in center_y..=center_y + HEADROOM {
        let mut rise = f64::from(y - center_y);
        if rise > 5.0 {
            size *= 0.8;
            rise = 5.0;
        }
        let reach = rise * 1.8 + f64::from(lake.radius) * wobble([x, y, z]) - 1.0 / size;
        if reach.is_nan() || reach <= 0.0 {
            break;
        }
        if out > reach * reach {
            continue;
        }
        let state = view.block([x, y, z]);
        border.sample(state);
        if is_end_stone(state) {
            view.set([x, y, z], BlockState::AIR);
        }
        let below = view.block([x, y - 1, z]);
        border.sample(below);
        if is_end_stone(below) {
            let shore = border.shore(view.random());
            view.set([x, y - 1, z], shore);
        }
    }
}

fn dig<L: TemplateLevel>(lake: &EndLake, view: &mut View<L>, border: &mut Border, [x, z]: [i32; 2]) {
    let center_y = lake.center[1];
    let aspect = f64::from(lake.radius) / f64::from(lake.depth);
    let out = squared(lake, [x, z]);
    for y in center_y - floor(f64::from(lake.depth))..center_y {
        let under = f64::from(y - center_y) * aspect;
        let distance = under * under + out;
        let reach = f64::from(lake.radius) * wobble([x, y, z]);
        let rim = reach * 1.2;
        if distance > reach * reach {
            if y < lake.water_level && distance <= rim * rim {
                let shore = border.shore(view.random());
                view.set([x, y, z], shore);
                view.set([x, y - 1, z], known().end_stone);
            }
            continue;
        }
        let state = view.block([x, y, z]);
        border.sample(state);
        let filling = |y: i32| if y < lake.water_level { known().water } else { BlockState::AIR };
        if gives_way(state) {
            let above = view.block([x, y + 1, z]);
            view.set([x, y, z], if gives_way(above) { filling(y) } else { above });
        }
        if is_end_stone(view.block([x, y - 1, z])) {
            view.set([x, y - 1, z], state!("betterend:endstone_dust"));
        }
        for y in y + 1.. {
            let state = view.block([x, y, z]);
            if y < lake.water_level && value(state, "waterlogged") == Some("false") {
                view.set([x, y, z], with(state, "waterlogged", "true"));
                continue;
            }
            if !gives_way(state) || state.is_air() || !view.fluid([x, y, z]).is_empty() {
                break;
            }
            view.set([x, y, z], filling(y));
        }
    }
}

/// Raises the shore, and closes the ground under the water.
fn ground_column<L: TemplateLevel>(lake: &EndLake, view: &mut View<L>, border: &Border, [x, z]: [i32; 2]) {
    let surface = lake.water_level - 1;
    let radius = f64::from(lake.radius);
    let under = f64::from(surface - lake.center[1]) * (radius / f64::from(lake.depth));
    let reach = radius * wobble([x, surface, z]);
    let edge = reach * reach - under * under;
    if edge <= 0.0 {
        return;
    }
    let out = squared(lake, [x, z]).sqrt() - edge.sqrt();
    if out > f64::from(SHORE) + 1.0 || close_under_water(view, [x, surface, z], GROUND_SEARCH) {
        return;
    }
    let Below::Ground(ground) = find_below(view, [x, surface, z], GROUND_SEARCH) else {
        return;
    };
    if ground >= surface {
        return;
    }
    let along = (out / f64::from(SHORE)).min(1.0);
    let least = 1.0 - along * 0.9;
    let most = 1.0 - along * 0.7;
    let noise = NOISE.eval(f64::from(x) * 0.1, 300.0, f64::from(z) * 0.1) * 0.5 + 0.5;
    let weight = least + noise * (most - least);
    let target = java_round(weight * f64::from(surface) + (1.0 - weight) * f64::from(ground)) as i32;
    if target <= ground {
        return;
    }
    let state = view.block([x, target, z]);
    if view.fluid([x, target, z]).is_empty() && (state.is_air() || replaceable_or_plant(state)) {
        let shore = border.shore(view.random());
        view.set([x, target, z], shore);
        fill_down(view, [x, target - 1, z]);
    }
}
