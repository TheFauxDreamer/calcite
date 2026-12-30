mod band;
mod bounds;
mod fill;
mod plan;

pub(crate) use plan::CellPlan;

use crate::context::SamplerContext;
use crate::sampler::Program;
use crate::volume::Volume;
use band::{Band, CORNER_SIDE, CORNERS, Corners, Rows};
use bounds::Choices;
use fill::block_column;
use plan::CELL;

pub(crate) const BAND_BLOCKS: usize = LAYERS * CELL[1] as usize;
pub(crate) const POSITIVE_NOWHERE: Positive = [0; SIDE * SIDE];
const LAYERS: usize = 8;
const SIDE: usize = 16;
const CELL_SIDE: usize = 4;
const CELL_COLUMNS: usize = CELL_SIDE * CELL_SIDE;

pub(crate) type Positive = [u64; SIDE * SIDE];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wish {
    NotPositive,
    Positive,
    Sign,
}

struct Output<'o> {
    values: &'o mut [f32],
    size_y: usize,
    bottom: i32,
    positive: &'o mut Positive,
}

impl Output<'_> {
    #[inline(always)]
    fn settle(&mut self, cell_column: usize, layer: usize, positive: bool) {
        if positive {
            for within in 0..CELL_COLUMNS {
                self.mark(block_column(cell_column, within), layer, u8::MAX);
            }
        }
    }

    #[inline(always)]
    fn mark(&mut self, column: usize, layer: usize, positive: u8) {
        self.positive[column] |= u64::from(positive) << (layer * LAYERS);
    }

    #[inline(always)]
    fn set(&mut self, cell_column: usize, layer: usize, within: usize, values: &[f32; LAYERS], positive: u8) {
        let column = block_column(cell_column, within);
        self.mark(column, layer, positive);
        let bottom = self.bottom + (layer * LAYERS) as i32;
        let blocks = &mut self.values[column * self.size_y..(column + 1) * self.size_y];
        if bottom >= 0
            && let Some(blocks) = blocks.get_mut(bottom as usize..bottom as usize + LAYERS)
        {
            blocks.copy_from_slice(values);
            return;
        }
        for (y, &value) in (bottom..).zip(values) {
            if let Some(block) = usize::try_from(y).ok().and_then(|y| blocks.get_mut(y)) {
                *block = value;
            }
        }
    }
}

pub(crate) struct CellSampler<'p> {
    program: &'p Program,
    plan: &'p CellPlan,
    band: Band,
    tops: Vec<Option<[f32; CORNERS]>>,
    choices: Box<[Choices; CELL_COLUMNS]>,
}

#[derive(Clone, Copy)]
pub(crate) struct BandAt {
    pub(crate) min: [i32; 3],
    pub(crate) layers: usize,
    pub(crate) ends_on_corners: bool,
}

impl<'p> CellSampler<'p> {
    pub(crate) fn fits(volume: &Volume) -> bool {
        [volume.size_x, volume.size_z] == [SIDE as i32; 2]
            && [volume.step_x, volume.step_y, volume.step_z] == [1; 3]
            && volume.min_x.rem_euclid(CELL[0]) == 0
            && volume.min_z.rem_euclid(CELL[2]) == 0
    }

    pub(crate) fn new(program: &'p Program, plan: &'p CellPlan) -> CellSampler<'p> {
        CellSampler {
            program,
            plan,
            band: Band { layers: LAYERS, corners: vec![Corners::unknown(); plan.corners.len()], rows: vec![Rows::unknown(); plan.rows.len()] },
            tops: vec![None; plan.corners.len()],
            choices: Box::new([Choices::NONE; CELL_COLUMNS]),
        }
    }

    pub(crate) fn skip(&mut self) {
        self.tops.fill(None);
    }

    pub(crate) fn sample(&mut self, ctx: &mut SamplerContext, at: BandAt, wish: Wish, (values, volume): (&mut [f32], &Volume), positive: &mut Positive) -> bool {
        self.start(ctx, at);
        if wish == Wish::Sign && self.plan.first_bounds_all && self.none_positive(ctx, at) {
            return false;
        }
        while let Some(leaf) = bounds::choose(self.plan, &self.band, wish, &mut self.choices) {
            let rows = self.rows(at, leaf);
            let volume = corner_volume(at, rows);
            let mut corners = ctx.take(volume.len());
            self.program.sample_corners(ctx, self.plan.corners[leaf], &mut corners, &volume);
            self.keep_leaf(at, leaf, &corners, rows);
            ctx.give(corners);
        }
        for (top, corners) in self.tops.iter_mut().zip(&self.band.corners) {
            *top = corners.known.then(|| corners.below.map(|layers| layers[0]));
        }
        let mut output = Output { values, size_y: volume.size_y as usize, bottom: at.min[1].wrapping_sub(volume.min_y), positive };
        fill::fill(self.plan, &self.band, &self.choices, &mut output);
        true
    }

    pub(crate) fn sample_positive(&mut self, ctx: &mut SamplerContext, values: &mut [f32], volume: &Volume) -> bool {
        values.fill(0.0);
        let cell_y = |y: i32| y.div_euclid(CELL[1]);
        let (lowest, mut layers) = (cell_y(volume.min_y), (cell_y(volume.max_y()) - cell_y(volume.min_y) + 1) as usize);
        let mut ends_on_corners = volume.max_y().rem_euclid(CELL[1]) == 0;
        let mut positive = POSITIVE_NOWHERE;
        while layers > 0 {
            let band = (layers - 1) % LAYERS + 1;
            layers -= band;
            let min = [volume.min_x, (lowest + layers as i32) * CELL[1], volume.min_z];
            self.sample(ctx, BandAt { min, layers: band, ends_on_corners }, Wish::Positive, (values, volume), &mut positive);
            ends_on_corners = false;
        }
        positive != POSITIVE_NOWHERE && values.iter().any(|&value| value > 0.0)
    }

    fn none_positive(&mut self, ctx: &mut SamplerContext, at: BandAt) -> bool {
        let rows = self.rows(at, 0);
        let volume = corner_volume(at, rows);
        let mut values = ctx.take(volume.len());
        let none = self.program.sample_or_all_nonpositive(ctx, self.plan.corners[0], &mut values, &volume);
        let none_above = self.tops[0].is_none_or(|top| top.iter().all(|&value| value <= 0.0));
        if none && none_above {
            self.skip();
        } else if !none {
            self.keep_leaf(at, 0, &values, rows);
        }
        ctx.give(values);
        none && none_above
    }

    fn start(&mut self, ctx: &mut SamplerContext, BandAt { min: [x, y, z], layers, .. }: BandAt) {
        self.band.layers = layers;
        self.band.corners.iter_mut().for_each(Corners::forget);
        if self.plan.rows.is_empty() {
            return;
        }
        let volume = Volume::blocks([1, layers as i32 * CELL[1], 1], [x, y, z]);
        let mut values = ctx.take(volume.len());
        for (rows, &node) in self.band.rows.iter_mut().zip(&self.plan.rows) {
            self.program.sample_volume(ctx, node, &mut values, &volume);
            rows.set(&values);
        }
        ctx.give(values);
    }

    fn rows(&self, at: BandAt, leaf: usize) -> usize {
        at.layers + usize::from(self.tops[leaf].is_none() && !at.ends_on_corners)
    }

    fn keep_leaf(&mut self, at: BandAt, leaf: usize, values: &[f32], rows: usize) {
        let corners = &mut self.band.corners[leaf];
        for (column, values) in values.chunks_exact(rows).enumerate() {
            let top = self.tops[leaf].map_or(values[rows - 1], |top| top[column]);
            corners.set(column, &values[..at.layers], top);
        }
        corners.finish();
    }
}

fn corner_volume(at: BandAt, rows: usize) -> Volume {
    Volume::stepped([CORNER_SIDE as i32, rows as i32, CORNER_SIDE as i32], at.min, CELL)
}
