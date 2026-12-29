//! Better End's structures (`org.betterx.betterend.world.structures`): where they start and which pieces they are made
//! of. `place::betterend` places the pieces.

pub mod bridge;
pub mod caves;
pub mod lakes;
pub mod mountain;
pub mod nbt;
mod portal;
mod shapes;
pub mod voxels;

use std::collections::HashMap;

use calcite_data::Block;
use calcite_nbt::Compound;
use calcite_random::LegacyRandom;
use calcite_worldgen::HeightmapKind;
use calcite_worldgen::biome::{Biome, biome, biome_name, biome_names};
use calcite_worldgen::feature::betterend::maths::between;

use crate::context::Context;
use crate::definition::BetterEndStructure;
use crate::generate::Stub;
use crate::geometry::{BoundingBox, Rotation};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::piece::{Piece, PieceData};
use crate::save::{Problem, Writer};
use bridge::Bridge;
use caves::{Cave, SulphuricCave};
use lakes::{EndLake, Lake};
use mountain::Mountain;
use nbt::NbtPiece;
use voxels::Voxels;

const LOWEST_GROUND: i32 = 10;
const ANCHOR: i32 = 7;
const ANCHOR_OFFSET: i32 = 5;

/// What Better End's pieces are made from.
pub enum BetterEndPiece {
    Voxels(Voxels),
    Mountain(Mountain),
    EndLake(EndLake),
    Lake(Lake),
    Cave(Cave),
    SulphuricCave(SulphuricCave),
    Bridge(Bridge),
    Nbt(NbtPiece),
}

/// How BCLib's template piece wears down what it has placed.
#[derive(Clone, Copy, Debug)]
pub struct Weathering {
    pub erosion: i32,
    pub cover: bool,
    /// The block of which one is missing, and which one that is.
    pub broken: Option<(Block, i32)>,
}

impl BetterEndPiece {
    fn bounding_box(&self) -> BoundingBox {
        match self {
            BetterEndPiece::Voxels(voxels) => voxels.bounding_box(),
            BetterEndPiece::Mountain(mountain) => mountain.bounding_box(),
            BetterEndPiece::EndLake(lake) => lake.bounding_box(),
            BetterEndPiece::Lake(lake) => lake.bounding_box(),
            BetterEndPiece::Cave(cave) => cave.bounding_box(),
            BetterEndPiece::SulphuricCave(cave) => cave.bounding_box(),
            BetterEndPiece::Bridge(bridge) => bridge.bounding_box(),
            BetterEndPiece::Nbt(piece) => piece.bounding_box(),
        }
    }

    fn kind(&self) -> PieceKind {
        match self {
            BetterEndPiece::Voxels(_) => PieceKind::Voxels,
            BetterEndPiece::Mountain(mountain) if mountain.is_painted() => PieceKind::PaintedMountain,
            BetterEndPiece::Mountain(_) => PieceKind::Mountain,
            BetterEndPiece::EndLake(_) => PieceKind::EndLake,
            BetterEndPiece::Lake(_) => PieceKind::Megalake,
            BetterEndPiece::Cave(_) => PieceKind::EndCave,
            BetterEndPiece::SulphuricCave(_) => PieceKind::SulphuricCave,
            BetterEndPiece::Bridge(_) => PieceKind::EndBridge,
            BetterEndPiece::Nbt(_) => PieceKind::EndTemplate,
        }
    }

    /// A piece whose number stands where other pieces keep how deep they were generated.
    fn into_piece(self, id: i32) -> Piece {
        Piece {
            kind: self.kind(),
            bb: self.bounding_box(),
            orientation: None,
            gen_depth: id,
            data: PieceData::Legacy(LegacyData::BetterEnd(Box::new(self))),
        }
    }

    pub fn save(&self, tag: &mut Writer) {
        match self {
            BetterEndPiece::Voxels(voxels) => voxels.save(tag),
            BetterEndPiece::Mountain(mountain) => mountain.save(tag),
            BetterEndPiece::EndLake(lake) => lake.save(tag),
            BetterEndPiece::Lake(lake) => lake.save(tag),
            BetterEndPiece::Cave(cave) => cave.save(tag),
            BetterEndPiece::SulphuricCave(cave) => cave.save(tag),
            BetterEndPiece::Bridge(bridge) => bridge.save(tag),
            BetterEndPiece::Nbt(piece) => piece.save(tag),
        }
    }
}

/// Loads a piece, whose box comes from what it is made from. None if the kind is not one of these.
pub fn load(kind: PieceKind, tag: &Compound, problems: &mut Vec<Problem>) -> Option<Piece> {
    let data = match kind {
        PieceKind::Voxels => BetterEndPiece::Voxels(Voxels::load(tag, problems)),
        PieceKind::Mountain | PieceKind::PaintedMountain => BetterEndPiece::Mountain(Mountain::load(tag, kind == PieceKind::PaintedMountain, problems)),
        PieceKind::EndLake => BetterEndPiece::EndLake(EndLake::load(tag)),
        PieceKind::Megalake => BetterEndPiece::Lake(Lake::load(tag)),
        PieceKind::EndCave => BetterEndPiece::Cave(Cave::load(tag)),
        PieceKind::SulphuricCave => BetterEndPiece::SulphuricCave(SulphuricCave::load(tag)),
        PieceKind::EndBridge => BetterEndPiece::Bridge(Bridge::load(tag)),
        PieceKind::EndTemplate => BetterEndPiece::Nbt(NbtPiece::load(tag)?),
        _ => return None,
    };
    Some(data.into_piece(tag.int("GD").unwrap_or(0)))
}

pub fn is_piece(kind: PieceKind) -> bool {
    use PieceKind as Kind;
    matches!(
        kind,
        Kind::Voxels | Kind::Mountain | Kind::PaintedMountain | Kind::EndLake | Kind::Megalake | Kind::EndCave | Kind::SulphuricCave | Kind::EndBridge | Kind::EndTemplate
    )
}

/// A biome a piece was made for, which a world may have lost since.
pub struct NamedBiome {
    name: String,
    id: Option<Biome>,
}

impl NamedBiome {
    fn of(id: Biome) -> NamedBiome {
        NamedBiome { name: biome_name(id).to_owned(), id: Some(id) }
    }

    fn load(tag: &Compound) -> NamedBiome {
        let name = tag.string("biome").unwrap_or_default().to_owned();
        let id = biome_names().contains(&name.as_str()).then(|| biome(&name));
        NamedBiome { name, id }
    }

    fn save(&self, tag: &mut Writer) {
        tag.string("biome", &self.name);
    }

    pub fn id(&self) -> Option<Biome> {
        self.id
    }

    pub fn is(&self, other: Biome) -> bool {
        self.id == Some(other)
    }
}

/// What a piece has worked out about each column, which it keeps for as long as it is in memory.
pub struct Columns<T>(HashMap<[i32; 2], Box<[Option<T>; 256]>>);

impl<T> Default for Columns<T> {
    fn default() -> Columns<T> {
        Columns(HashMap::new())
    }
}

impl<T: Copy> Columns<T> {
    fn slot(x: i32, z: i32) -> usize {
        ((x & 15) * 16 + (z & 15)) as usize
    }

    pub fn get(&self, x: i32, z: i32) -> Option<T> {
        self.0.get(&[x >> 4, z >> 4])?[Columns::<T>::slot(x, z)]
    }

    pub fn put(&mut self, x: i32, z: i32, value: T) {
        self.0.entry([x >> 4, z >> 4]).or_insert_with(|| Box::new([None; 256]))[Columns::<T>::slot(x, z)] = Some(value);
    }
}

pub fn find_generation_point<'g>(structure: BetterEndStructure, ctx: &mut Context) -> Option<Stub<'g>> {
    match structure {
        BetterEndStructure::EndBridge => Some(Stub::new([ctx.block_x(8), 0, ctx.block_z(8)], bridge::pieces)),
        BetterEndStructure::EndLake | BetterEndStructure::EndLakeNormal | BetterEndStructure::EndLakeRare => on_ground(ctx, lakes::end_lake),
        BetterEndStructure::EternalPortal => portal::find(ctx),
        BetterEndStructure::GiantIceStar => Some(Stub::new([ctx.block_x(8), 80, ctx.block_z(8)], shapes::giant_ice_star)),
        BetterEndStructure::GiantMossyGlowshroom => on_ground(ctx, shapes::mossy_glowshroom),
        BetterEndStructure::Megalake => on_ground(ctx, lakes::megalake),
        BetterEndStructure::MegalakeSmall => on_ground(ctx, lakes::small_megalake),
        BetterEndStructure::Mountain => on_ground(ctx, mountain::crystal),
        BetterEndStructure::PaintedMountain => on_ground(ctx, mountain::painted),
        BetterEndStructure::SmallIsland => Some(Stub::new([ctx.block_x(8), 58, ctx.block_z(8)], shapes::small_island)),
        BetterEndStructure::SulphuricCave => on_ground(ctx, caves::sulphuric_cave),
    }
}

/// `FeatureBaseStructure.findGenerationPoint`: a column of the chunk, turned about by where the chunk is.
fn on_ground<'g>(ctx: &mut Context, pieces: fn(&mut Context) -> Vec<Piece>) -> Option<Stub<'g>> {
    let [chunk_x, chunk_z] = ctx.chunk;
    let mut random = LegacyRandom::new(i64::from(chunk_x.wrapping_add(chunk_z.wrapping_mul(10_387_313))));
    let [offset_x, offset_z] = match Rotation::random(&mut random) {
        Rotation::None => [ANCHOR_OFFSET, ANCHOR_OFFSET],
        Rotation::Clockwise90 => [-ANCHOR_OFFSET, ANCHOR_OFFSET],
        Rotation::Clockwise180 => [-ANCHOR_OFFSET, -ANCHOR_OFFSET],
        Rotation::CounterClockwise90 => [ANCHOR_OFFSET, -ANCHOR_OFFSET],
    };
    let [x, z] = [ctx.block_x(ANCHOR + offset_x), ctx.block_z(ANCHOR + offset_z)];
    let top = ctx.dimension.max_y();
    if !ctx.is_valid_biome([x, top, z]) {
        return None;
    }
    let y = ctx.dimension.first_occupied_height(x, z, HeightmapKind::WorldSurfaceWg);
    (y >= LOWEST_GROUND).then(|| Stub::new([x, y, z], pieces))
}

/// The column within the chunk that most of the structures draw first.
fn drawn_column(ctx: &mut Context) -> [i32; 2] {
    let x = between(4, 12, &mut ctx.random);
    let z = between(4, 12, &mut ctx.random);
    [ctx.block_x(x), ctx.block_z(z)]
}

/// `getFirstFreeHeight`.
fn free_height(ctx: &Context, x: i32, z: i32) -> i32 {
    ctx.dimension.base_height(x, z, HeightmapKind::WorldSurfaceWg)
}

/// The heights so far west, east, north and south of a column.
fn heights_around<'c>(ctx: &'c Context, [x, z]: [i32; 2], distance: i32) -> impl Iterator<Item = i32> + 'c {
    [[-distance, 0], [distance, 0], [0, -distance], [0, distance]].into_iter().map(move |[dx, dz]| free_height(ctx, x + dx, z + dz))
}

fn biome_of(ctx: &mut Context, [x, y, z]: [i32; 3]) -> Biome {
    ctx.noise_biome([x >> 2, y >> 2, z >> 2])
}

/// A position as the pieces save it, which is the world's origin if it is not there.
fn position(tag: &Compound, key: &str) -> [i32; 3] {
    tag.get(key).and_then(crate::save::position).unwrap_or_default()
}
