use fearless_simd::prelude::*;
use fearless_simd::{Level, dispatch, f32x8};

use super::band::{Band, CORNER_SIDE, Corners};
use super::bounds::Choices;
use super::plan::{CELL, CellPlan, MAX_STEPS, Step};
use super::{CELL_COLUMNS, CELL_SIDE, LAYERS, Output, SIDE};

const COLUMNS_IN_CELL: usize = CELL_SIDE * CELL_SIDE;
const ACROSS: [[f32; 2]; CELL_SIDE] = [[1.0, 0.0], [0.75, 0.25], [0.5, 0.5], [0.25, 0.75]];
const UP: [f32; LAYERS] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
const PER_BLOCK_UP: f32 = 1.0 / CELL[1] as f32;

type Cell<S> = [f32x8<S>; COLUMNS_IN_CELL];

pub(super) fn fill(plan: &CellPlan, band: &Band, choices: &[Choices; CELL_COLUMNS], output: &mut Output) {
    let level = Level::new();
    dispatch!(level, simd => fill_all(simd, plan, band, choices, output));
}

#[inline(always)]
fn fill_all<S: Simd>(simd: S, plan: &CellPlan, band: &Band, choices: &[Choices; CELL_COLUMNS], output: &mut Output) {
    let mut values = [[f32x8::splat(simd, 0.0); COLUMNS_IN_CELL]; MAX_STEPS];
    for (column, choices) in choices.iter().enumerate() {
        for layer in 0..band.layers {
            if choices.needed[plan.result()] >> layer & 1 == 0 {
                output.settle(column, layer, choices.positive >> layer & 1 != 0);
                continue;
            }
            let cell = evaluate(simd, plan, band, choices, (column, layer), &mut values);
            for (within, &row) in cell.iter().enumerate() {
                let positive = row.simd_gt(f32x8::splat(simd, 0.0)).to_bitmask() as u8;
                let mut found = [0.0; LAYERS];
                row.store_slice(&mut found);
                output.set(column, layer, within, &found, positive);
            }
        }
    }
}

#[inline(always)]
fn evaluate<'v, S: Simd>(
    simd: S,
    plan: &CellPlan,
    band: &Band,
    choices: &Choices,
    (column, layer): (usize, usize),
    values: &'v mut [Cell<S>; MAX_STEPS],
) -> &'v Cell<S> {
    let mut sources = [0u8; MAX_STEPS];
    let has = |mask: &[u8; MAX_STEPS], at: usize| mask[at] >> layer & 1 != 0;
    let steps = &plan.steps[..plan.steps.len().min(MAX_STEPS)];
    for (at, step) in steps.iter().enumerate() {
        if !has(&choices.needed, at) {
            continue;
        }
        let same = match *step {
            Step::Min(left, _) | Step::Max(left, _) if has(&choices.first, at) => Some(left),
            Step::Min(_, right) | Step::Max(_, right) if has(&choices.second, at) => Some(right),
            Step::Range { inside, .. } if has(&choices.first, at) => Some(inside),
            Step::Range { outside, .. } if has(&choices.second, at) => Some(outside),
            _ => None,
        };
        if let Some(same) = same {
            sources[at] = sources[usize::from(same)];
            continue;
        }
        sources[at] = at as u8;
        let (known, rest) = values.split_at_mut(at);
        run(simd, step, band, (column, layer), |register| &known[usize::from(sources[usize::from(register)])], &mut rest[0]);
    }
    &values[usize::from(sources[plan.result()])]
}

#[inline(always)]
fn run<'k, S: Simd>(simd: S, step: &Step, band: &Band, (column, layer): (usize, usize), of: impl Fn(u8) -> &'k Cell<S>, out: &mut Cell<S>) {
    let splat = |value: f32| f32x8::splat(simd, value);
    match *step {
        Step::Corners(leaf) => interpolate(simd, &band.corners[usize::from(leaf)], (column, layer), out),
        Step::Rows(leaf) => *out = [f32x8::from_slice(simd, &band.rows[usize::from(leaf)].values[layer]); COLUMNS_IN_CELL],
        Step::Constant(value) => *out = [splat(value); COLUMNS_IN_CELL],
        Step::Abs(input) => map(of(input), out, |value| value.abs()),
        Step::Squeeze(input) => map(of(input), out, |value| {
            let held = clamp(value, splat(-1.0), splat(1.0));
            held / splat(2.0) - held * held * held / splat(24.0)
        }),
        Step::ConstAdd(input, constant) => map(of(input), out, |value| value + splat(constant)),
        Step::ConstSub(constant, input) => map(of(input), out, |value| splat(constant) - value),
        Step::ConstMul(input, constant) => map(of(input), out, |value| value * splat(constant)),
        Step::Clamp(input, low, high) => map(of(input), out, |value| clamp(value, splat(low), splat(high))),
        Step::Add(left, right) => zip(of(left), of(right), out, |left, right| left + right),
        Step::Min(left, right) => zip(of(left), of(right), out, |left, right| right.simd_lt(left).select(right, left)),
        Step::Max(left, right) => zip(of(left), of(right), out, |left, right| right.simd_gt(left).select(right, left)),
        Step::Range { input, min, max, inside, outside } => {
            let (input, inside, outside) = (of(input), of(inside), of(outside));
            for (at, out) in out.iter_mut().enumerate() {
                let is_inside = input[at].simd_ge(splat(min)) & input[at].simd_lt(splat(max));
                *out = is_inside.select(inside[at], outside[at]);
            }
        }
    }
}

#[inline(always)]
fn clamp<S: Simd>(value: f32x8<S>, low: f32x8<S>, high: f32x8<S>) -> f32x8<S> {
    value.simd_lt(low).select(low, value.simd_gt(high).select(high, value))
}

#[inline(always)]
fn map<S: Simd>(input: &Cell<S>, out: &mut Cell<S>, op: impl Fn(f32x8<S>) -> f32x8<S>) {
    for (out, &value) in out.iter_mut().zip(input) {
        *out = op(value);
    }
}

#[inline(always)]
fn zip<S: Simd>(left: &Cell<S>, right: &Cell<S>, out: &mut Cell<S>, op: impl Fn(f32x8<S>, f32x8<S>) -> f32x8<S>) {
    for ((out, &left), &right) in out.iter_mut().zip(left).zip(right) {
        *out = op(left, right);
    }
}

#[inline(always)]
fn interpolate<S: Simd>(simd: S, corners: &Corners, (column, layer): (usize, usize), out: &mut Cell<S>) {
    let near = column / CELL_SIDE * CORNER_SIDE + column % CELL_SIDE;
    let ends = |corner: usize| [corners.below[corner][layer], corners.above[corner][layer]];
    let (west_north, west_south) = (ends(near), ends(near + 1));
    let (east_north, east_south) = (ends(near + CORNER_SIDE), ends(near + CORNER_SIDE + 1));
    let up = f32x8::from_slice(simd, &UP);
    let mut rows = out.iter_mut();
    for [west, east] in ACROSS {
        let north: [f32; 2] = std::array::from_fn(|end| west * west_north[end] + east * east_north[end]);
        let south: [f32; 2] = std::array::from_fn(|end| west * west_south[end] + east * east_south[end]);
        for ([from_north, from_south], row) in ACROSS.into_iter().zip(rows.by_ref().take(CELL_SIDE)) {
            let below = from_north * north[0] + from_south * south[0];
            let above = from_north * north[1] + from_south * south[1];
            let step = (above - below) * PER_BLOCK_UP;
            *row = f32x8::splat(simd, below) + f32x8::splat(simd, step) * up;
        }
    }
}

pub(super) const fn block_column(cell_column: usize, within: usize) -> usize {
    let x = cell_column / CELL_SIDE * CELL_SIDE + within / CELL_SIDE;
    let z = cell_column % CELL_SIDE * CELL_SIDE + within % CELL_SIDE;
    x * SIDE + z
}
