use crate::aquifer::Aquifer;
use crate::context::{Buffer, Field, SamplerContext};
use crate::open_blocks::OpenBlocks;
use crate::random_state::RandomState;
use crate::sampler::{BAND_BLOCKS, BandAt, CellSampler, POSITIVE_NOWHERE, Wish};
use crate::volume::Volume;

const SLAB_Y: i32 = BAND_BLOCKS as i32;
const CELL_Y: i32 = 8;

pub(crate) struct Densities {
    pub(crate) values: Buffer,
    pub(crate) open: OpenBlocks,
    pub(crate) max_active_y: i32,
}

impl Densities {
    pub(crate) fn sample(state: &RandomState, samplers: &mut SamplerContext, aquifer: &Aquifer, volume: &Volume) -> Densities {
        let mut values = samplers.take(volume.len());
        let columns = (volume.size_x * volume.size_z) as usize;
        if volume.step_y != 1 || volume.size_y <= SLAB_Y {
            state.sample_volume(samplers, state.final_density(), &mut values, volume);
            let open = OpenBlocks::below_density(&values, volume.size_y as usize);
            return Densities { values, open, max_active_y: volume.size_y - 1 };
        }
        let mut cells = (volume.min_y % CELL_Y == 0 && volume.size_y % CELL_Y == 0).then(|| state.density_cells(volume)).flatten();
        let mut densities = Densities { values, open: OpenBlocks::all(columns, volume.size_y as usize), max_active_y: -1 };
        let air_above_y = aquifer.air_above_y();
        for slab in (0..(volume.size_y as usize).div_ceil(BAND_BLOCKS)).rev() {
            let start = slab as i32 * SLAB_Y;
            let size_y = (volume.size_y - start).min(SLAB_Y);
            let part = Volume { min_y: volume.block_y(start), size_y, ..*volume };
            let exact = part.min_y <= air_above_y;
            let active = match &mut cells {
                Some(cells) if samplers.field(Field::Beardifier).is_none_or(|field| field.is_zero_in(&part)) => {
                    densities.sample_cells(samplers, cells, volume, (slab, &part), exact)
                }
                _ => {
                    if let Some(cells) = &mut cells {
                        cells.skip();
                    }
                    densities.sample_blocks(state, samplers, volume, (slab, &part), exact)
                }
            };
            if active && densities.max_active_y < 0 {
                densities.max_active_y = start + size_y - 1;
            }
        }
        densities
    }

    fn sample_cells(&mut self, samplers: &mut SamplerContext, cells: &mut CellSampler, volume: &Volume, (slab, part): (usize, &Volume), exact: bool) -> bool {
        let at = BandAt { min: [part.min_x, part.min_y, part.min_z], layers: (part.size_y / CELL_Y) as usize, ends_on_corners: false };
        let mut positive = POSITIVE_NOWHERE;
        let wish = if exact { Wish::NotPositive } else { Wish::Sign };
        let active = cells.sample(samplers, at, wish, (&mut self.values, volume), &mut positive);
        if active {
            self.open.close(slab, &positive);
        }
        active
    }

    fn sample_blocks(&mut self, state: &RandomState, samplers: &mut SamplerContext, volume: &Volume, (slab, part): (usize, &Volume), exact: bool) -> bool {
        let mut densities = samplers.take(part.len());
        let none_positive = if exact {
            state.sample_volume(samplers, state.final_density(), &mut densities, part);
            false
        } else {
            state.sample_density_sign_only(samplers, state.final_density(), &mut densities, part)
        };
        if !none_positive {
            let (size_y, total_y, start) = (part.size_y as usize, volume.size_y as usize, slab * BAND_BLOCKS);
            for (from, to) in densities.chunks_exact(size_y).zip(self.values.chunks_exact_mut(total_y)) {
                to[start..start + size_y].copy_from_slice(from);
            }
            self.open.replace(slab, &OpenBlocks::below_density(&densities, size_y));
        }
        samplers.give(densities);
        !none_positive
    }
}
