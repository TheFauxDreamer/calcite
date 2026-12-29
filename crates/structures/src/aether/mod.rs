//! The Aether's structures (`com.aetherteam.aether.world.structure` and `structurepiece`): where they start and which
//! pieces they are made of. `place::aether` places the pieces.

mod aercloud;
pub use aercloud::{chunk_hash, kept_order};
mod bronze;
mod gold;
mod portal;
pub use portal::heightmap as portal_heightmap;
mod silver;

use std::sync::LazyLock;

use calcite_data::Direction;
use calcite_worldgen::NoiseColumn;
use calcite_worldgen::tags::BlockTag;
use calcite_worldgen::template::{template, template_id};

use crate::context::{Context, Dimension};
use crate::definition::{AetherStructure, PortalPlacement, SavedProcessors, SavedProvider, TemplateId};
use crate::generate::Stub;
use crate::geometry::{BoundingBox, Mirror, Rotation, offset};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::piece::{Piece, TemplatePiece};

pub struct Aercloud {
    pub positions: Vec<[i32; 3]>,
    pub blocks: SavedProvider,
}

#[derive(Clone, Copy, Debug)]
pub struct GlowstoneProperties {
    pub mossiness: f32,
    pub air_pocket: bool,
    pub overgrown: bool,
    pub vines: bool,
    pub replace_with_holystone: bool,
}

pub struct GlowstonePortal {
    pub placement: PortalPlacement,
    pub properties: GlowstoneProperties,
}

static NON_BRONZE_SPAWNABLE: LazyLock<BlockTag> = LazyLock::new(|| BlockTag::load("aether:non_bronze_dungeon_spawnable"));

pub fn find_generation_point<'g>(structure: &'static AetherStructure, ctx: &mut Context) -> Option<Stub<'g>> {
    match structure {
        AetherStructure::BronzeDungeon(def) => bronze::find(ctx, def),
        AetherStructure::SilverDungeon(def) => Some(silver::find(ctx, def)),
        AetherStructure::GoldDungeon(def) => Some(gold::find(ctx, def)),
        AetherStructure::LargeAercloud { blocks, size, range_y } => Some(aercloud::find(ctx, *blocks, *size, *range_y)),
        AetherStructure::RuinedPortal { setups } => portal::find(ctx, setups),
    }
}

/// Whether the pieces' rotation pivot is one they set themselves, which they then save.
pub fn sets_pivot(kind: PieceKind) -> bool {
    matches!(kind, PieceKind::BronzeBossRoom | PieceKind::GoldBossRoom | PieceKind::SilverDungeonRoom)
}

fn size_of(id: TemplateId) -> [i32; 3] {
    template(id).size
}

/// `AetherTemplateStructurePiece`: a template piece with its own processor list, facing where its rotation turns south.
fn piece(kind: PieceKind, name: &str, position: [i32; 3], rotation: Rotation, processors: SavedProcessors) -> Piece {
    let id = template_id(name);
    let [x, _, z] = size_of(id);
    let pivot = match kind {
        PieceKind::BronzeBossRoom | PieceKind::GoldBossRoom => [x >> 1, 0, z >> 1],
        PieceKind::SilverDungeonRoom => [x / 2 - 4, 0, z / 2 - 4],
        _ => [0; 3],
    };
    let template = TemplatePiece::new(id, position, rotation, Mirror::None, pivot).with(LegacyData::AetherTemplate(processors));
    Piece { orientation: Some(facing(rotation)), ..Piece::template(kind, 0, template) }
}

pub fn facing(rotation: Rotation) -> Direction {
    rotation.rotate(Direction::South)
}

fn tunnel_from_odd_square_room(bb: &BoundingBox, direction: Direction, width: i32) -> [i32; 3] {
    let [step_x, _, step_z] = direction.offset();
    let from_center = if direction.axis() == 0 { bb.z_span() } else { bb.x_span() } >> 1;
    let sided = width >> 1;
    let x = step_x * from_center - step_z * sided - step_x.max(0);
    let z = step_z * from_center + step_x * sided - step_z.max(0);
    offset(bb.center(), [x, -(bb.y_span() >> 1), z])
}

fn tunnel_from_even_square_room(bb: &BoundingBox, direction: Direction, width: i32) -> [i32; 3] {
    let [step_x, _, step_z] = direction.offset();
    let from_center = (if direction.axis() == 0 { bb.z_span() } else { bb.x_span() } + 1) >> 1;
    let sided = width >> 1;
    let x = step_x * from_center - step_z * sided - step_x.max(0) + step_z.min(0);
    let z = step_z * from_center + step_x * sided - step_z.max(0) - step_x.max(0);
    offset(bb.center(), [x, -(bb.y_span() >> 1), z])
}

/// `GlowstoneRuinedPortalStructure.isSuitable`: solid ground, or a block that is neither air nor excluded.
fn is_suitable(column: &NoiseColumn, y: i32, excluded: &BlockTag) -> bool {
    column.block(y).is_none_or(|state| !state.is_air() && !excluded.contains(state.block()))
}

fn corner_columns(dimension: &Dimension, [min_x, min_z]: [i32; 2], [max_x, max_z]: [i32; 2]) -> [NoiseColumn; 4] {
    [[min_x, min_z], [min_x, max_z], [max_x, min_z], [max_x, max_z]].map(|[x, z]| dimension.base_column(x, z))
}

/// The columns one block outside each corner of the chunk.
fn chunk_corner_columns(dimension: &Dimension, [chunk_x, chunk_z]: [i32; 2]) -> [NoiseColumn; 4] {
    let [x, z] = [chunk_x << 4, chunk_z << 4];
    corner_columns(dimension, [x - 1, z - 1], [x + 16, z + 16])
}
