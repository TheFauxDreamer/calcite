//! A chunk as Better End's pieces see it: columns past its edge are those of its other side.

use calcite_data::BlockState;
use calcite_worldgen::HeightmapKind;
use calcite_worldgen::feature::betterend::zone::Zone;
use calcite_worldgen::feature::traits::{Fluid, fluid};
use calcite_worldgen::template::TemplateLevel;

use crate::place::Placing;

pub struct View<'p, 'w, L: TemplateLevel> {
    pub placing: &'p mut Placing<'w, L>,
    /// The chunk's first column.
    pub min: [i32; 2],
}

impl<'p, 'w, L: TemplateLevel> View<'p, 'w, L> {
    pub fn of(placing: &'p mut Placing<'w, L>) -> View<'p, 'w, L> {
        let min = [placing.chunk_bb.min_x, placing.chunk_bb.min_z].map(|at| at & !15);
        View { placing, min }
    }

    pub fn chunk(&self) -> [i32; 2] {
        self.min.map(|at| at >> 4)
    }

    pub fn level(&mut self) -> &mut L {
        self.placing.level
    }

    pub fn random(&mut self) -> &mut L::Random {
        self.placing.random
    }

    pub fn min_y(&self) -> i32 {
        self.placing.level.min_y()
    }

    pub fn max_y(&self) -> i32 {
        self.placing.level.max_y()
    }

    /// Where a position within the chunk, or within the world, is in the world.
    pub fn at(&self, [x, y, z]: [i32; 3]) -> [i32; 3] {
        [self.min[0] + (x & 15), y, self.min[1] + (z & 15)]
    }

    pub fn block(&self, position: [i32; 3]) -> BlockState {
        self.placing.level.section_block(self.at(position))
    }

    pub fn fluid(&self, position: [i32; 3]) -> Fluid {
        fluid(self.block(position))
    }

    pub fn is_air(&self, position: [i32; 3]) -> bool {
        self.block(position).is_air()
    }

    /// `BasePiece.setChunkBlock`.
    pub fn set(&mut self, position: [i32; 3], state: BlockState) {
        if !self.placing.level.is_outside_build_height(position[1]) {
            let at = self.at(position);
            self.placing.level.replace_chunk_block(at, state);
        }
    }

    /// `StructureWorld.placeChunk`: as above, but a container that was there goes without dropping what it holds, since
    /// the chunk only learns the block's place within it.
    pub fn put(&mut self, position: [i32; 3], state: BlockState) {
        if !self.placing.level.is_outside_build_height(position[1]) {
            let at = self.at(position);
            let old = self.placing.level.section_block(at);
            if old.has_block_entity() && old.block() != state.block() {
                self.placing.level.forget_block_entity(at);
            }
            self.placing.level.set_chunk_block(at, state);
        }
    }

    /// The first free height over the surface as it is now.
    pub fn top(&self, x: i32, z: i32) -> i32 {
        let [x, _, z] = self.at([x, 0, z]);
        self.placing.level.height(HeightmapKind::WorldSurface, x, z)
    }

    /// `BasePiece.worldgenSurfaceHeight`: the first free height over the terrain as it was made.
    pub fn terrain_height(&self, x: i32, z: i32) -> i32 {
        let level = &*self.placing.level;
        level.primed_surface(x, z).unwrap_or_else(|| self.placing.ground.map_or(level.min_y(), |ground| ground.height(x, z)))
    }

    /// The columns of a range that are in the chunk.
    pub fn clip(&self, axis: usize, from: i32, to: i32) -> std::ops::RangeInclusive<i32> {
        from.max(self.min[axis])..=to.min(self.min[axis] + 15)
    }

    pub fn write_bounds(&self) -> Zone {
        let bb = self.placing.chunk_bb;
        Zone { min: [bb.min_x, bb.min_z], max: [bb.max_x, bb.max_z] }
    }
}
