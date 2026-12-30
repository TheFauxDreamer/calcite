use fearless_simd::prelude::*;
use fearless_simd::{Level, dispatch, f32x8};

use super::band::{Band, CORNER_SIDE, Corners, Rows};
use super::plan::{CellPlan, MAX_STEPS, Step};
use super::{CELL_COLUMNS, CELL_SIDE, LAYERS, Wish};

const ROUNDING: f32 = 1.0e-6;
const SQUEEZED_LEAST: f32 = 0.45;
const SQUEEZED_MOST: f32 = 0.5;

#[derive(Clone, Copy)]
pub(super) struct Choices {
    pub(super) needed: [u8; MAX_STEPS],
    pub(super) first: [u8; MAX_STEPS],
    pub(super) second: [u8; MAX_STEPS],
    pub(super) positive: u8,
}

impl Choices {
    pub(super) const NONE: Choices = Choices { needed: [0; MAX_STEPS], first: [0; MAX_STEPS], second: [0; MAX_STEPS], positive: 0 };
}

#[derive(Clone, Copy)]
struct Bounds<S: Simd> {
    low: f32x8<S>,
    high: f32x8<S>,
}

pub(super) fn first_leaf_bounds_all(plan: &CellPlan) -> bool {
    let mut corners = vec![Corners::unknown(); plan.corners.len()];
    for column in 0..CORNER_SIDE * CORNER_SIDE {
        corners[0].set(column, &[-1.0; LAYERS], -1.0);
    }
    corners[0].finish();
    for highs in &mut corners[0].low {
        *highs = [f32::NEG_INFINITY; LAYERS];
    }
    for highs in &mut corners[0].high {
        *highs = [0.0; LAYERS];
    }
    let band = Band { layers: LAYERS, corners, rows: vec![Rows::unknown(); plan.rows.len()] };
    let mut choices = [Choices::NONE; CELL_COLUMNS];
    choose(plan, &band, Wish::Sign, &mut choices);
    choices.iter().all(|choices| choices.needed[plan.result()] == 0)
}

pub(super) fn choose(plan: &CellPlan, band: &Band, wish: Wish, choices: &mut [Choices; CELL_COLUMNS]) -> Option<usize> {
    let level = Level::new();
    let missing = dispatch!(level, simd => choose_all(simd, plan, band, wish, choices));
    (missing != 0).then(|| missing.trailing_zeros() as usize)
}

#[inline(always)]
fn choose_all<S: Simd>(simd: S, plan: &CellPlan, band: &Band, wish: Wish, choices: &mut [Choices; CELL_COLUMNS]) -> u32 {
    let mut missing = 0;
    for (column, choices) in choices.iter_mut().enumerate() {
        missing |= choose_column(simd, plan, band, wish, column, choices);
    }
    missing
}

#[inline(always)]
fn choose_column<S: Simd>(simd: S, plan: &CellPlan, band: &Band, wish: Wish, column: usize, choices: &mut Choices) -> u32 {
    let steps = &plan.steps[..plan.steps.len().min(MAX_STEPS)];
    let zero = f32x8::splat(simd, 0.0);
    let mut bounds = [Bounds { low: zero, high: zero }; MAX_STEPS];
    for (at, step) in steps.iter().enumerate() {
        let (found, first, second) = bounds_of(simd, step, band, column, &bounds);
        bounds[at] = found;
        choices.first[at] = first;
        choices.second[at] = second;
    }
    let result = bounds[steps.len() - 1];
    let positive = result.low.simd_gt(zero).to_bitmask() as u8;
    let not_positive = result.high.simd_le(zero).to_bitmask() as u8;
    let settled = match wish {
        Wish::NotPositive => positive,
        Wish::Positive => not_positive,
        Wish::Sign => positive | not_positive,
    };
    choices.positive = positive;
    choices.needed = [0; MAX_STEPS];
    choices.needed[steps.len() - 1] = !settled & (u8::MAX >> (LAYERS - band.layers));
    let mut missing = 0;
    for (at, step) in steps.iter().enumerate().rev() {
        let needed = choices.needed[at];
        if needed == 0 {
            continue;
        }
        let (unless_first, unless_second) = (needed & !choices.first[at], needed & !choices.second[at]);
        match *step {
            Step::Corners(leaf) => missing |= u32::from(!band.corners[usize::from(leaf)].known) << leaf,
            Step::Rows(_) | Step::Constant(_) => {}
            Step::Abs(input) | Step::Squeeze(input) | Step::ConstAdd(input, _) | Step::ConstSub(_, input) | Step::ConstMul(input, _) | Step::Clamp(input, ..) => {
                choices.needed[usize::from(input)] |= needed;
            }
            Step::Add(left, right) => {
                choices.needed[usize::from(left)] |= needed;
                choices.needed[usize::from(right)] |= needed;
            }
            Step::Min(left, right) | Step::Max(left, right) => {
                choices.needed[usize::from(left)] |= unless_second;
                choices.needed[usize::from(right)] |= unless_first;
            }
            Step::Range { input, inside, outside, .. } => {
                choices.needed[usize::from(input)] |= unless_first & unless_second;
                choices.needed[usize::from(inside)] |= unless_second;
                choices.needed[usize::from(outside)] |= unless_first;
            }
        }
    }
    missing
}

#[inline(always)]
fn bounds_of<S: Simd>(simd: S, step: &Step, band: &Band, column: usize, known: &[Bounds<S>; MAX_STEPS]) -> (Bounds<S>, u8, u8) {
    let of = |register: u8| known[usize::from(register) % MAX_STEPS];
    let splat = |value: f32| f32x8::splat(simd, value);
    let zero = splat(0.0);
    let bounds = match *step {
        Step::Corners(leaf) => corner_bounds(simd, &band.corners[usize::from(leaf)], column),
        Step::Rows(leaf) => {
            let rows = &band.rows[usize::from(leaf)];
            Bounds { low: f32x8::from_slice(simd, &rows.low), high: f32x8::from_slice(simd, &rows.high) }
        }
        Step::Constant(value) => Bounds { low: splat(value), high: splat(value) },
        Step::Abs(input) => {
            let Bounds { low, high } = of(input);
            let (low_size, high_size) = (low.abs(), high.abs());
            let same_side = low.simd_gt(zero) | high.simd_lt(zero);
            Bounds { low: same_side.select(low_size.min(high_size), zero), high: low_size.max(high_size) }
        }
        Step::Squeeze(input) => {
            let Bounds { low, high } = of(input);
            let (least, most) = (splat(SQUEEZED_LEAST), splat(SQUEEZED_MOST));
            let held = |value: f32x8<S>| value.max(splat(-1.0)).min(splat(1.0));
            Bounds {
                low: held(low) * low.simd_gt(zero).select(least, most),
                high: held(high) * high.simd_gt(zero).select(most, least),
            }
        }
        Step::ConstAdd(input, constant) => {
            let Bounds { low, high } = of(input);
            Bounds { low: low + splat(constant), high: high + splat(constant) }
        }
        Step::ConstSub(constant, input) => {
            let Bounds { low, high } = of(input);
            Bounds { low: splat(constant) - high, high: splat(constant) - low }
        }
        Step::ConstMul(input, constant) => {
            let Bounds { low, high } = of(input);
            let (low, high) = (low * splat(constant), high * splat(constant));
            if constant < 0.0 { Bounds { low: high, high: low } } else { Bounds { low, high } }
        }
        Step::Clamp(input, least, most) => {
            let Bounds { low, high } = of(input);
            let held = |value: f32x8<S>| value.max(splat(least)).min(splat(most));
            Bounds { low: held(low), high: held(high) }
        }
        Step::Add(left, right) => {
            let (left, right) = (of(left), of(right));
            Bounds { low: left.low + right.low, high: left.high + right.high }
        }
        Step::Min(left, right) => {
            let (left, right) = (of(left), of(right));
            let first = left.high.simd_le(right.low).to_bitmask() as u8;
            let second = right.high.simd_lt(left.low).to_bitmask() as u8;
            return (Bounds { low: left.low.min(right.low), high: left.high.min(right.high) }, first, second);
        }
        Step::Max(left, right) => {
            let (left, right) = (of(left), of(right));
            let first = left.low.simd_ge(right.high).to_bitmask() as u8;
            let second = right.low.simd_gt(left.high).to_bitmask() as u8;
            return (Bounds { low: left.low.max(right.low), high: left.high.max(right.high) }, first, second);
        }
        Step::Range { input, min, max, inside, outside } => {
            let (input, inside, outside) = (of(input), of(inside), of(outside));
            let is_inside = input.low.simd_ge(splat(min)) & input.high.simd_lt(splat(max));
            let is_outside = input.high.simd_lt(splat(min)) | input.low.simd_ge(splat(max));
            let low = is_inside.select(inside.low, is_outside.select(outside.low, inside.low.min(outside.low)));
            let high = is_inside.select(inside.high, is_outside.select(outside.high, inside.high.max(outside.high)));
            return (Bounds { low, high }, is_inside.to_bitmask() as u8, is_outside.to_bitmask() as u8);
        }
    };
    (bounds, 0, 0)
}

#[inline(always)]
fn corner_bounds<S: Simd>(simd: S, corners: &Corners, column: usize) -> Bounds<S> {
    let near = column / CELL_SIDE * CORNER_SIDE + column % CELL_SIDE;
    let around = [near, near + 1, near + CORNER_SIDE, near + CORNER_SIDE + 1];
    let [a, b, c, d] = around.map(|corner| f32x8::from_slice(simd, &corners.low[corner]));
    let low = a.min(b).min(c.min(d));
    let [a, b, c, d] = around.map(|corner| f32x8::from_slice(simd, &corners.high[corner]));
    let high = a.max(b).max(c.max(d));
    let rounding = f32x8::splat(simd, ROUNDING);
    Bounds { low: low - low.abs() * rounding, high: high + high.abs() * rounding }
}
