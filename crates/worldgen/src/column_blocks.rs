use calcite_data::BlockState;
use fearless_simd::prelude::*;
use fearless_simd::{Level, dispatch, u8x16};

use crate::chunk::SECTION_BLOCKS;

const SIDE: usize = 16;
const TILE: usize = SIDE * SIDE;
const CAPACITY: usize = 16;
const TURNS: usize = 4;

pub struct ColumnBlocks {
    palette: Vec<BlockState>,
    ids: Box<[u8; SECTION_BLOCKS]>,
    last: u8,
}

impl ColumnBlocks {
    pub fn new() -> ColumnBlocks {
        let mut palette = Vec::with_capacity(CAPACITY);
        palette.push(BlockState::AIR);
        ColumnBlocks { palette, ids: Box::new([0; SECTION_BLOCKS]), last: 0 }
    }

    fn id(&mut self, state: BlockState) -> Option<u8> {
        if self.palette[usize::from(self.last)] != state {
            let id = match self.palette.iter().position(|&known| known == state) {
                Some(id) => id,
                None if self.palette.len() < CAPACITY => {
                    self.palette.push(state);
                    self.palette.len() - 1
                }
                None => return None,
            };
            self.last = id as u8;
        }
        Some(self.last)
    }

    pub fn get(&self, row_index: usize) -> BlockState {
        self.palette[usize::from(self.ids[turned(row_index)])]
    }

    pub fn set(&mut self, row_index: usize, state: BlockState) -> Option<BlockState> {
        let id = self.id(state)?;
        let previous = std::mem::replace(&mut self.ids[turned(row_index)], id);
        Some(self.palette[usize::from(previous)])
    }

    pub fn set_run(&mut self, x: usize, z: usize, [low, high]: [usize; 2], state: BlockState) -> Option<i32> {
        let id = self.id(state)?;
        let palette = &self.palette;
        let (columns, _) = self.ids.as_chunks_mut::<SIDE>();
        let column = &mut columns[x * SIDE + z];
        let held = u128::from_le_bytes(*column);
        let run = u128::MAX >> (u8::BITS as usize * (SIDE - 1 - (high - low))) << (u8::BITS as usize * low);
        let replaced = if held & run == 0 {
            0
        } else {
            column[low..=high].iter().filter(|&&previous| !palette[usize::from(previous)].is_air()).count() as i32
        };
        *column = (held & !run | u128::from_le_bytes([id; SIDE]) & run).to_le_bytes();
        let placed = if state.is_air() { 0 } else { (high - low + 1) as i32 };
        Some(placed - replaced)
    }

    pub fn into_rows(mut self) -> (Vec<BlockState>, Box<[u8; SECTION_BLOCKS]>, u8) {
        let level = Level::new();
        dispatch!(level, simd => turn(simd, &mut self.ids));
        (self.palette, self.ids, self.last)
    }
}

fn turned(row_index: usize) -> usize {
    (row_index % SIDE) * TILE + (row_index / SIDE % SIDE) * SIDE + row_index / TILE
}

#[inline(always)]
fn turn<S: Simd>(simd: S, ids: &mut [u8; SECTION_BLOCKS]) {
    for z in 0..SIDE {
        let mut rows: [u8x16<S>; SIDE] = std::array::from_fn(|x| u8x16::from_slice(simd, &ids[x * TILE + z * SIDE..][..SIDE]));
        for _ in 0..TURNS {
            rows = std::array::from_fn(|row| {
                let (near, far) = (rows[row / 2], rows[row / 2 + SIDE / 2]);
                if row % 2 == 0 { near.zip_low(far) } else { near.zip_high(far) }
            });
        }
        for (y, row) in rows.into_iter().enumerate() {
            row.store_slice(&mut ids[y * TILE + z * SIDE..][..SIDE]);
        }
    }
}

#[cfg(test)]
mod tests {
    use calcite_random::{LegacyRandom, RandomSource};

    use super::*;

    #[test]
    fn turned_columns_keep_every_block() {
        let mut random = LegacyRandom::new(5);
        let mut columns = ColumnBlocks::new();
        let mut expected = vec![BlockState::AIR; SECTION_BLOCKS];
        let states: Vec<BlockState> = (0..CAPACITY as u16).map(|id| BlockState::from_id(id * 3).expect("a state")).collect();
        for _ in 0..3000 {
            let [x, z, from, to] = std::array::from_fn(|_| random.next_int_bounded(SIDE as i32) as usize);
            let state = states[random.next_int_bounded(CAPACITY as i32) as usize];
            let run = [from.min(to), from.max(to)];
            let column = (run[0]..=run[1]).map(|y| y * TILE + z * SIDE + x);
            let solid = |expected: &[BlockState]| expected.iter().filter(|state| !state.is_air()).count() as i32;
            let before = solid(&expected);
            for index in column {
                expected[index] = state;
            }
            assert_eq!(columns.set_run(x, z, run, state), Some(solid(&expected) - before));
        }
        assert!((0..SECTION_BLOCKS).all(|index| columns.get(index) == expected[index]));
        let (palette, ids, _) = columns.into_rows();
        assert!((0..SECTION_BLOCKS).all(|index| palette[usize::from(ids[index])] == expected[index]));
    }
}
