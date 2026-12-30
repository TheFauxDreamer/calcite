use calcite_data::{BlockState, Direction};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovingPiston {
    pub moved_state: BlockState,
    pub direction: Direction,
    pub extending: bool,
    pub source: bool,
    pub progress: f32,
    pub no_clip: Option<Direction>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlockEntityShape {
    MovingPiston(MovingPiston),
    ShulkerBox { progress_old: f32, progress: f32, closed: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionShapes {
    Air,
    Plain,
    Any,
}

pub trait BlockGetter {
    fn block_state(&self, pos: [i32; 3]) -> BlockState;

    fn read_row(&self, [x, y, z]: [i32; 3], out: &mut [BlockState]) {
        for (x, state) in (x..).zip(out) {
            *state = self.block_state([x, y, z]);
        }
    }

    fn section_shapes(&self, _y: i32) -> SectionShapes {
        SectionShapes::Any
    }

    fn section_has_fluids(&self, _y: i32) -> bool {
        true
    }

    fn block_entity_shape(&self, _pos: [i32; 3]) -> Option<BlockEntityShape> {
        None
    }
}

pub trait CollisionGetter: BlockGetter + Copy {
    type Chunk: BlockGetter + Copy;

    fn chunk_for_collisions(&self, chunk_x: i32, chunk_z: i32) -> Option<Self::Chunk>;

    fn unnoted_chunk(&self, _chunk_x: i32, _chunk_z: i32) -> Option<Option<Self::Chunk>> {
        None
    }

    fn note_chunk(&self, _chunk_x: i32, _chunk_z: i32, _present: bool) {}
}
