use calcite_data::Direction;
use calcite_random::RandomSource;
use calcite_worldgen::HeightmapKind;
use calcite_worldgen::template::template_id;

use super::{NON_BRONZE_SPAWNABLE, chunk_corner_columns, corner_columns, facing, is_suitable, piece, size_of, tunnel_from_even_square_room};
use crate::context::{Context, Dimension};
use crate::definition::{BronzeDungeonDef, SavedProcessors};
use crate::generate::Stub;
use crate::geometry::{BoundingBox, Mirror, Rotation, offset, template_box};
use crate::kind::PieceKind;
use crate::piece::{Piece, PieceData};

const BOSS_ROOM: &str = "aether:bronze_dungeon/boss_room";
const CHEST_ROOM: &str = "aether:bronze_dungeon/chest_room";
const SQUARE_TUNNEL: &str = "aether:bronze_dungeon/square_tunnel";
const LOBBY: &str = "aether:bronze_dungeon/lobby";
const ENTRANCE: &str = "aether:bronze_dungeon/entrance";
const END_CORRIDOR: &str = "aether:bronze_dungeon/end_corridor";
const REACH: i32 = 3;
const LONGEST_TUNNEL: i32 = 100;
const RUINS_INSET: i32 = 3;
const RUINS_ABOVE_GROUND: i32 = 4;

pub fn find<'g>(ctx: &mut Context, def: &'static BronzeDungeonDef) -> Option<Stub<'g>> {
    let bottom = ctx.dimension.land_bottom();
    let [chunk_x, chunk_z] = ctx.chunk;
    let nearby = (-1..=1).flat_map(|x| (-1..=1).map(move |z| [x, z])).filter(|&step| step != [0, 0]);
    let (chunk, height) = std::iter::once([0, 0])
        .chain(nearby)
        .map(|[x, z]| [chunk_x + x, chunk_z + z])
        .map(|chunk| (chunk, starting_height(ctx.dimension, chunk, def)))
        .find(|&(_, height)| height > bottom)?;
    let start = [chunk[0] << 4, height, chunk[1] << 4];
    Some(Stub::new(start, move |ctx| pieces(ctx, def, start)))
}

/// The middle of the thickest ground that holds the boss room at each corner of the chunk.
fn starting_height(dimension: &Dimension, chunk: [i32; 2], def: &BronzeDungeonDef) -> i32 {
    let columns = chunk_corner_columns(dimension, chunk);
    let room_height = size_of(template_id(BOSS_ROOM))[1];
    let bottom = dimension.land_bottom();
    let mut height = bottom;
    let mut thickness = room_height + 2;
    let mut current = 0;
    for y in bottom + def.above_bottom..=dimension.max_y() + 1 - def.below_top {
        if columns.iter().all(|column| is_suitable(column, y, &NON_BRONZE_SPAWNABLE)) {
            current += 1;
            continue;
        }
        if current > thickness {
            thickness = current;
            height = y;
        }
        current = 0;
    }
    height - (thickness + room_height) / 2
}

struct Connection {
    direction: Direction,
    end: usize,
}

/// `BronzeDungeonBuilder`. `rooms` holds every piece drawn, `nodes` those that are part of the dungeon, in order, and
/// `edges` the ways out of each piece. Java walks its edges by identity hash when it adds the hallways; here they come in
/// the order they were made.
struct Builder<'b, 'a, 'c> {
    ctx: &'b mut Context<'a, 'c>,
    def: &'static BronzeDungeonDef,
    node_width: i32,
    edge_width: i32,
    edge_length: i32,
    rooms: Vec<Piece>,
    nodes: Vec<usize>,
    edges: Vec<Vec<Connection>>,
    hallways: Vec<usize>,
}

fn pieces(ctx: &mut Context, def: &'static BronzeDungeonDef, start: [i32; 3]) -> Vec<Piece> {
    let node_width = size_of(template_id(CHEST_ROOM))[0];
    let [edge_width, _, edge_length] = size_of(template_id(SQUARE_TUNNEL));
    let mut builder = Builder { ctx, def, node_width, edge_width, edge_length, rooms: Vec::new(), nodes: Vec::new(), edges: Vec::new(), hallways: Vec::new() };
    if !builder.build(start) {
        return Vec::new();
    }
    let Builder { rooms, nodes, hallways, .. } = builder;
    let (boss, nodes) = nodes.split_first().expect("a built dungeon has its boss room");
    let mut rooms: Vec<Option<Piece>> = rooms.into_iter().map(Some).collect();
    nodes.iter().chain(&hallways).chain([boss]).map(|&index| rooms[index].take().expect("each room is one node or hallway")).collect()
}

fn turns(rotation: Rotation) -> Vec<Rotation> {
    vec![rotation.then(Rotation::CounterClockwise90), rotation, rotation.then(Rotation::Clockwise90)]
}

impl Builder<'_, '_, '_> {
    fn build(&mut self, start: [i32; 3]) -> bool {
        let def = self.def;
        let Some(rotation) = self.boss_room_rotation(start) else {
            return false;
        };
        let direction = facing(rotation);
        let boss = self.choose(PieceKind::BronzeBossRoom, BOSS_ROOM, start, rotation, def.boss);
        let hallway_at = tunnel_from_even_square_room(&self.rooms[boss].bb.moved(0, 2, 0), direction, self.edge_width);
        let hallway = self.choose(PieceKind::BronzeDungeonRoom, SQUARE_TUNNEL, hallway_at, rotation, def.rooms);
        let room_at = tunnel_from_even_square_room(&self.rooms[hallway].bb, direction, self.node_width);
        let first = self.choose(PieceKind::BronzeDungeonRoom, CHEST_ROOM, room_at, rotation, def.rooms);
        self.nodes.extend([boss, first]);
        self.connect(boss, first, hallway, direction);
        for _ in 2..def.max_rooms.max(3) - 1 {
            self.propagate(first, false);
        }
        self.propagate(first, true);
        let lobby = *self.nodes.last().expect("the dungeon has rooms");
        self.build_end_tunnel(lobby, start);
        self.build_surface_tunnel();
        true
    }

    /// Picks from the options for a room, of which each has one.
    fn choose(&mut self, kind: PieceKind, name: &str, position: [i32; 3], rotation: Rotation, processors: SavedProcessors) -> usize {
        self.ctx.random.next_int_bounded(1);
        self.rooms.push(piece(kind, name, position, rotation, processors));
        self.edges.push(Vec::new());
        self.rooms.len() - 1
    }

    fn connect(&mut self, start: usize, end: usize, hallway: usize, direction: Direction) {
        self.edges[start].push(Connection { direction, end });
        self.hallways.push(hallway);
    }

    fn rotation(&self, room: usize) -> Rotation {
        match &self.rooms[room].data {
            PieceData::Template(template) => template.rotation,
            _ => Rotation::None,
        }
    }

    fn position(&self, room: usize) -> [i32; 3] {
        match &self.rooms[room].data {
            PieceData::Template(template) => template.position,
            _ => [0; 3],
        }
    }

    fn propagate(&mut self, current: usize, place_lobby: bool) -> bool {
        let mut rotations = turns(self.rotation(current));
        for remaining in (1..=3).rev() {
            let rotation = rotations.remove(self.ctx.random.next_int_bounded(remaining) as usize);
            let direction = facing(rotation);
            if let Some(connection) = self.edges[current].iter().find(|connection| connection.direction == direction) {
                if self.propagate(connection.end, place_lobby) {
                    return true;
                }
                continue;
            }
            let hallway_at = tunnel_from_even_square_room(&self.rooms[current].bb, direction, self.edge_width);
            let hallway = self.choose(PieceKind::BronzeDungeonRoom, SQUARE_TUNNEL, hallway_at, rotation, self.def.rooms);
            let room_at = tunnel_from_even_square_room(&self.rooms[hallway].bb, direction, self.node_width);
            let room = self.choose(PieceKind::BronzeDungeonRoom, if place_lobby { LOBBY } else { CHEST_ROOM }, room_at, rotation, self.def.rooms);
            let bb = self.rooms[room].bb;
            let collision = self.nodes.iter().copied().find(|&node| self.rooms[node].bb.intersects(&bb));
            let [x, _, z] = self.position(room);
            let [chunk_x, chunk_z] = self.ctx.chunk;
            let near = ((x >> 4) - chunk_x).abs().max(((z >> 4) - chunk_z).abs()) <= REACH;
            if !near || !self.is_covered(&bb) {
                continue;
            }
            match collision {
                None => {
                    self.connect(current, room, hallway, direction);
                    self.nodes.push(room);
                    return true;
                }
                Some(other) if self.rooms[other].kind != PieceKind::BronzeBossRoom => {
                    if !self.edges[other].iter().any(|connection| connection.end == current) {
                        self.connect(current, room, hallway, direction);
                    }
                }
                Some(_) => {}
            }
        }
        false
    }

    fn build_end_tunnel(&mut self, lobby: usize, origin: [i32; 3]) {
        let mut rotations = turns(self.rotation(lobby));
        let mut longest: Option<Vec<usize>> = None;
        for remaining in (1..=3).rev() {
            let rotation = rotations.remove(self.ctx.random.next_int_bounded(remaining) as usize);
            let (tunnel, opens) = self.tunnel_from_room(lobby, rotation, origin);
            if opens {
                longest = Some(tunnel);
                break;
            }
            if longest.as_ref().is_none_or(|longest| tunnel.len() > longest.len()) {
                longest = Some(tunnel);
            }
        }
        self.nodes.extend(longest.into_iter().flatten());
    }

    fn tunnel_from_room(&mut self, room: usize, rotation: Rotation, origin: [i32; 3]) -> (Vec<usize>, bool) {
        let direction = facing(rotation);
        let [width, _, length] = size_of(template_id(ENTRANCE));
        let entrance_at = tunnel_from_even_square_room(&self.rooms[room].bb, direction, width);
        let mut tunnel = vec![self.choose(PieceKind::BronzeDungeonRoom, ENTRANCE, entrance_at, rotation, self.def.rooms)];
        let mut connected = room;
        let mut position = direction.relative(entrance_at);
        loop {
            let next = self.choose(PieceKind::BronzeTunnel, END_CORRIDOR, position, rotation, self.def.tunnels);
            let bb = self.rooms[next].bb;
            if self.nodes.iter().any(|&node| node != connected && self.rooms[node].bb.intersects(&bb)) {
                return (tunnel, false);
            }
            tunnel.push(next);
            connected = next;
            let [x, y, z] = position;
            let column = self.ctx.dimension.base_column(x, z);
            if column.is_empty(y) && column.is_empty(bb.max_y) {
                return (tunnel, true);
            }
            if (origin[0] - x).abs() >= LONGEST_TUNNEL || (origin[2] - z).abs() >= LONGEST_TUNNEL {
                return (tunnel, false);
            }
            let [step_x, _, step_z] = direction.offset();
            position = offset(position, [step_x * length, 0, step_z * length]);
        }
    }

    /// The ragged shaft above the last wide room, for players to find the dungeon by.
    fn build_surface_tunnel(&mut self) {
        let wide = |bb: &BoundingBox| bb.x_span() > RUINS_INSET * 2 && bb.z_span() > RUINS_INSET * 2;
        let Some(lobby) = self.nodes.iter().rev().map(|&node| self.rooms[node].bb).find(wide) else {
            return;
        };
        let [x, _, z] = lobby.center();
        let surface = self.ctx.dimension.first_occupied_height(x, z, HeightmapKind::OceanFloorWg);
        let ceiling = lobby.max_y + 1;
        if ceiling > surface {
            return;
        }
        let bb = BoundingBox::new(
            lobby.min_x + RUINS_INSET,
            ceiling,
            lobby.min_z + RUINS_INSET,
            lobby.max_x - RUINS_INSET,
            ceiling.max(surface + RUINS_ABOVE_GROUND),
            lobby.max_z - RUINS_INSET,
        );
        self.rooms.push(Piece { orientation: Some(Direction::South), ..Piece::new(PieceKind::BronzeSurfaceRuins, 0, bb) });
        self.edges.push(Vec::new());
        self.nodes.push(self.rooms.len() - 1);
    }

    fn is_covered(&self, bb: &BoundingBox) -> bool {
        let columns = corner_columns(self.ctx.dimension, [bb.min_x - 1, bb.min_z - 1], [bb.max_x + 1, bb.max_z + 1]);
        columns.iter().all(|column| (bb.min_y - 1..=bb.max_y + 1).all(|y| is_suitable(column, y, &NON_BRONZE_SPAWNABLE)))
    }

    fn boss_room_rotation(&mut self, start: [i32; 3]) -> Option<Rotation> {
        let boss_box = BoundingBox::from_corners(start, offset(start, size_of(template_id(BOSS_ROOM))));
        let room_size = size_of(template_id(CHEST_ROOM));
        Rotation::shuffled(&mut self.ctx.random).into_iter().find(|&rotation| {
            let direction = facing(rotation);
            let [step_x, _, step_z] = direction.offset();
            let beside = tunnel_from_even_square_room(&boss_box, direction, self.node_width);
            let neighbor = offset(beside, [step_x * (self.edge_length + boss_box.x_span()), 0, step_z * (self.edge_length + boss_box.z_span())]);
            self.is_covered(&template_box(neighbor, rotation, [0; 3], Mirror::None, room_size))
        })
    }
}
