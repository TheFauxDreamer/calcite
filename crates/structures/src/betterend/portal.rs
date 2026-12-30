//! The eternal portal (`EternalPortalStructure`, and BCLib's `TemplateStructure`, which it is made from).

use calcite_data::BlockState;
use calcite_random::RandomSource;
use calcite_worldgen::feature::traits::{can_be_replaced, is_solid};
use calcite_worldgen::template::{template, template_id};
use calcite_worldgen::{NoiseColumn, block, state};

use super::{Weathering, free_height};
use crate::context::Context;
use crate::generate::Stub;
use crate::geometry::{Mirror, Rotation, offset, template_box, transform};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::piece::{Piece, TemplatePiece};

const TEMPLATE: &str = "betterend:portal/eternal_portal";
const SUNK: i32 = 2;
const CLOSEST_SQUARED: i64 = 1024;
const LOWEST_GROUND: i32 = 5;
const LEAST_BASE: usize = 3;
const LEAST_AIR: f32 = 0.6;
const MIRRORS: [Mirror; 3] = [Mirror::None, Mirror::LeftRight, Mirror::FrontBack];

/// A column's block, where plain ground counts as stone.
fn block_in(column: &NoiseColumn, y: i32) -> BlockState {
    column.block(y).unwrap_or(state!("minecraft:stone"))
}

/// The first air over solid ground from the sea's level up.
fn floor_in(column: &NoiseColumn, from: i32, to: i32) -> i32 {
    let is_floor = |y: &i32| block_in(column, *y).block() == block!("minecraft:air") && is_solid(block_in(column, y - 1));
    (from..to).find(is_floor).unwrap_or(from.max(to))
}

fn air_share(column: &NoiseColumn, y: i32, height: i32) -> f32 {
    let is_open = |&y: &i32| {
        let state = block_in(column, y);
        state.is_air() || can_be_replaced(state)
    };
    (y..y + height).filter(is_open).count() as f32 / height as f32
}

pub fn find<'g>(ctx: &mut Context) -> Option<Stub<'g>> {
    let [center_x, center_z] = [ctx.block_x(8), ctx.block_z(8)];
    let [chunk_x, chunk_z] = ctx.chunk.map(i64::from);
    if !ctx.is_valid_biome([center_x, 5, center_z]) || chunk_x * chunk_x + chunk_z * chunk_z < CLOSEST_SQUARED || free_height(ctx, center_x, center_z) < LOWEST_GROUND {
        return None;
    }
    let [x, z] = [ctx.min_block_x(), ctx.min_block_z()];
    let (min_y, max_y) = (ctx.dimension.min_y, ctx.dimension.max_y());
    let random_y = min_y + ctx.random.next_int_bounded(max_y - min_y + 1);
    if !ctx.is_valid_biome([x, random_y, z]) {
        return None;
    }
    let id = template_id(TEMPLATE);
    let size = template(id).size;
    let sea_level = ctx.dimension.sea_level();
    let highest = ctx.dimension.height.min(ctx.dimension.generation().depth) - 4 - (size[1] - SUNK);
    let half = [size[0] / 2, 0, size[2] / 2];
    let rotation = Rotation::random(&mut ctx.random);
    let mirror = MIRRORS[ctx.random.next_int_bounded(3) as usize];
    let bb = template_box([x, 0, z], rotation, half, mirror, size);
    let [middle_x, _, middle_z] = bb.center();
    let columns = [[middle_x, middle_z], [bb.min_x, bb.min_z], [bb.max_x, bb.min_z], [bb.min_x, bb.max_z], [bb.max_x, bb.max_z]];
    let columns = columns.map(|[x, z]| ctx.dimension.base_column(x, z));
    let y = columns.iter().map(|column| floor_in(column, sea_level, highest)).min()?;
    if y >= highest || y < sea_level || !ctx.is_valid_biome([center_x, y, center_z]) {
        return None;
    }
    if columns.iter().filter(|column| is_solid(block_in(column, y - 1))).count() < LEAST_BASE {
        return None;
    }
    let share = columns.iter().fold(0.0, |sum, column| sum + air_share(column, y, bb.y_span())) / columns.len() as f32;
    if share < LEAST_AIR {
        return None;
    }
    let erosion = ctx.random.next_int_bounded(5);
    let broken = (block!("betterend:flavolite_runed_eternal"), ctx.random.next_int_bounded(i32::MAX));
    let weathering = Weathering { erosion, cover: true, broken: Some(broken) };
    let [shift_x, _, shift_z] = transform(half, mirror, rotation, half);
    let position = offset([x, y, z], [-shift_x, -SUNK, -shift_z]);
    let piece = TemplatePiece::new(id, position, rotation, mirror, half).with(LegacyData::Weathered(weathering));
    Some(Stub::built([x, y, z], vec![Piece::template(PieceKind::WeatheredTemplate, 0, piece)]))
}
