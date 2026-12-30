
use calcite_data::BlockState;
use calcite_random::{PositionalRandomFactory, RandomSource};

use crate::base_column::NoiseColumn;
use crate::compile::Function;
use crate::context::SamplerContext;
use crate::key_hasher::FastMap;
use crate::mth::{block_key, block_key_x, block_key_y, block_key_z};
use crate::random_state::RandomState;
use crate::seeding::Positional;
use crate::volume::Volume;

use super::{FluidPicker, FluidStatus, Samplers};
use cells::{Cell, Cells};
use nearest::{CANDIDATES, order_of};

mod cell_fluid;
mod cells;
mod nearest;

const X_RANGE: i32 = 10;
const Y_RANGE: i32 = 9;
const Z_RANGE: i32 = 10;
const Y_SPACING: i32 = 12;
const SAMPLE_OFFSET_X: i32 = -5;
const SAMPLE_OFFSET_Y: i32 = 1;
const SAMPLE_OFFSET_Z: i32 = -5;
const SURFACE_OFFSET: i32 = 8;
const FLOWING_UPDATE_DIFF: i32 = 44;
const SIMILARITY_ZERO_DIFF: i32 = 25;
const BARRIER: usize = 0;
const FLOODEDNESS: usize = 1;
const SPREAD: usize = 2;
const LAVA: usize = 3;
const EXCLUSION: usize = 4;
const SURFACE_LEVEL: usize = 5;

const VISITS_BEFORE_SETTLING: u32 = 12;
const DRY_ABOVE_LEVEL: i32 = 5;
const NOWHERE: FluidStatus = FluidStatus { level: i32::MIN, fluid: BlockState::AIR };

pub struct NoiseBasedAquifer {
    functions: [Function; 6],
    random: Positional,
    picker: FluidPicker,
    statuses: Vec<Option<FluidStatus>>,
    locations: Vec<i64>,
    should_schedule_fluid_update: bool,
    skip_sampling_above_y: i32,
    min_grid: [i32; 3],
    grid_size_x: i32,
    grid_size_z: i32,
    surface_levels: FastMap<i64, i32>,
    cells: Cells,
}

impl NoiseBasedAquifer {
    pub(super) fn new(
        state: &RandomState,
        ctx: &mut SamplerContext,
        functions: [Function; 6],
        picker: FluidPicker,
        volume: &Volume,
    ) -> NoiseBasedAquifer {
        let min_grid = [
            grid_x(volume.min_x.wrapping_add(SAMPLE_OFFSET_X)),
            grid_y(volume.min_y.wrapping_add(SAMPLE_OFFSET_Y)) - 1,
            grid_x(volume.min_z.wrapping_add(SAMPLE_OFFSET_Z)),
        ];
        let max_grid_x = grid_x(volume.max_x().wrapping_add(SAMPLE_OFFSET_X)) + 1;
        let max_grid_y = grid_y(volume.max_y().wrapping_add(SAMPLE_OFFSET_Y)) + 1;
        let max_grid_z = grid_x(volume.max_z().wrapping_add(SAMPLE_OFFSET_Z)) + 1;
        let grid_size_x = max_grid_x - min_grid[0] + 1;
        let grid_size_y = max_grid_y - min_grid[1] + 1;
        let grid_size_z = max_grid_z - min_grid[2] + 1;
        let total = (grid_size_x * grid_size_y * grid_size_z) as usize;
        let mut aquifer = NoiseBasedAquifer {
            functions,
            random: state.aquifer_random(),
            picker,
            statuses: vec![None; total],
            locations: vec![i64::MAX; total],
            should_schedule_fluid_update: false,
            skip_sampling_above_y: 0,
            min_grid,
            grid_size_x,
            grid_size_z,
            surface_levels: FastMap::default(),
            cells: Cells::new(total),
        };
        let max_surface = aquifer.max_surface_level(
            state,
            ctx,
            [from_grid_x(min_grid[0], 0), from_grid_x(min_grid[2], 0)],
            [from_grid_x(max_grid_x, 9), from_grid_x(max_grid_z, 9)],
        );
        let skip_grid_y = grid_y(max_surface + SURFACE_OFFSET + Y_SPACING) + 1;
        aquifer.skip_sampling_above_y = from_grid_y(skip_grid_y, 11) - 1;
        aquifer
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        let x = x - self.min_grid[0];
        let y = y - self.min_grid[1];
        let z = z - self.min_grid[2];
        ((y * self.grid_size_z + z) * self.grid_size_x + x) as usize
    }

    #[inline]
    pub(super) fn air_above_y(&self) -> i32 {
        self.skip_sampling_above_y.max(self.picker.air_above_y())
    }

    pub(super) fn should_schedule_fluid_update(&self) -> bool {
        self.should_schedule_fluid_update
    }

    #[inline(always)]
    fn uniform_block(&self, [x, y, z]: [i32; 3], status: FluidStatus) -> Option<BlockState> {
        let fluid_state = status.at(y);
        if fluid_state.block() != self.picker.water
            || self.picker.compute_fluid(x, y - 1, z).at(y - 1).block() != self.picker.lava
        {
            Some(fluid_state)
        } else {
            None
        }
    }

    pub(super) fn fill_column(
        &mut self,
        samplers: &mut Samplers,
        [x, min_y, z]: [i32; 3],
        step_y: i32,
        densities: &[f32],
        column: &mut NoiseColumn,
    ) {
        let skip_above = self.skip_sampling_above_y;
        let lava = self.picker.lava;
        let lava_state = self.picker.lava_state();
        let mut safe_until_y = i32::MIN;
        let mut safe_status = NOWHERE;
        column.fill_open(|index| {
            let y = min_y.wrapping_add((index as i32).wrapping_mul(step_y));
            let global = self.picker.compute_fluid(x, y, z);
            if y > skip_above {
                return (Some(global.at(y)), false);
            }
            if global.at(y).block() == lava {
                return (Some(lava_state), false);
            }
            if step_y == 1 && y <= safe_until_y {
                return (Some(safe_status.at(y)), false);
            }
            self.enter([x, y, z]);
            if y >= self.cells.cell().air_from {
                safe_until_y = self.cells.highest_y();
                safe_status = NOWHERE;
                return (Some(BlockState::AIR), false);
            }
            if let Some(fluid) = self.uniform_fluid([x, y, z]) {
                return (Some(fluid), false);
            }
            let (block, run_end, run_status) = self.compute_near_aquifers_run(samplers, [x, y, z], f64::from(densities[index]));
            if step_y == 1 && run_end > y {
                safe_until_y = run_end;
                safe_status = run_status;
            }
            (block, block.is_some_and(|block| block != BlockState::AIR) && self.should_schedule_fluid_update)
        });
    }

    #[inline]
    pub(super) fn compute_substance(&mut self, samplers: &mut Samplers, [x, y, z]: [i32; 3], density: f64) -> Option<BlockState> {
        if density > 0.0 {
            self.should_schedule_fluid_update = false;
            return None;
        }
        let global = self.picker.compute_fluid(x, y, z);
        if y > self.skip_sampling_above_y {
            self.should_schedule_fluid_update = false;
            return Some(global.at(y));
        }
        if global.at(y).block() == self.picker.lava {
            self.should_schedule_fluid_update = false;
            return Some(self.picker.lava_state());
        }
        self.enter([x, y, z]);
        if y >= self.cells.cell().air_from {
            self.should_schedule_fluid_update = false;
            return Some(BlockState::AIR);
        }
        if let Some(fluid) = self.uniform_fluid([x, y, z]) {
            self.should_schedule_fluid_update = false;
            return Some(fluid);
        }
        self.compute_near_aquifers_run(samplers, [x, y, z], density).0
    }

    pub(super) fn known_air_down_to(&self, [x, y, z]: [i32; 3]) -> i32 {
        if !self.cells.is_in([x, y, z]) {
            return y;
        }
        self.cells.cell().air_from.max(self.cells.lowest_y()).max(self.picker.lava_below_y()).min(y)
    }

    #[inline(always)]
    fn enter(&mut self, position: [i32; 3]) {
        if !self.cells.is_in(position) {
            self.enter_cell(position);
        }
    }

    fn enter_cell(&mut self, [x, y, z]: [i32; 3]) {
        let anchor = [grid_x(x + SAMPLE_OFFSET_X), grid_y(y + SAMPLE_OFFSET_Y), grid_x(z + SAMPLE_OFFSET_Z)];
        let index = self.index(anchor[0], anchor[1], anchor[2]);
        if !self.cells.has(index) {
            let grids: [[i32; 3]; CANDIDATES] =
                std::array::from_fn(|order| [anchor[0] + order as i32 / 6, anchor[1] + order as i32 / 2 % 3 - 1, anchor[2] + order as i32 % 2]);
            let sources = grids.map(|[x, y, z]| self.index(x, y, z));
            let locations = std::array::from_fn(|order| self.location(sources[order], grids[order]));
            self.cells.add(index, Cell::new(sources, locations));
        }
        self.cells.enter(index, [x, z], anchor[1].wrapping_mul(Y_SPACING).wrapping_sub(SAMPLE_OFFSET_Y));
    }

    fn settle(&mut self, samplers: &mut Samplers) {
        let statuses = self.cells.cell().sources.map(|source| self.status(samplers, source));
        let highest = statuses.iter().map(|status| status.level).fold(i32::MIN, i32::max);
        let uniform = statuses.iter().all(|&status| status == statuses[0]);
        let cell = self.cells.cell_mut();
        cell.settled = true;
        cell.uniform = uniform.then_some(statuses[0]);
        cell.air_from = if uniform { highest } else { highest.saturating_add(DRY_ABOVE_LEVEL) };
    }

    #[inline(always)]
    fn uniform_fluid(&self, position: [i32; 3]) -> Option<BlockState> {
        self.cells.cell().uniform.and_then(|status| self.uniform_block(position, status))
    }

    #[inline(never)]
    fn compute_near_aquifers_run(
        &mut self,
        samplers: &mut Samplers,
        [x, y, z]: [i32; 3],
        density: f64,
    ) -> (Option<BlockState>, i32, FluidStatus) {
        let cell = self.cells.cell_mut();
        if !cell.settled {
            cell.visits += 1;
            if cell.visits >= VISITS_BEFORE_SETTLING {
                self.settle(samplers);
            }
        }
        let [k0, k1] = self.cells.nearest_two(y);
        let d0 = (k0 >> 4) as i32;
        let d1 = (k1 >> 4) as i32;
        let c0 = self.cells.source_of(k0);
        let c1 = self.cells.source_of(k1);
        let status1 = self.status(samplers, c0);
        let diff12 = d1.wrapping_sub(d0);
        let fluid_state = status1.at(y);
        if diff12 >= SIMILARITY_ZERO_DIFF {
            if diff12 > FLOWING_UPDATE_DIFF {
                self.should_schedule_fluid_update = false;
                let dy_up = self.cells.highest_above(order_of(k0));
                let run_end = if dy_up <= 0 {
                    self.cells.highest_y()
                } else {
                    y.saturating_add((diff12 - (FLOWING_UPDATE_DIFF + 1)) / (2 * dy_up)).min(self.cells.highest_y())
                };
                return (Some(fluid_state), run_end, status1);
            }
            self.should_schedule_fluid_update = status1 != self.status(samplers, c1);
            return (Some(fluid_state), i32::MIN, NOWHERE);
        }
        if fluid_state.block() == self.picker.water
            && self.picker.compute_fluid(x, y - 1, z).at(y - 1).block() == self.picker.lava
        {
            self.should_schedule_fluid_update = true;
            return (Some(fluid_state), i32::MIN, NOWHERE);
        }
        let similarity12 = similarity(d0, d1);
        let mut barrier = f64::NAN;
        let status2 = self.status(samplers, c1);
        let barrier12 = similarity12 * self.pressure(samplers, [x, y, z], &mut barrier, status1, status2);
        if density + barrier12 > 0.0 {
            self.should_schedule_fluid_update = false;
            return (None, i32::MIN, NOWHERE);
        }
        let k2 = self.cells.next_after(k1, y);
        let d2 = (k2 >> 4) as i32;
        let c2 = self.cells.source_of(k2);
        let status3 = self.status(samplers, c2);
        let diff13 = d2.wrapping_sub(d0);
        if diff13 < SIMILARITY_ZERO_DIFF {
            let similarity13 = similarity(d0, d2);
            let barrier13 =
                similarity12 * similarity13 * self.pressure(samplers, [x, y, z], &mut barrier, status1, status3);
            if density + barrier13 > 0.0 {
                self.should_schedule_fluid_update = false;
                return (None, i32::MIN, NOWHERE);
            }
        }
        let diff23 = d2.wrapping_sub(d1);
        if diff23 < SIMILARITY_ZERO_DIFF {
            let similarity23 = similarity(d1, d2);
            let barrier23 =
                similarity12 * similarity23 * self.pressure(samplers, [x, y, z], &mut barrier, status2, status3);
            if density + barrier23 > 0.0 {
                self.should_schedule_fluid_update = false;
                return (None, i32::MIN, NOWHERE);
            }
        }
        let may_flow12 = status1 != status2;
        let may_flow23 = diff23 <= FLOWING_UPDATE_DIFF && status2 != status3;
        let may_flow13 = diff13 <= FLOWING_UPDATE_DIFF && status1 != status3;
        self.should_schedule_fluid_update = may_flow12
            || may_flow23
            || may_flow13
            || (diff13 <= FLOWING_UPDATE_DIFF && {
                let k3 = self.cells.next_after(k2, y);
                let d3 = (k3 >> 4) as i32;
                let c3 = self.cells.source_of(k3);
                d3.wrapping_sub(d0) <= FLOWING_UPDATE_DIFF && status1 != self.status(samplers, c3)
            });
        (Some(fluid_state), i32::MIN, NOWHERE)
    }

    fn location(&mut self, index: usize, [x, y, z]: [i32; 3]) -> i64 {
        let known = self.locations[index];
        if known != i64::MAX {
            return known;
        }
        let location = match &self.random {
            Positional::Xoroshiro(factory) => pick_location(&mut factory.at(x, y, z), [x, y, z]),
            Positional::Legacy(factory) => pick_location(&mut factory.at(x, y, z), [x, y, z]),
        };
        self.locations[index] = location;
        location
    }

    fn status(&mut self, samplers: &mut Samplers, index: usize) -> FluidStatus {
        if let Some(status) = self.statuses[index] {
            return status;
        }
        let location = self.locations[index];
        let status = self.compute_fluid(
            samplers,
            [block_key_x(location), block_key_y(location), block_key_z(location)],
        );
        self.statuses[index] = Some(status);
        status
    }

    fn pressure(
        &self,
        samplers: &mut Samplers,
        [x, y, z]: [i32; 3],
        barrier: &mut f64,
        closest1: FluidStatus,
        closest2: FluidStatus,
    ) -> f64 {
        let lava = self.picker.lava;
        let water = self.picker.water;
        let type1 = closest1.at(y).block();
        let type2 = closest2.at(y).block();
        if (type1 == lava && type2 == water) || (type1 == water && type2 == lava) {
            return 2.0;
        }
        let fluid_y_diff = closest1.level.wrapping_sub(closest2.level).wrapping_abs();
        if fluid_y_diff == 0 {
            return 0.0;
        }
        let average_fluid_y = 0.5 * f64::from(closest1.level.wrapping_add(closest2.level));
        let above_average = f64::from(y) + 0.5 - average_fluid_y;
        let base_value = f64::from(fluid_y_diff) / 2.0;
        let towards_middle = base_value - above_average.abs();
        let gradient = if above_average > 0.0 {
            let center = 0.0 + towards_middle;
            if center > 0.0 { center / 1.5 } else { center / 2.5 }
        } else {
            let center = 3.0 + towards_middle;
            if center > 0.0 { center / 3.0 } else { center / 10.0 }
        };
        let noise = if gradient < -2.0 || gradient > 2.0 {
            0.0
        } else {
            if barrier.is_nan() {
                *barrier = f64::from(samplers.sample(self.functions[BARRIER], x, y, z));
            }
            *barrier
        };
        2.0 * (noise + gradient)
    }
}

fn pick_location(random: &mut impl RandomSource, [x, y, z]: [i32; 3]) -> i64 {
    let block_x = from_grid_x(x, random.next_int_bounded(X_RANGE));
    let block_y = from_grid_y(y, random.next_int_bounded(Y_RANGE));
    let block_z = from_grid_x(z, random.next_int_bounded(Z_RANGE));
    block_key(block_x, block_y, block_z)
}

fn similarity(distance1: i32, distance2: i32) -> f64 {
    1.0 - f64::from(distance2.wrapping_sub(distance1)) / 25.0
}

fn grid_x(block: i32) -> i32 {
    block >> 4
}

fn from_grid_x(grid: i32, offset: i32) -> i32 {
    grid.wrapping_shl(4).wrapping_add(offset)
}

fn grid_y(block: i32) -> i32 {
    block.div_euclid(Y_SPACING)
}

fn from_grid_y(grid: i32, offset: i32) -> i32 {
    grid.wrapping_mul(Y_SPACING).wrapping_add(offset)
}
