//! `SteppedSkirt`: how the ground steps down away from a lake.

use calcite_data::BlockState;
use calcite_worldgen::feature::betterend::ground::{is_leaves, known, replaceable_or_plant};
use calcite_worldgen::feature::traits::fluid;
use calcite_worldgen::noise::OpenSimplexNoise;
use calcite_worldgen::template::TemplateLevel;

use super::view::View;

const FLUSH: f64 = 3.0;
const STEP: f64 = 2.0;
const JITTER: f64 = 1.5;

/// How high the ground stands so far out from the water.
pub fn height(noise: &OpenSimplexNoise, [x, z]: [i32; 2], out: f64, high: i32) -> i32 {
    let jitter = noise.eval(f64::from(x) * 0.05, f64::from(z) * 0.05, 400.0) * JITTER;
    let past = out - FLUSH + jitter;
    if past <= 0.0 { high } else { high - (past / STEP).floor() as i32 }
}

pub fn taper(ground: i32, profile: i32, most: i32) -> i32 {
    let excess = profile - ground;
    match excess {
        ..=0 => ground,
        _ if excess <= most => ground + excess,
        _ => ground + (2 * most - excess).max(0),
    }
}

pub fn passable(state: BlockState) -> bool {
    state.is_air() || replaceable_or_plant(state) || is_leaves(state)
}

/// What is under a column.
pub struct Ground {
    pub ground: Option<i32>,
    pub fluid_top: Option<i32>,
    under: BlockState,
}

impl Ground {
    pub fn probe<L: TemplateLevel>(view: &View<L>, [x, from, z]: [i32; 3], depth: i32) -> Ground {
        let (mut ground, mut fluid_top) = (None, None);
        for y in ((from - depth).max(view.min_y()) + 1..=from).rev() {
            let state = view.block([x, y, z]);
            if !fluid(state).is_empty() {
                fluid_top = fluid_top.or(Some(y));
            } else if !passable(state) {
                ground = Some(y);
                break;
            }
        }
        let under = ground.map_or(known().end_stone, |y| {
            let (state, below) = (view.block([x, y, z]), view.block([x, y - 1, z]));
            if fluid(below).is_empty() && below.light().can_occlude() && !passable(below) {
                below.block().default_state()
            } else if state.light().can_occlude() {
                state.block().default_state()
            } else {
                known().end_stone
            }
        });
        Ground { ground, fluid_top, under }
    }

    pub fn reference(&self) -> Option<i32> {
        self.fluid_top.or(self.ground)
    }

    /// Fills a column down to what is under it.
    pub fn fill<L: TemplateLevel>(&self, view: &mut View<L>, [x, top, z]: [i32; 3], top_block: BlockState, shell: i32) {
        let Some(bottom) = self.ground.map(|y| y + 1).or(self.fluid_top.map(|y| y - shell + 1)) else {
            return;
        };
        for y in (bottom..=top).rev() {
            let state = view.block([x, y, z]);
            let gives_way = if fluid(state).is_empty() { passable(state) } else { self.fluid_top.is_some() };
            if gives_way {
                view.set([x, y, z], if y == top { top_block } else { self.under });
            }
        }
    }
}

/// How the ground under a lake's edge is closed: `findGroundBelow`, `fillDownToGround` and `fillBelow`, which both
/// lakes have.
pub enum Below {
    Nothing,
    Fluid,
    Ground(i32),
}

fn is_open(state: BlockState) -> bool {
    state.is_air() || replaceable_or_plant(state)
}

pub fn find_below<L: TemplateLevel>(view: &View<L>, [x, from, z]: [i32; 3], depth: i32) -> Below {
    for y in ((from - depth).max(view.min_y()) + 1..=from).rev() {
        let state = view.block([x, y, z]);
        if !fluid(state).is_empty() {
            return Below::Fluid;
        }
        if !is_open(state) {
            return Below::Ground(y);
        }
    }
    Below::Nothing
}

const MOST_AIR: i32 = 4;
const BRIDGED: i32 = 8;
const SHELL: i32 = 4;

pub fn fill_down<L: TemplateLevel>(view: &mut View<L>, [x, from, z]: [i32; 3]) {
    let lowest = (from - MOST_AIR).max(view.min_y());
    for y in (lowest..=from).rev() {
        let state = view.block([x, y, z]);
        if !fluid(state).is_empty() {
            return;
        }
        if !is_open(state) {
            for y in y..=from {
                view.set([x, y, z], known().end_stone);
            }
            return;
        }
    }
}

/// Closes the ground under the water of a column whose surface is wet. False if it is not.
pub fn close_under_water<L: TemplateLevel>(view: &mut View<L>, [x, surface, z]: [i32; 3], depth: i32) -> bool {
    if view.fluid([x, surface, z]).is_empty() {
        return false;
    }
    let mut bottom = surface;
    while bottom - 1 > view.min_y() && !view.fluid([x, bottom - 1, z]).is_empty() {
        bottom -= 1;
    }
    let from = bottom - 1;
    let stop = match find_below(view, [x, from, z], depth) {
        Below::Ground(y) if from - y <= BRIDGED => y,
        _ => from - SHELL,
    };
    for y in (stop + 1..=from).rev() {
        let state = view.block([x, y, z]);
        if !fluid(state).is_empty() || !is_open(state) {
            break;
        }
        view.set([x, y, z], known().end_stone);
    }
    true
}
