use std::sync::LazyLock;

use calcite_random::RandomSource;
use calcite_worldgen::HeightmapKind;
use calcite_worldgen::tags::BlockTag;
use calcite_worldgen::template::template_id;

use super::{GlowstonePortal, GlowstoneProperties, chunk_corner_columns, is_suitable, size_of};
use crate::context::Context;
use crate::definition::{GlowstoneSetupDef, PortalPlacement};
use crate::generate::Stub;
use crate::geometry::{BoundingBox, Mirror, Rotation, template_box};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::piece::{Piece, TemplatePiece};
use crate::random::random_between_inclusive;

const PORTALS: i32 = 10;
const GIANT_PORTALS: i32 = 3;
const GIANT_CHANCE: f32 = 0.05;
const LOWEST_ABOVE_BOTTOM: i32 = 15;
const CORNERS_ON_GROUND: usize = 3;

static NON_SPAWNABLE: LazyLock<BlockTag> = LazyLock::new(|| BlockTag::load("aether:non_ruined_portal_spawnable"));

pub fn heightmap(placement: PortalPlacement) -> HeightmapKind {
    if placement == PortalPlacement::OnOceanFloor { HeightmapKind::OceanFloor } else { HeightmapKind::WorldSurface }
}

fn choose_setup<'s>(setups: &'s [GlowstoneSetupDef], random: &mut impl RandomSource) -> &'s GlowstoneSetupDef {
    if let [setup] = setups {
        return setup;
    }
    let total: f32 = setups.iter().map(|setup| setup.weight).sum();
    let mut pick = random.next_float();
    setups
        .iter()
        .find(|setup| {
            pick -= setup.weight / total;
            pick < 0.0
        })
        .expect("a glowstone portal setup is chosen")
}

fn sample(random: &mut impl RandomSource, threshold: f32) -> bool {
    if threshold == 0.0 {
        false
    } else if threshold == 1.0 {
        true
    } else {
        random.next_float() < threshold
    }
}

fn suitable_y(ctx: &mut Context, placement: PortalPlacement, surface: i32, bb: &BoundingBox) -> i32 {
    let lowest = ctx.dimension.min_y + LOWEST_ABOVE_BOTTOM;
    let mut y = if placement == PortalPlacement::PartlyBuried { surface - bb.y_span() + random_between_inclusive(&mut ctx.random, 2, 8) } else { surface };
    let columns = [[bb.min_x, bb.min_z], [bb.max_x, bb.min_z], [bb.min_x, bb.max_z], [bb.max_x, bb.max_z]].map(|[x, z]| ctx.dimension.base_column(x, z));
    let on_ocean_floor = placement == PortalPlacement::OnOceanFloor;
    while y > lowest {
        let grounded = columns.iter().filter(|column| if on_ocean_floor { column.is_solid(y) } else { !column.is_empty(y) }).count();
        if grounded >= CORNERS_ON_GROUND {
            break;
        }
        y -= 1;
    }
    y
}

pub fn find<'g>(ctx: &mut Context, setups: &'static [GlowstoneSetupDef]) -> Option<Stub<'g>> {
    let setup = choose_setup(setups, &mut ctx.random);
    let properties = GlowstoneProperties {
        air_pocket: sample(&mut ctx.random, setup.air_pocket_probability),
        mossiness: setup.mossiness,
        overgrown: setup.overgrown,
        vines: setup.vines,
        replace_with_holystone: setup.replace_with_holystone,
    };
    let (kind, count) = if ctx.random.next_float() < GIANT_CHANCE { ("giant_portal", GIANT_PORTALS) } else { ("portal", PORTALS) };
    let id = template_id(&format!("aether:ruined_portal/{kind}_{}", ctx.random.next_int_bounded(count) + 1));
    let size = size_of(id);
    let rotation = Rotation::random(&mut ctx.random);
    let mirror = if ctx.random.next_float() < 0.5 { Mirror::None } else { Mirror::FrontBack };
    let pivot = [size[0] / 2, 0, size[2] / 2];
    let [base_x, base_z] = [ctx.min_block_x(), ctx.min_block_z()];
    let bb = template_box([base_x, 0, base_z], rotation, pivot, mirror, size);
    let [center_x, _, center_z] = bb.center();
    let surface = ctx.dimension.base_height(center_x, center_z, heightmap(setup.placement)) - 1;
    let y = suitable_y(ctx, setup.placement, surface, &bb);
    if !chunk_corner_columns(ctx.dimension, ctx.chunk).iter().any(|column| is_suitable(column, y, &NON_SPAWNABLE)) {
        return None;
    }
    let origin = [base_x, y, base_z];
    let extra = LegacyData::GlowstonePortal(GlowstonePortal { placement: setup.placement, properties });
    let portal = TemplatePiece::new(id, origin, rotation, mirror, pivot).with(extra);
    Some(Stub::built(origin, vec![Piece::template(PieceKind::GlowstoneRuinedPortal, 0, portal)]))
}
