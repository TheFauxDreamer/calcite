use calcite_data::BlockState;

use crate::chunk::HeightmapKind;
use crate::open_blocks::{WORD_BITS, highest_set};
use crate::random_state::RandomState;
use crate::terrain::NoiseGenerator;
use crate::volume::Volume;

const WAY_BELOW_MIN_Y: i32 = -2032 << 4;

#[derive(Clone)]
pub struct NoiseColumn {
    pub(crate) min_y: i32,
    pub(crate) top_index: i32,
    pub(crate) gradient: [i32; 2],
    substances: Vec<BlockState>,
    open: Vec<u64>,
    flowing: Vec<u64>,
}

impl NoiseColumn {
    pub fn new(min_y: i32, size_y: usize) -> NoiseColumn {
        let words = size_y.div_ceil(WORD_BITS);
        NoiseColumn {
            min_y,
            top_index: -1,
            gradient: [0, 0],
            substances: vec![BlockState::AIR; size_y],
            open: vec![u64::MAX; words],
            flowing: vec![0; words],
        }
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + self.substances.len() as i32 - 1
    }

    pub fn block(&self, y: i32) -> Option<BlockState> {
        match usize::try_from(y - self.min_y) {
            Ok(index) if index < self.substances.len() => self.at(index),
            _ => Some(BlockState::AIR),
        }
    }

    pub(crate) fn at(&self, index: usize) -> Option<BlockState> {
        is_set(&self.open, index).then(|| self.substances[index])
    }

    pub(crate) fn is_flowing(&self, index: usize) -> bool {
        is_set(&self.flowing, index)
    }

    pub fn is_solid(&self, y: i32) -> bool {
        self.block(y).is_none()
    }

    pub fn is_empty(&self, y: i32) -> bool {
        self.block(y) == Some(BlockState::AIR)
    }

    pub fn top_block_y(&self) -> i32 {
        self.min_y + self.top_index
    }

    pub fn find_top_solid_block_y(&self) -> i32 {
        highest_set(&self.open, (self.top_index + 1) as usize, u64::MAX).map_or(self.min_y - 1, |index| self.min_y + index as i32)
    }

    pub(crate) fn ceiling_below(&self, index: i32) -> i32 {
        highest_set(&self.open, index.max(0) as usize, 0).map_or(WAY_BELOW_MIN_Y, |probe| probe as i32 + 1)
    }

    pub(crate) fn start(&mut self, top_index: i32, open: &[u64]) {
        let len = (top_index + 1) as usize;
        let old_len = (self.top_index + 1) as usize;
        if old_len > len {
            self.substances[len..old_len].fill(BlockState::AIR);
        }
        self.top_index = top_index;
        self.open.fill(u64::MAX);
        self.flowing.fill(0);
        let words = len.div_ceil(WORD_BITS);
        self.open[..words].copy_from_slice(&open[..words]);
        if !len.is_multiple_of(WORD_BITS) {
            self.open[words - 1] |= u64::MAX << (len % WORD_BITS);
        }
    }

    pub(crate) fn fill_open(&mut self, mut substance: impl FnMut(usize) -> (Option<BlockState>, bool)) {
        let len = (self.top_index + 1) as usize;
        for (word, first) in (0..len).step_by(WORD_BITS).enumerate() {
            let mut left = self.open[word];
            while left != 0 {
                let bit = left.trailing_zeros() as usize;
                if first + bit >= len {
                    break;
                }
                left &= left - 1;
                match substance(first + bit) {
                    (Some(state), flows) => {
                        self.substances[first + bit] = state;
                        self.flowing[word] |= u64::from(flows) << bit;
                    }
                    (None, _) => self.open[word] &= !(1 << bit),
                }
            }
        }
    }

    pub fn set_solid(&mut self, y: i32) {
        let index = y - self.min_y;
        self.open[index as usize / WORD_BITS] &= !(1 << (index as usize % WORD_BITS));
        self.top_index = self.top_index.max(index);
    }

    pub fn set_fluid(&mut self, y: i32, block: BlockState) {
        assert!(block != BlockState::AIR, "Cannot set air");
        let index = y - self.min_y;
        self.open[index as usize / WORD_BITS] |= 1 << (index as usize % WORD_BITS);
        self.substances[index as usize] = block;
        self.top_index = self.top_index.max(index);
    }

    pub fn first_free_height(&self, kind: HeightmapKind) -> i32 {
        match kind {
            HeightmapKind::WorldSurface | HeightmapKind::WorldSurfaceWg => self.top_block_y() + 1,
            _ => self.find_top_solid_block_y() + 1,
        }
    }
}

fn is_set(words: &[u64], index: usize) -> bool {
    words[index / WORD_BITS] >> (index % WORD_BITS) & 1 != 0
}

impl NoiseGenerator {
    pub fn base_height(&self, state: &RandomState, position: [i32; 2], level: [i32; 2], kind: HeightmapKind) -> i32 {
        // `NoiseBasedChunkGeneratorHeightMixin` gives the top block itself, not the one above it.
        state.island_surface(position).unwrap_or_else(|| self.base_column(state, position, level).first_free_height(kind))
    }

    pub fn base_column(&self, state: &RandomState, [x, z]: [i32; 2], [level_min_y, level_height]: [i32; 2]) -> NoiseColumn {
        if let Some(surface) = state.island_surface([x, z]) {
            let mut column = NoiseColumn::new(level_min_y, level_height as usize);
            (level_min_y..=surface.min(level_min_y + level_height - 1)).for_each(|y| column.set_solid(y));
            return column;
        }
        let settings = self.settings();
        let min_y = settings.min_y.max(level_min_y);
        let height = (settings.min_y + settings.height).min(level_min_y + level_height) - min_y;
        if height <= 0 {
            return NoiseColumn::new(min_y, 0);
        }
        let volume = Volume::blocks([1, height, 1], [x, min_y, z]);
        let mut noise = self.noise_chunk_in(state, volume, None, None);
        let mut column = NoiseColumn::new(min_y, height as usize);
        noise.prepare_column(0, 0, &mut column);
        column
    }
}
