use calcite_worldgen::biome_manager::BiomeMask;
use calcite_worldgen::template::{Finalize, SpawnedEntity, TemplateLevel};
use calcite_worldgen::{LastResult, SamplerContext};

use crate::context::{Context, Dimension, Ground, Logged};
use crate::definition::{NameId, PoolId};
use crate::generate::{StructureStart, try_generate};
use crate::geometry::BoundingBox;
use crate::jigsaw::{Aliases, JigsawStart, Unplaced, add_pieces};
use crate::piece::Piece;
use crate::place::{Placing, jigsaw_post_process, place_start};

const JIGSAW_MAX_DISTANCE: i32 = 128;

pub struct LiveTarget<'w, L: TemplateLevel> {
    pub level: &'w mut L,
    pub random: &'w mut L::Random,
    pub finalize: Finalize,
    pub seed: i64,
    pub ground: &'w dyn Ground,
}

pub fn generate_anywhere(dimension: &Dimension, seed: i64, structure: usize, chunk: [i32; 2], last: &mut LastResult, logs: &mut Vec<Logged>) -> Option<StructureStart> {
    try_generate(structure, dimension, seed, chunk, &mut SamplerContext::uncached(), last, &BiomeMask::all(), logs)
}

pub fn place_in_chunks<L: TemplateLevel>(start: &mut StructureStart, target: LiveTarget<L>, [min_y, max_y]: [i32; 2]) -> Vec<SpawnedEntity> {
    let bb = start.bounding_box();
    let mut entities = Vec::new();
    let LiveTarget { level, random, finalize, seed, ground } = target;
    for chunk_z in bb.min_z >> 4..=bb.max_z >> 4 {
        for chunk_x in bb.min_x >> 4..=bb.max_x >> 4 {
            let [x, z] = [chunk_x << 4, chunk_z << 4];
            let chunk_bb = BoundingBox::new(x, min_y, z, x + 15, max_y + 1, z + 15);
            let mut placing = Placing { level: &mut *level, random: &mut *random, entities: &mut entities, finalize, seed, chunk_bb, reference: [0; 3], keep_jigsaws: false, ground: Some(ground) };
            place_start(start, &mut placing);
        }
    }
    entities
}

#[derive(Clone, Copy)]
pub struct PiecesRequest {
    pub pool: PoolId,
    pub target: NameId,
    pub max_depth: i32,
    pub position: [i32; 3],
}

pub fn jigsaw_pieces(dimension: &Dimension, seed: i64, request: PiecesRequest, last: &mut LastResult, logs: &mut Vec<Logged>) -> Result<Vec<Piece>, Unplaced> {
    let PiecesRequest { pool, target, max_depth, position } = request;
    let start = JigsawStart {
        start_pool: pool,
        start_jigsaw_name: Some(target),
        max_depth,
        use_expansion_hack: false,
        project_start_to_heightmap: None,
        max_distance: [JIGSAW_MAX_DISTANCE; 2],
        dimension_padding: None,
        apply_waterlogging: true,
    };
    let mut climate = SamplerContext::uncached();
    let any_biome = BiomeMask::all();
    let mut ctx = Context::new(dimension, seed, [position[0] >> 4, position[2] >> 4], &mut climate, last, &any_biome);
    let pieces = add_pieces(&mut ctx, start, position, Aliases::empty()).map(|stub| (stub.generator)(&mut ctx));
    logs.append(&mut ctx.logs);
    pieces
}

pub fn place_jigsaw<L: TemplateLevel>(pieces: &[Piece], target: LiveTarget<L>, position: [i32; 3], keep_jigsaws: bool) -> Vec<SpawnedEntity> {
    let mut entities = Vec::new();
    let LiveTarget { level, random, finalize, seed, ground } = target;
    let mut placing = Placing { level, random, entities: &mut entities, finalize, seed, chunk_bb: BoundingBox::infinite(), reference: position, keep_jigsaws, ground: Some(ground) };
    for piece in pieces {
        jigsaw_post_process(piece, &mut placing);
    }
    entities
}
