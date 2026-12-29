use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::fill::set;
use calcite_worldgen::feature::betterend::ground::{is_end_stone, is_leaves, is_water_block, known, replaceable_or_plant};
use calcite_worldgen::feature::betterend::maths::{HORIZONTAL, between, column_seed, floor, length_2d, shuffle};
use calcite_worldgen::feature::betterend::{deposit, fix_blocks, is_deposit};
use calcite_worldgen::feature::java_set::PosSet;
use calcite_worldgen::feature::traits::{FluidKind, can_be_replaced, fluid};
use calcite_worldgen::noise::OpenSimplexNoise;
use calcite_worldgen::template::TemplateLevel;
use calcite_worldgen::template::states::with;
use calcite_worldgen::{block, state};

use super::view::View;
use crate::betterend::caves::{Cave, SulphuricCave};
use crate::geometry::BoundingBox;
use crate::place::Placing;

const NOISE_SEED: i32 = 534;
const SQUASH: f64 = 1.6;
const WALL: f64 = 5.0;

fn cave_noise([x, _, z]: [i32; 3]) -> OpenSimplexNoise {
    OpenSimplexNoise::new(i64::from(column_seed(NOISE_SEED, x, z)))
}

fn noise_at(noise: &OpenSimplexNoise, [x, y, z]: [i32; 3], frequency: f64) -> f64 {
    noise.eval(f64::from(x) * frequency, f64::from(y) * frequency, f64::from(z) * frequency)
}

/// `CavePiece`, which no structure makes any more.
pub fn cave<L: TemplateLevel>(cave: &Cave, bb: BoundingBox, placing: &mut Placing<L>) {
    let noise = cave_noise(cave.center);
    let [center_x, center_y, center_z] = cave.center;
    let within = placing.chunk_bb;
    for x in bb.min_x.max(within.min_x)..=bb.max_x.min(within.max_x) {
        for z in bb.min_z.max(within.min_z)..=bb.max_z.min(within.max_z) {
            for y in bb.min_y..=bb.max_y {
                let position = [x, y, z];
                let up = (f64::from(y - center_y) * SQUASH) as i32;
                let (dx, dz) = (x - center_x, z - center_z);
                let distance = f64::from(dx * dx + up * up + dz * dz);
                let reach = noise_at(&noise, position, 0.1) * f64::from(cave.radius) * 0.25 + f64::from(cave.radius) * 0.75;
                let inside = reach - 4.5;
                let state = placing.level.block(position);
                if distance < inside * inside {
                    if is_end_stone(state) {
                        set(placing.level, placing.random, position, state!("minecraft:cave_air"));
                    }
                } else if distance < reach * reach && can_be_replaced(state) {
                    set(placing.level, placing.random, position, known().end_stone);
                }
            }
        }
    }
}

fn is_rock(state: BlockState) -> bool {
    state.block() == block!("betterend:sulphuric_rock")
}

fn is_vent(state: BlockState) -> bool {
    state.block() == block!("betterend:hydrothermal_vent")
}

fn gives_way(state: BlockState) -> bool {
    is_end_stone(state)
        || is_deposit(state)
        || is_vent(state)
        || state.block() == block!("betterend:vent_bubble_column")
        || state.block() == block!("betterend:sulphur_crystal")
        || replaceable_or_plant(state)
        || known().water_plant.contains(state.block())
        || is_leaves(state)
}

fn anchors_spikes(state: BlockState) -> bool {
    let block = state.block();
    is_rock(state) || block == block!("betterend:brimstone") || block == block!("minecraft:sulfur") || block == block!("minecraft:cinnabar")
}

/// The part of the cave that is in the chunk.
struct Part {
    min: [i32; 3],
    max: [i32; 3],
}

pub fn sulphuric_cave<L: TemplateLevel>(cave: &SulphuricCave, view: &mut View<L>) {
    let [center_x, _, center_z] = cave.center;
    let reach = cave.reach();
    let (xs, zs) = (view.clip(0, center_x - reach, center_x + reach), view.clip(1, center_z - reach, center_z + reach));
    if xs.is_empty() || zs.is_empty() {
        return;
    }
    let part = Part {
        min: [*xs.start(), cave.lowest().max(view.min_y()), *zs.start()],
        max: [*xs.end(), cave.highest().min(view.max_y()), *zs.end()],
    };
    for position in hollow_out(cave, view, &part).to_vec() {
        place_brimstone(view, position);
    }
    place_spikes(view, &part);
    for (&dx, &dz) in cave.vents[0].iter().zip(&cave.vents[1]) {
        let (x, z) = (center_x + dx, center_z + dz);
        if xs.contains(&x) && zs.contains(&z) {
            place_vent(view, [x, cave.center[1], z], [dx, dz]);
        }
    }
    let bounds = view.write_bounds();
    fix_blocks(view.placing.level, view.placing.random, part.min, part.max, bounds);
}

/// Digs the cave and lines it. Gives where there is to be brimstone.
fn hollow_out<L: TemplateLevel>(cave: &SulphuricCave, view: &mut View<L>, part: &Part) -> PosSet {
    let noise = cave_noise(cave.center);
    let [center_x, center_y, center_z] = cave.center;
    let mut brimstone = PosSet::default();
    for x in part.min[0]..=part.max[0] {
        for z in part.min[2]..=part.max[2] {
            for y in part.min[1]..=part.max[1] {
                let position = [x, y, z];
                let up = f64::from(y - center_y) * SQUASH;
                let distance = f64::from((x - center_x) * (x - center_x)) + up * up + f64::from((z - center_z) * (z - center_z));
                let rough = noise_at(&noise, position, 0.1);
                let reach = rough * (f64::from(cave.radius) * 0.25) + f64::from(cave.radius) * 0.75;
                let wall = reach + WALL;
                if distance < reach * reach {
                    if gives_way(view.block(position)) {
                        view.set(position, if y < cave.water_level { known().water } else { state!("minecraft:cave_air") });
                    }
                } else if distance < wall * wall {
                    let state = view.block(position);
                    if !is_end_stone(state) && state != BlockState::AIR {
                        continue;
                    }
                    if rough + noise_at(&noise, position, 0.03) * 0.5 > 0.4 {
                        brimstone.insert(position);
                    } else {
                        view.set(position, state!("betterend:sulphuric_rock"));
                    }
                }
            }
        }
    }
    brimstone
}

fn is_buried<L: TemplateLevel>(view: &View<L>, [x, y, z]: [i32; 3]) -> bool {
    (y + 1..=y + 3).all(|y| y <= view.max_y() && !view.is_air([x, y, z]))
}

fn faces_open_space<L: TemplateLevel>(view: &View<L>, position: [i32; 3]) -> bool {
    Direction::ALL.iter().any(|side| {
        let at = side.relative(position);
        view.at(at) != at || at[1] < view.min_y() || at[1] > view.max_y() || view.is_air(at)
    })
}

fn place_brimstone<L: TemplateLevel>(view: &mut View<L>, position: [i32; 3]) {
    let is_active = Direction::ALL.iter().any(|side| is_water_block(view.block(side.relative(position))));
    if !is_active {
        let mixed = if is_buried(view, position) && !faces_open_space(view, position) { deposit(position) } else { None };
        view.set(position, mixed.unwrap_or(state!("betterend:brimstone")));
        return;
    }
    view.set(position, with(state!("betterend:brimstone"), "active", "true"));
    for side in Direction::ALL {
        if view.random().next_int_bounded(16) != 0 {
            continue;
        }
        let at = side.relative(position);
        let replaced = view.block(at);
        if is_water_block(replaced) {
            let is_wet = fluid(replaced).is_source_of(FluidKind::Water);
            let age = view.random().next_int_bounded(3).to_string();
            let crystal = with(with(state!("betterend:sulphur_crystal"), "facing", side.name()), "age", &age);
            view.set(at, with(crystal, "waterlogged", if is_wet { "true" } else { "false" }));
        }
    }
}

fn place_spikes<L: TemplateLevel>(view: &mut View<L>, part: &Part) {
    let ([min_x, min_y, min_z], [max_x, max_y, max_z]) = (part.min, part.max);
    for _ in 0..(max_x - min_x + 1) * (max_z - min_z + 1) / 24 {
        let x = between(min_x, max_x, view.random());
        let z = between(min_z, max_z, view.random());
        let hangs = view.random().next_boolean();
        let mut surface = None;
        let mut found = 0;
        for y in min_y + 1..max_y {
            let anchor = if hangs { y + 1 } else { y - 1 };
            if view.is_air([x, y, z]) && anchors_spikes(view.block([x, anchor, z])) {
                found += 1;
                if view.random().next_int_bounded(found) == 0 {
                    surface = Some(y);
                }
            }
        }
        let Some(y) = surface else {
            continue;
        };
        for _ in 0..1 + view.random().next_int_bounded(4) {
            let x = x + between(-2, 2, view.random());
            let z = z + between(-2, 2, view.random());
            if (min_x..=max_x).contains(&x) && (min_z..=max_z).contains(&z) {
                place_spike(view, [x, y, z], hangs, [min_y, max_y]);
            }
        }
    }
}

fn place_spike<L: TemplateLevel>(view: &mut View<L>, [x, open, z]: [i32; 3], hangs: bool, [lowest, highest]: [i32; 2]) {
    let grow = if hangs { -1 } else { 1 };
    if !anchors_spikes(view.block([x, open - grow, z])) {
        return;
    }
    let length = 1 + view.random().next_int_bounded(3);
    for index in 0..length {
        let position = [x, open + grow * index, z];
        if !(lowest..=highest).contains(&position[1]) || !view.is_air(position) {
            return;
        }
        let thickness = if index == length - 1 { "tip" } else if index == 0 { "base" } else { "middle" };
        let spike = with(state!("minecraft:sulfur_spike"), "vertical_direction", if hangs { "down" } else { "up" });
        view.set(position, with(spike, "thickness", thickness));
    }
}

fn place_vent<L: TemplateLevel>(view: &mut View<L>, [x, mut y, z]: [i32; 3], [dx, dz]: [i32; 2]) {
    let height = floor(f64::from(3.0 - length_2d(dx as f32, dz as f32))) + view.random().next_int_bounded(2);
    if height <= 0 {
        return;
    }
    let mut ground = view.block([x, y, z]);
    while !fluid(ground).is_empty() || known().water_plant.contains(ground.block()) {
        y -= 1;
        if y <= view.min_y() {
            return;
        }
        ground = view.block([x, y, z]);
    }
    if !is_end_stone(ground) || is_vent(view.block([x, y + 1, z])) {
        return;
    }
    let mut sides = HORIZONTAL;
    for _ in 0..=height {
        view.set([x, y, z], state!("betterend:sulphuric_rock"));
        shuffle(&mut sides, view.random());
        for side in sides {
            let at = side.relative([x, y, z]);
            if view.random().next_boolean() && is_water_block(view.block(at)) {
                view.set(at, with(state!("betterend:tube_worm"), "facing", side.name()));
            }
        }
        y += 1;
    }
    let is_wet = view.fluid([x, y, z]).is_source_of(FluidKind::Water);
    view.set([x, y, z], with(state!("betterend:hydrothermal_vent"), "waterlogged", if is_wet { "true" } else { "false" }));
    y += 1;
    while y <= view.max_y() && is_water_block(view.block([x, y, z])) {
        view.set([x, y, z], state!("betterend:vent_bubble_column"));
        let delay = between(8, 32, view.random());
        view.level().schedule_tick([x, y, z], block!("betterend:vent_bubble_column"), delay);
        y += 1;
    }
}
