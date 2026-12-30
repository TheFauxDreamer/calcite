use std::cell::Cell;

use calcite_data::BlockState;
use calcite_world::Chunk;

use super::Level;
use super::blocks::Pos;
use super::chunk_map::ChunkPos;

pub struct BlockReader<'a> {
    level: &'a Level,
    latest: Cell<Option<(ChunkPos, Option<&'a Chunk>)>>,
}

impl<'a> BlockReader<'a> {
    pub fn new(level: &'a Level) -> BlockReader<'a> {
        BlockReader { level, latest: Cell::new(None) }
    }

    pub fn block(&self, pos: Pos) -> BlockState {
        self.loaded_block(pos).unwrap_or_else(|| {
            if self.level.is_inside_build_height(pos[1]) {
                self.level.chunk_reads.miss((pos[0] >> 4, pos[2] >> 4));
            }
            BlockState::AIR
        })
    }

    #[inline]
    pub fn loaded_block(&self, [x, y, z]: Pos) -> Option<BlockState> {
        let key = (x >> 4, z >> 4);
        let chunk = match self.latest.get() {
            Some((latest, chunk)) if latest == key => {
                if chunk.is_some() && !self.level.chunk_reads.latest_is(key) {
                    self.level.touch_chunk(key);
                }
                chunk
            }
            _ => {
                let chunk = self.level.loaded_chunk(key.0, key.1);
                self.latest.set(Some((key, chunk)));
                if chunk.is_some() {
                    self.level.touch_chunk(key);
                }
                chunk
            }
        };
        chunk.map(|chunk| chunk.block((x & 15) as usize, y, (z & 15) as usize))
    }
}
