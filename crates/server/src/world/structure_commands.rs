use calcite_java::JavaException;
use calcite_structures::StructureStart;
use calcite_structures::commands::{LiveTarget, place_in_chunks, place_jigsaw};
use calcite_structures::definition::{NameId, PoolId};
use calcite_structures::jigsaw::Unplaced;
use calcite_worldgen::template::Bystanders;

use super::Level;
use super::blocks::Pos;

#[derive(Clone, Copy)]
pub struct JigsawRequest {
    pub pool: PoolId,
    pub target: NameId,
    pub max_depth: i32,
    pub position: Pos,
    pub keep_jigsaws: bool,
}

impl Level {
    fn level_index(&self) -> usize {
        self.link.as_ref().map_or(0, |link| link.level())
    }

    pub fn has_worldgen(&self) -> bool {
        self.generator.worldgen().is_some()
    }

    pub fn generate_structure_anywhere(&self, structure: usize, [x, _, z]: Pos) -> Result<Option<StructureStart>, String> {
        match self.generator.worldgen() {
            Some(worldgen) => worldgen.generate_structure_anywhere(self.level_index(), structure, [x >> 4, z >> 4]),
            None => Ok(None),
        }
    }

    pub fn place_structure_start(&mut self, start: &mut StructureStart, bystanders: &dyn Bystanders) -> Result<(), JavaException> {
        let Some(worldgen) = self.generator.worldgen().cloned() else {
            return Ok(());
        };
        let finalize = worldgen.finalize().under(self.placing_conditions());
        let (seed, heights) = (self.world_seed, [self.min_y(), self.max_y()]);
        self.grow_among(bystanders, |level, random| JavaException::catching(|| place_in_chunks(start, LiveTarget { level, random, finalize, seed, ground: &*worldgen }, heights)).map(drop))
    }

    pub fn place_jigsaw(&mut self, request: &JigsawRequest, bystanders: &dyn Bystanders) -> Result<Result<(), JavaException>, Unplaced> {
        let Some(worldgen) = self.generator.worldgen().cloned() else {
            return Err(Unplaced::Nothing);
        };
        let pieces = worldgen.jigsaw_pieces(self.level_index(), request)?;
        let (seed, finalize, position) = (self.world_seed, worldgen.finalize().under(self.placing_conditions()), request.position);
        Ok(self.grow_among(bystanders, |level, random| JavaException::catching(|| place_jigsaw(&pieces, LiveTarget { level, random, finalize, seed, ground: &*worldgen }, position, request.keep_jigsaws)).map(drop)))
    }
}
