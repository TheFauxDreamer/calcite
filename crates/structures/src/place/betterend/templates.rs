//! Templates that wear down once they are placed (`TemplatePiece` and `NBTPiece`).

use calcite_data::{Block, BlockState};
use calcite_worldgen::feature::betterend::fill::set;
use calcite_worldgen::feature::betterend::ground::known;
use calcite_worldgen::template::processor::ignore_structure_blocks;
use calcite_worldgen::template::{PlaceSettings, TemplateLevel, place_in_world, random_palette, template};

use super::erode::{cover, erode};
use crate::betterend::Weathering;
use crate::betterend::nbt::NbtPiece;
use crate::geometry::{BoundingBox, offset, transform};
use crate::legacy::LegacyData;
use crate::piece::TemplatePiece;
use crate::place::{Placing, template_piece};

const UPDATE_CLIENTS: u32 = 2;
const SEARCH: i32 = 8;

/// `BlocksHelper.findOnSurroundingSurface` downwards: the ground's block nearest under a position, or over it if it is
/// in the ground.
fn ground_near<L: TemplateLevel>(level: &L, [x, y, z]: [i32; 3]) -> Option<BlockState> {
    let block = |y: i32| Some(level.block([x, y, z])).filter(|state| known().terrain.contains(state.block()));
    if block(y).is_some() {
        return (y + 1..=y + SEARCH).find(|&y| block(y).is_none()).and_then(|y| block(y - 1));
    }
    (1..SEARCH).find_map(|down| block(y - down))
}

/// The columns of a box that are within the chunk, at the box's own heights.
fn columns_within(chunk: BoundingBox, bb: BoundingBox) -> BoundingBox {
    BoundingBox::from_corners([chunk.min_x, bb.min_y, chunk.min_z], [chunk.max_x, bb.max_y, chunk.max_z])
}

fn weather<L: TemplateLevel>(placing: &mut Placing<L>, bb: BoundingBox, erosion: i32) -> BoundingBox {
    let bounds = columns_within(placing.chunk_bb, bb);
    if erosion <= 0 {
        return bounds;
    }
    let low = [bounds.min_x.max(bb.min_x), bounds.min_y, bounds.min_z.max(bb.min_z)];
    let high = [bounds.max_x.min(bb.max_x), bounds.max_y, bounds.max_z.min(bb.max_z)];
    let bounds = BoundingBox::from_corners(low, high);
    erode(placing, bounds, erosion);
    bounds
}

/// Places the piece and gives the box it has now. None if it is not such a piece.
pub fn weathered<L: TemplateLevel>(piece: &TemplatePiece, bb: BoundingBox, placing: &mut Placing<L>) -> Option<BoundingBox> {
    let LegacyData::Weathered(weathering) = &piece.extra else {
        return None;
    };
    let ground = [bb.min_x - 1, placing.reference[1], bb.min_z - 1];
    let fallback = weathering.cover.then(|| ground_near(placing.level, ground)).flatten();
    let mut bb = bb;
    let settings = settings(piece, Some(placing.chunk_bb));
    template_piece::post_process(piece.template, piece.position, &mut bb, &settings, placing, &mut |_, _, _| {});
    break_one(piece, weathering, placing);
    let bounds = weather(placing, bb, weathering.erosion);
    if weathering.cover {
        cover(placing, bounds, fallback);
    }
    Some(bb)
}

fn settings(piece: &TemplatePiece, bounding_box: Option<BoundingBox>) -> PlaceSettings<'static> {
    PlaceSettings {
        mirror: piece.mirror,
        rotation: piece.rotation,
        pivot: piece.pivot,
        ignore_entities: false,
        bounding_box,
        apply_waterlogging: true,
        known_shape: false,
        finalize_entities: false,
        processors: vec![ignore_structure_blocks()],
    }
}

/// Takes away the one block that is missing, if it is in the chunk.
fn break_one<L: TemplateLevel>(piece: &TemplatePiece, weathering: &Weathering, placing: &mut Placing<L>) {
    let Some((broken, index)) = weathering.broken else {
        return;
    };
    let data = template(piece.template);
    let palette = random_palette(data.palette_count(), piece.position);
    let is_broken = |state: BlockState, block: Block| state.block() == block;
    let all: Vec<[i32; 3]> = data.blocks(palette).filter(|info| is_broken(info.state, broken)).map(|info| info.pos).collect();
    if all.is_empty() {
        return;
    }
    let chosen = all[index.rem_euclid(all.len() as i32) as usize];
    let position = offset(transform(chosen, piece.mirror, piece.rotation, piece.pivot), piece.position);
    if placing.chunk_bb.is_inside(position) && is_broken(placing.level.block(position), broken) {
        set(placing.level, placing.random, position, BlockState::AIR);
    }
}

pub fn nbt<L: TemplateLevel>(piece: &NbtPiece, bb: BoundingBox, placing: &mut Placing<L>) {
    let settings = PlaceSettings {
        mirror: piece.mirror,
        rotation: piece.rotation,
        pivot: [0; 3],
        ignore_entities: false,
        bounding_box: Some(columns_within(placing.chunk_bb, bb)),
        apply_waterlogging: true,
        known_shape: false,
        finalize_entities: false,
        processors: Vec::new(),
    };
    place_in_world(piece.template, piece.position, piece.position, &settings, &mut placing.target(), UPDATE_CLIENTS);
    let bounds = weather(placing, bb, piece.erosion);
    if piece.cover {
        cover(placing, bounds, Some(known().end_stone));
    }
}
