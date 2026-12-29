//! Places the pieces of Better End's structures (`postProcess` of each).

mod bridge;
mod caves;
mod end_lake;
mod erode;
mod floor_life;
mod lake;
mod mountain;
mod skirt;
mod templates;
mod view;

use calcite_worldgen::template::TemplateLevel;

use crate::betterend::BetterEndPiece;
use crate::betterend::voxels::Voxels;
use crate::legacy::LegacyData;
use crate::piece::{Piece, PieceData};
use crate::place::Placing;
use view::View;

pub fn post_process<L: TemplateLevel>(piece: &mut Piece, placing: &mut Placing<L>) {
    let bb = piece.bb;
    match &mut piece.data {
        PieceData::Template(template) => {
            if let Some(moved) = templates::weathered(template, bb, placing) {
                piece.bb = moved;
            }
        }
        PieceData::Legacy(LegacyData::BetterEnd(data)) => match &mut **data {
            BetterEndPiece::Voxels(voxels) => place_voxels(voxels, placing),
            BetterEndPiece::Mountain(mountain) if mountain.is_painted() => mountain::painted(mountain, &mut View::of(placing)),
            BetterEndPiece::Mountain(mountain) => mountain::crystal(mountain, &mut View::of(placing)),
            BetterEndPiece::EndLake(lake) => end_lake::place(lake, &mut View::of(placing)),
            BetterEndPiece::Lake(lake) => lake::place(lake, &mut View::of(placing)),
            BetterEndPiece::Cave(cave) => caves::cave(cave, bb, placing),
            BetterEndPiece::SulphuricCave(cave) => caves::sulphuric_cave(cave, &mut View::of(placing)),
            BetterEndPiece::Bridge(bridge) => bridge::place(bridge, bb, &mut View::of(placing)),
            BetterEndPiece::Nbt(nbt) => templates::nbt(nbt, bb, placing),
        },
        _ => {}
    }
}

/// `StructureWorld.placeChunk`, after which the heights the terrain was made with count the shape too.
fn place_voxels<L: TemplateLevel>(voxels: &Voxels, placing: &mut Placing<L>) {
    let mut view = View::of(placing);
    let chunk = view.chunk();
    let Some(blocks) = voxels.in_chunk(chunk) else {
        return;
    };
    for (position, state) in blocks {
        view.put(position, state);
    }
    view.level().prime_worldgen_heights(chunk);
}
