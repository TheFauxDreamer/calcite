use calcite_data::Direction;
use calcite_nbt::{Compound, Tag};
use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::HeightmapKind;

use super::aercloud::{Cloud, cloud_piece};
use super::{facing, piece};
use crate::context::Context;
use crate::definition::{SavedProvider, SilverDungeonDef};
use crate::generate::Stub;
use crate::geometry::{BoundingBox, Rotation, offset};
use crate::kind::PieceKind;
use crate::piece::Piece;

const CHEST_ROOM: u32 = 0b1;
const STAIRS: u32 = 0b10;
const FINAL_STAIRS: u32 = 0b100;
const STAIRS_MIDDLE: u32 = 0b1000;
const STAIRS_TOP: u32 = 0b10000;
const ROOM_TYPES: u32 = 0b11111;
const NORTH_DOOR: u32 = 0b10_0000;
const WEST_DOOR: u32 = 0b100_0000;
const VISITED: u32 = 0b1000_0000;
const SIZE: usize = 3;
const ROOM_STEP: i32 = 7;
const FLOOR_STEP: i32 = 5;
const CLOUD_TRIES: i32 = 100;

pub fn find<'g>(ctx: &mut Context, def: &'static SilverDungeonDef) -> Stub<'g> {
    let [x, z] = [ctx.block_x(8), ctx.block_z(8)];
    let lowest = ctx.dimension.base_height(x, z, HeightmapKind::WorldSurfaceWg) - def.below_terrain;
    let random = &mut ctx.random;
    let height = if random.next_int_bounded(5) < 3 {
        let above = lowest + def.above_terrain;
        if above < def.max_y { above + random.next_int_bounded(def.max_y - above) } else { above }
    } else {
        lowest.max(def.min_y + random.next_int_bounded(def.range_y))
    };
    let start = [x, height, z];
    Stub::new(start, move |ctx| pieces(&mut ctx.random, def, start))
}

fn pieces(random: &mut LegacyRandom, def: &SilverDungeonDef, start: [i32; 3]) -> Vec<Piece> {
    let rotation = Rotation::random(random);
    let direction = facing(rotation);
    let [step_x, _, step_z] = direction.offset();
    let along = |direction: Direction, distance: i32| direction.offset().map(|step| step * distance);
    let elevated = offset(offset(start, along(rotation.rotate(Direction::North), 54)), along(rotation.rotate(Direction::West), 15));
    let mut pieces = cloud_bed(random, elevated, direction);
    let rear = piece(PieceKind::SilverTemplePiece, "aether:silver_dungeon/rear", elevated, rotation, def.rooms);
    let front = offset(elevated, [step_x * rear.bb.x_span(), 0, step_z * rear.bb.z_span()]);
    pieces.push(rear);
    let boss_at = offset(elevated, [(step_x + step_z) * 5, 3, (step_z - step_x) * 5]);
    pieces.push(piece(PieceKind::SilverBossRoom, "aether:silver_dungeon/boss_room", boss_at, rotation, def.boss));
    pieces.push(piece(PieceKind::SilverTemplePiece, "aether:silver_dungeon/skeleton", front, rotation, def.rooms));
    Grid::new(random).assemble(&mut pieces, def, front, rotation);
    pieces
}

fn cloud_bed(random: &mut LegacyRandom, origin: [i32; 3], direction: Direction) -> Vec<Piece> {
    let ([size_x, size_z], [corner_x, corner_z]) = match direction {
        Direction::South => ([50, 77], [-10, -11]),
        Direction::North => ([50, 77], [-40, -66]),
        Direction::East => ([77, 50], [-11, -40]),
        _ => ([77, 50], [-66, -10]),
    };
    let mut cloud = Cloud::default();
    for _ in 0..CLOUD_TRIES {
        let mut x = origin[0] + corner_x + random.next_int_bounded(size_x);
        let mut y = origin[1] - 1;
        let mut z = origin[2] + corner_z + random.next_int_bounded(size_z);
        let x_tendency = random.next_int_bounded(3) - 1;
        let z_tendency = random.next_int_bounded(3) - 1;
        for _ in 0..10 {
            x += random.next_int_bounded(3) - 1 + x_tendency;
            if random.next_boolean() {
                y += random.next_int_bounded(3) - 1;
            }
            z += random.next_int_bounded(3) - 1 + z_tendency;
            cloud.puff(random, [x, y, z], 1);
        }
    }
    let blocks = cold_aercloud();
    cloud
        .into_hashed_chunks()
        .into_iter()
        .map(|([chunk_x, chunk_z], positions)| {
            let [x, z] = [chunk_x << 4, chunk_z << 4];
            cloud_piece(positions, blocks, BoundingBox::new(x, origin[1], z, x + 15, origin[1], z + 15), direction)
        })
        .collect()
}

fn cold_aercloud() -> SavedProvider {
    static BLOCKS: std::sync::OnceLock<SavedProvider> = std::sync::OnceLock::new();
    *BLOCKS.get_or_init(|| {
        let mut properties = Compound::new();
        properties.insert("double_drops".to_owned(), Tag::String("true".to_owned()));
        let mut tag = Compound::new();
        tag.insert("id".to_owned(), Tag::String("aether:cold_aercloud".to_owned()));
        tag.insert("properties".to_owned(), Tag::Compound(properties));
        calcite_worldgen::tables::structures::load_provider(&Tag::Compound(tag)).expect("a double dropping cold aercloud is a block state")
    })
}

/// `SilverDungeonBuilder`: three floors of three by three rooms, `rooms[x][y][z]`.
struct Grid {
    rooms: [[[u32; SIZE]; SIZE]; SIZE],
}

impl Grid {
    fn new(random: &mut LegacyRandom) -> Grid {
        let mut grid = Grid { rooms: [[[0; SIZE]; SIZE]; SIZE] };
        let mut column = || random.next_int_bounded(SIZE as i32) as usize;
        let last = column();
        grid.rooms[last][0][0] = FINAL_STAIRS;
        grid.rooms[last][1][0] = STAIRS_MIDDLE;
        grid.rooms[last][2][0] = STAIRS_TOP;
        let first = column();
        grid.rooms[first][0][1] = STAIRS;
        grid.rooms[first][1][1] = STAIRS_TOP;
        let second = column();
        grid.rooms[second][1][2] = STAIRS;
        grid.rooms[second][2][2] = STAIRS_TOP;
        for y in 0..SIZE {
            grid.traverse(random, [1, y as i32, 1], 0);
            for z in 0..SIZE {
                for x in 0..SIZE {
                    if grid.rooms[x][y][z] & ROOM_TYPES == 0 && random.next_int_bounded(3) != 0 {
                        grid.rooms[x][y][z] |= CHEST_ROOM;
                    }
                }
            }
        }
        grid
    }

    fn room(&mut self, [x, y, z]: [i32; 3]) -> Option<&mut u32> {
        let index = |value: i32| usize::try_from(value).ok();
        self.rooms.get_mut(index(x)?)?.get_mut(index(y)?)?.get_mut(index(z)?)
    }

    fn mark(&mut self, position: [i32; 3], door: u32) {
        *self.room(position).expect("a door is in the grid") |= door;
    }

    fn traverse(&mut self, random: &mut LegacyRandom, position: [i32; 3], avoid: u32) -> bool {
        let Some(room) = self.room(position) else {
            return false;
        };
        if *room & avoid != 0 {
            return false;
        }
        if *room & VISITED != 0 {
            return random.next_int_bounded(3) == 0;
        }
        let blacklist = neighbor_blacklist(*room);
        *room |= VISITED;
        let mut directions = vec![Direction::North, Direction::West, Direction::South, Direction::East];
        while !directions.is_empty() {
            let direction = directions.remove(random.next_int_bounded(directions.len() as i32) as usize);
            let next = direction.relative(position);
            if !self.traverse(random, next, blacklist) {
                continue;
            }
            match direction {
                Direction::North => self.mark(position, NORTH_DOOR),
                Direction::South => self.mark(next, NORTH_DOOR),
                Direction::West => self.mark(position, WEST_DOOR),
                _ => self.mark(next, WEST_DOOR),
            }
        }
        true
    }

    fn assemble(&self, pieces: &mut Vec<Piece>, def: &SilverDungeonDef, start: [i32; 3], rotation: Rotation) {
        let direction = facing(rotation);
        let [step_x, _, step_z] = direction.offset();
        let start = offset(start, [step_z * 5 - step_x, 5, -step_x * 5 - step_z]);
        let sideways = rotation.then(Rotation::Clockwise90);
        let wall = |door: bool| if door { "aether:silver_dungeon/door" } else { "aether:silver_dungeon/wall" };
        for y in (0..SIZE).rev() {
            for z in 0..SIZE {
                for x in 0..SIZE {
                    let room = self.rooms[x][y][z];
                    let [x, y, z] = [x as i32, y as i32, z as i32];
                    let at = offset(start, [(step_z * x + step_x * z) * ROOM_STEP, y * FLOOR_STEP, (step_z * z - step_x * x) * ROOM_STEP]);
                    let floor_at = offset(at, [step_x + step_z, -1, step_z - step_x]);
                    pieces.push(piece(PieceKind::SilverFloorPiece, "aether:silver_dungeon/floor", floor_at, rotation, def.floors));
                    pieces.push(piece(PieceKind::SilverTemplePiece, wall(room & NORTH_DOOR != 0), offset(at, [step_z, 0, -step_x]), rotation, def.rooms));
                    pieces.push(piece(PieceKind::SilverTemplePiece, wall(room & WEST_DOOR != 0), direction.relative(at), sideways, def.rooms));
                    let mut room_piece = |name: &str, inset: i32| pieces.push(piece(PieceKind::SilverDungeonRoom, name, offset(at, [inset, 0, inset]), rotation, def.rooms));
                    if room & FINAL_STAIRS != 0 {
                        room_piece("aether:silver_dungeon/tall_staircase", 2);
                        let door_at = offset(at, [step_z * 3, 0, -step_x * 3]);
                        pieces.push(piece(PieceKind::SilverTemplePiece, "aether:silver_dungeon/boss_door", door_at, rotation, def.rooms));
                    } else if room & STAIRS != 0 {
                        room_piece("aether:silver_dungeon/staircase", 2);
                    } else if room & CHEST_ROOM != 0 {
                        room_piece("aether:silver_dungeon/chest_room", 3);
                    }
                }
            }
        }
    }
}

/// Stairs are not next to each other.
fn neighbor_blacklist(room: u32) -> u32 {
    let mut blacklist = FINAL_STAIRS | STAIRS_MIDDLE;
    if room & STAIRS_TOP != 0 {
        blacklist |= STAIRS;
    }
    if room & STAIRS != 0 {
        blacklist |= STAIRS_TOP;
    }
    blacklist
}
