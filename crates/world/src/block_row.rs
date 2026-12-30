use calcite_data::BlockState;

use crate::chunk::{Chunk, state};
use crate::container::Row;

#[derive(Clone, Copy)]
pub struct BlockRow<'a>(Option<Row<'a>>);

impl Chunk {
    #[inline]
    pub fn row(&self, y: i32, z: usize) -> BlockRow<'_> {
        BlockRow(self.section_index(y).map(|index| self.sections[index].blocks.row(((y & 15) as usize) << 4 | z)))
    }
}

impl BlockRow<'_> {
    #[inline]
    pub fn block(self, x: usize) -> BlockState {
        self.0.map_or(BlockState::AIR, |row| state(row.get(x)))
    }
}
