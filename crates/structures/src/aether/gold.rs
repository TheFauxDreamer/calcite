use calcite_data::Direction;
use calcite_random::RandomSource;
use calcite_worldgen::HeightmapKind;
use calcite_worldgen::template::template_id;

use super::{facing, piece, size_of, tunnel_from_even_square_room, tunnel_from_odd_square_room};
use crate::context::Context;
use crate::definition::GoldDungeonDef;
use crate::generate::Stub;
use crate::geometry::{BoundingBox, Rotation, offset};
use crate::kind::PieceKind;
use crate::piece::{Piece, offset_vertically};

const BOSS_ROOM: &str = "aether:gold_dungeon/boss_room";
const TUNNEL: &str = "aether:gold_dungeon/tunnel";
const STUB: &str = "aether:gold_dungeon/stub";
const EXTRA_STUBS: i32 = 5;
const STUB_DISTANCE: f32 = 24.0;
const CAVES: i32 = 18;
const CAVE_SPREAD: i32 = 24;

pub fn find<'g>(ctx: &mut Context, def: &'static GoldDungeonDef) -> Stub<'g> {
    let [x, z] = [ctx.block_x(8), ctx.block_z(8)];
    let ground = ctx.dimension.base_height(x, z, HeightmapKind::WorldSurfaceWg) - def.below_terrain;
    let height = ground.max(def.min_y + ctx.random.next_int_bounded(def.range_y));
    let start = [x, height, z];
    Stub::new(start, move |ctx| pieces(ctx, def, start))
}

fn halved(name: &str) -> [i32; 3] {
    size_of(template_id(name)).map(|length| length / -2)
}

fn floor(value: f64) -> i32 {
    value.floor() as i32
}

fn pieces(ctx: &mut Context, def: &GoldDungeonDef, start: [i32; 3]) -> Vec<Piece> {
    let random = &mut ctx.random;
    let island = piece(PieceKind::GoldIsland, "aether:gold_dungeon/island", start, Rotation::None, def.islands);
    let center = island.bb.center();
    let mut pieces = vec![island];
    let stub_offset = halved(STUB);
    for _ in 0..def.stub_count + random.next_int_bounded(EXTRA_STUBS) {
        let angle = random.next_float() * std::f32::consts::TAU;
        let distance = (random.next_float() * 0.125 + 0.7) * STUB_DISTANCE;
        let [angle, distance] = [f64::from(angle), f64::from(distance)];
        let x = floor(calcite_math::cos(angle) * distance);
        let y = -floor(24.0 * f64::from(random.next_float()) * 0.3);
        let z = floor(-calcite_math::sin(angle) * distance);
        pieces.push(piece(PieceKind::GoldStub, STUB, offset(offset(center, [x, y, z]), stub_offset), Rotation::None, def.islands));
    }
    for _ in 0..CAVES {
        let at = center.map(|value| value + random.next_int_bounded(CAVE_SPREAD) - random.next_int_bounded(CAVE_SPREAD));
        pieces.push(Piece::new(PieceKind::GumdropCave, 0, BoundingBox::at(at)));
    }
    let rotation = Rotation::random(random);
    let direction = facing(rotation);
    let [step_x, _, step_z] = direction.offset();
    let boss_at = offset(offset(center, halved(BOSS_ROOM)), [-step_x, 0, -step_z]);
    let boss_room = piece(PieceKind::GoldBossRoom, BOSS_ROOM, boss_at, rotation, def.boss);
    let (tunnel, rise) = tunnel_from(ctx, def, &boss_room, rotation, direction);
    pieces.extend([tunnel, boss_room]);
    if rise > 0 {
        offset_vertically(&mut pieces, rise);
    }
    pieces
}

/// The tunnel out of the boss room, and how far the dungeon has to rise for its end to be exposed.
fn tunnel_from(ctx: &Context, def: &GoldDungeonDef, room: &Piece, rotation: Rotation, direction: Direction) -> (Piece, i32) {
    let width = size_of(template_id(TUNNEL))[0];
    let [step_x, _, step_z] = direction.offset();
    let start = offset(tunnel_from_odd_square_room(&room.bb, direction, width), [step_x * 3, 1, step_z * 3]);
    let tunnel = piece(PieceKind::GoldTunnel, TUNNEL, start, rotation, def.tunnels);
    let [end_x, _, end_z] = tunnel_from_even_square_room(&tunnel.bb, direction, width);
    let rise = ctx.dimension.base_height(end_x, end_z, HeightmapKind::WorldSurfaceWg) - start[1];
    (tunnel, rise)
}
