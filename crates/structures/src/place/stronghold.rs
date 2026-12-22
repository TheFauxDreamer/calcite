use calcite_worldgen::template::TemplateLevel;
use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use crate::legacy::LegacyData;
use crate::legacy::stronghold::{Room, SmallDoor};
use crate::piece::{Piece, PieceData};
use crate::place::Placing;
use crate::place::builder::{BlockSelector, Builder};
use crate::place::frame::Frame;
use calcite_worldgen::template::states::with;
use crate::place::stronghold_rooms::{five_crossing, library, portal_room, room_crossing};
use calcite_worldgen::state;

const CRACKED_CHANCE: f32 = 0.2;
const MOSSY_CHANCE: f32 = 0.5;
const INFESTED_CHANCE: f32 = 0.55;
const CORRIDOR_TORCH_CHANCE: f32 = 0.1;

pub struct SmoothStone;

impl BlockSelector for SmoothStone {
    fn next(&mut self, random: &mut impl RandomSource, _: i32, _: i32, _: i32, edge: bool) -> BlockState {
        if !edge {
            return state!("minecraft:cave_air");
        }
        let selection = random.next_float();
        if selection < CRACKED_CHANCE {
            state!("minecraft:cracked_stone_bricks")
        } else if selection < MOSSY_CHANCE {
            state!("minecraft:mossy_stone_bricks")
        } else if selection < INFESTED_CHANCE {
            state!("minecraft:infested_stone_bricks")
        } else {
            state!("minecraft:stone_bricks")
        }
    }
}

pub fn walls<L: TemplateLevel>(b: &mut Builder<L>, from: [i32; 3], to: [i32; 3], skip_air: bool) {
    b.select(from, to, skip_air, &mut SmoothStone);
}

pub fn cave_air<L: TemplateLevel>(b: &mut Builder<L>, from: [i32; 3], to: [i32; 3]) {
    b.fill_with(from, to, state!("minecraft:cave_air"));
}

pub fn small_door<L: TemplateLevel>(b: &mut Builder<L>, door: SmallDoor, [x, y, z]: [i32; 3]) {
    let bricks = state!("minecraft:stone_bricks");
    let frame = |b: &mut Builder<L>| {
        for [dx, dy] in [[0, 0], [0, 1], [0, 2], [1, 2], [2, 2], [2, 1], [2, 0]] {
            b.place(bricks, x + dx, y + dy, z);
        }
    };
    match door {
        SmallDoor::Opening => cave_air(b, [x, y, z], [x + 2, y + 2, z]),
        SmallDoor::WoodDoor => {
            frame(b);
            b.place(state!("minecraft:oak_door"), x + 1, y, z);
            b.place(state!("minecraft:oak_door[half=upper]"), x + 1, y + 1, z);
        }
        SmallDoor::Grates => {
            b.place(state!("minecraft:cave_air"), x + 1, y, z);
            b.place(state!("minecraft:cave_air"), x + 1, y + 1, z);
            let west = state!("minecraft:iron_bars[west=true]");
            let both = state!("minecraft:iron_bars[east=true,west=true]");
            let east = state!("minecraft:iron_bars[east=true]");
            b.place(west, x, y, z);
            b.place(west, x, y + 1, z);
            b.place(both, x, y + 2, z);
            b.place(both, x + 1, y + 2, z);
            b.place(both, x + 2, y + 2, z);
            b.place(east, x + 2, y + 1, z);
            b.place(east, x + 2, y, z);
        }
        SmallDoor::IronDoor => {
            frame(b);
            b.place(state!("minecraft:iron_door"), x + 1, y, z);
            b.place(state!("minecraft:iron_door[half=upper]"), x + 1, y + 1, z);
            b.place(state!("minecraft:stone_button[facing=north]"), x + 2, y + 1, z + 1);
            b.place(state!("minecraft:stone_button[facing=south]"), x + 2, y + 1, z - 1);
        }
    }
}

pub fn post_process<L: TemplateLevel>(piece: &mut Piece, placing: &mut Placing<L>) {
    let frame = Frame::new(piece.bb, piece.orientation);
    let PieceData::Legacy(LegacyData::Stronghold(data)) = &mut piece.data else {
        panic!("{} is not a stronghold piece", piece.kind.id());
    };
    let mut b = Builder::new(&mut *placing.level, &mut *placing.random, placing.chunk_bb, frame);
    let door = data.entry_door;
    let mut golem = None;
    match &mut data.room {
        Room::Straight { left, right } => straight(&mut b, door, *left, *right),
        Room::PrisonHall => prison_hall(&mut b, door),
        Room::LeftTurn => turn(&mut b, door, frame.orientation, true),
        Room::RightTurn => turn(&mut b, door, frame.orientation, false),
        Room::RoomCrossing { room } => room_crossing(&mut b, door, *room),
        Room::StraightStairsDown => straight_stairs_down(&mut b, door),
        Room::StairsDown { .. } => stairs_down(&mut b, door),
        Room::FiveCrossing { left_low, left_high, right_low, right_high } => {
            five_crossing(&mut b, door, [*left_low, *left_high, *right_low, *right_high]);
        }
        Room::ChestCorridor { has_placed_chest } => chest_corridor(&mut b, door, has_placed_chest),
        Room::Library { tall, tuff_golem } => {
            library(&mut b, door, *tall);
            golem = library_tuff_golem(&mut b, tuff_golem);
        }
        Room::PortalRoom { has_placed_spawner } => portal_room(&mut b, has_placed_spawner),
        Room::FillerCorridor { steps } => filler_corridor(&mut b, *steps),
    }
    drop(b);
    if let Some(golem) = golem {
        placing.entities.extend(placing.level.join(golem));
    }
}

/// The random Friends & Foes' library golem draws its book from, whatever the structure's random is.
pub trait LibraryRandom {
    fn next_int_bounded(&mut self, bound: i32) -> i32;

    fn next_float(&mut self) -> f32;
}

impl<R: RandomSource> LibraryRandom for R {
    fn next_int_bounded(&mut self, bound: i32) -> i32 {
        RandomSource::next_int_bounded(self, bound)
    }

    fn next_float(&mut self) -> f32 {
        RandomSource::next_float(self)
    }
}

/// Friends & Foes' `StrongholdGeneratorMixin`, which the server sets when the mod is present and its config generates
/// the golem: how to draw the golem's book (an item tag) from the structure's random.
pub static LIBRARY_TUFF_GOLEM_BOOK: std::sync::OnceLock<fn(&mut dyn LibraryRandom) -> calcite_nbt::Tag> = std::sync::OnceLock::new();
const TUFF_GOLEM: &str = "friendsandfoes:tuff_golem";
/// `!(random.nextFloat() > 0.75F)`.
const TUFF_GOLEM_CHANCE: f32 = 0.75;
/// Where in the library it may stand: x 5, along z 4 to 10.
const TUFF_GOLEM_X: i32 = 5;
const TUFF_GOLEM_ZS: [i32; 4] = [4, 6, 8, 10];

/// After the library's own blocks, a library without its golem yet gets one three times in four, wherever this chunk
/// is: asleep at a random spot facing a random quarter, holding a book enchanted at level 30.
fn library_tuff_golem<L: TemplateLevel>(b: &mut Builder<L>, placed: &mut bool) -> Option<calcite_worldgen::template::SpawnedEntity> {
    let book = *LIBRARY_TUFF_GOLEM_BOOK.get()?;
    if *placed || RandomSource::next_float(&mut *b.random) > TUFF_GOLEM_CHANCE {
        return None;
    }
    let spot = b.random.next_int_between_inclusive(0, TUFF_GOLEM_ZS.len() as i32 - 1);
    let [x, y, z] = b.pos(TUFF_GOLEM_X, 1, TUFF_GOLEM_ZS[spot as usize]);
    let position = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
    let yaw = 90.0 * b.random.next_int_between_inclusive(0, 3) as f32;
    let book = book(&mut *b.random);
    let mut golem = calcite_worldgen::template::SpawnedEntity::new(TUFF_GOLEM, position, None);
    let tag = &mut golem.tag;
    tag.insert("Rotation".to_owned(), calcite_nbt::Tag::List(vec![calcite_nbt::Tag::Float(yaw), calcite_nbt::Tag::Float(0.0)]));
    let mut equipment = calcite_nbt::Compound::new();
    equipment.insert("mainhand".to_owned(), book);
    tag.insert("equipment".to_owned(), calcite_nbt::Tag::Compound(equipment));
    tag.insert("PrevPose".to_owned(), calcite_nbt::Tag::String("STANDING_WITH_ITEM".to_owned()));
    tag.insert("Pose".to_owned(), calcite_nbt::Tag::String("SLEEPING_WITH_ITEM".to_owned()));
    for (key, value) in [("x", position[0]), ("y", position[1]), ("z", position[2])] {
        tag.insert(key.to_owned(), calcite_nbt::Tag::Double(value));
    }
    tag.insert("yaw".to_owned(), calcite_nbt::Tag::Float(yaw));
    *placed = true;
    Some(golem)
}

fn chest_corridor<L: TemplateLevel>(b: &mut Builder<L>, door: SmallDoor, has_placed_chest: &mut bool) {
    walls(b, [0, 0, 0], [4, 4, 6], true);
    small_door(b, door, [1, 1, 0]);
    small_door(b, SmallDoor::Opening, [1, 1, 6]);
    b.fill_with([3, 1, 2], [3, 1, 4], state!("minecraft:stone_bricks"));
    let slab = state!("minecraft:stone_brick_slab");
    b.place(slab, 3, 1, 1);
    b.place(slab, 3, 1, 5);
    b.place(slab, 3, 2, 2);
    b.place(slab, 3, 2, 4);
    for z in 2..=4 {
        b.place(slab, 2, 1, z);
    }
    if !*has_placed_chest && b.chunk.is_inside(b.pos(3, 2, 3)) {
        *has_placed_chest = true;
        let loot = &crate::place::tuning::placement().loot.stronghold_corridor;
        b.chest(3, 2, 3, loot);
    }
}

fn filler_corridor<L: TemplateLevel>(b: &mut Builder<L>, steps: i32) {
    let bricks = state!("minecraft:stone_bricks");
    let air = state!("minecraft:cave_air");
    for i in 0..steps {
        for x in 0..=4 {
            b.place(bricks, x, 0, i);
        }
        for y in 1..=3 {
            b.place(bricks, 0, y, i);
            b.place(air, 1, y, i);
            b.place(air, 2, y, i);
            b.place(air, 3, y, i);
            b.place(bricks, 4, y, i);
        }
        for x in 0..=4 {
            b.place(bricks, x, 4, i);
        }
    }
}

fn turn<L: TemplateLevel>(b: &mut Builder<L>, door: SmallDoor, orientation: Option<Direction>, left: bool) {
    walls(b, [0, 0, 0], [4, 4, 4], true);
    small_door(b, door, [1, 1, 0]);
    let north_or_east = matches!(orientation, Some(Direction::North | Direction::East));
    let x = if north_or_east == left { 0 } else { 4 };
    cave_air(b, [x, 1, 1], [x, 3, 3]);
}

fn prison_hall<L: TemplateLevel>(b: &mut Builder<L>, door: SmallDoor) {
    walls(b, [0, 0, 0], [8, 4, 10], true);
    small_door(b, door, [1, 1, 0]);
    cave_air(b, [1, 1, 10], [3, 3, 10]);
    for z in [1, 3, 7, 9] {
        walls(b, [4, 1, z], [4, 3, z], false);
    }
    let north_south = state!("minecraft:iron_bars[north=true,south=true]");
    let with_east = state!("minecraft:iron_bars[north=true,south=true,east=true]");
    let west_east = state!("minecraft:iron_bars[west=true,east=true]");
    for y in 1..=3 {
        b.place(north_south, 4, y, 4);
        b.place(with_east, 4, y, 5);
        b.place(north_south, 4, y, 6);
        b.place(west_east, 5, y, 5);
        b.place(west_east, 6, y, 5);
        b.place(west_east, 7, y, 5);
    }
    b.place(north_south, 4, 3, 2);
    b.place(north_south, 4, 3, 8);
    let bottom = state!("minecraft:iron_door[facing=west]");
    let top = state!("minecraft:iron_door[facing=west,half=upper]");
    b.place(bottom, 4, 1, 2);
    b.place(top, 4, 2, 2);
    b.place(bottom, 4, 1, 8);
    b.place(top, 4, 2, 8);
}

fn stairs_down<L: TemplateLevel>(b: &mut Builder<L>, door: SmallDoor) {
    walls(b, [0, 0, 0], [4, 10, 4], true);
    small_door(b, door, [1, 7, 0]);
    small_door(b, SmallDoor::Opening, [1, 1, 4]);
    let bricks = state!("minecraft:stone_bricks");
    let slab = state!("minecraft:smooth_stone_slab");
    for (state, [x, y, z]) in [
        (bricks, [2, 6, 1]),
        (bricks, [1, 5, 1]),
        (slab, [1, 6, 1]),
        (bricks, [1, 5, 2]),
        (bricks, [1, 4, 3]),
        (slab, [1, 5, 3]),
        (bricks, [2, 4, 3]),
        (bricks, [3, 3, 3]),
        (slab, [3, 4, 3]),
        (bricks, [3, 3, 2]),
        (bricks, [3, 2, 1]),
        (slab, [3, 3, 1]),
        (bricks, [2, 2, 1]),
        (bricks, [1, 1, 1]),
        (slab, [1, 2, 1]),
        (bricks, [1, 1, 2]),
        (slab, [1, 1, 3]),
    ] {
        b.place(state, x, y, z);
    }
}

fn straight<L: TemplateLevel>(b: &mut Builder<L>, door: SmallDoor, left: bool, right: bool) {
    walls(b, [0, 0, 0], [4, 4, 6], true);
    small_door(b, door, [1, 1, 0]);
    small_door(b, SmallDoor::Opening, [1, 1, 6]);
    let east = state!("minecraft:wall_torch[facing=east]");
    let west = state!("minecraft:wall_torch[facing=west]");
    b.maybe_place(CORRIDOR_TORCH_CHANCE, east, 1, 2, 1);
    b.maybe_place(CORRIDOR_TORCH_CHANCE, west, 3, 2, 1);
    b.maybe_place(CORRIDOR_TORCH_CHANCE, east, 1, 2, 5);
    b.maybe_place(CORRIDOR_TORCH_CHANCE, west, 3, 2, 5);
    if left {
        cave_air(b, [0, 1, 2], [0, 3, 4]);
    }
    if right {
        cave_air(b, [4, 1, 2], [4, 3, 4]);
    }
}

fn straight_stairs_down<L: TemplateLevel>(b: &mut Builder<L>, door: SmallDoor) {
    walls(b, [0, 0, 0], [4, 10, 7], true);
    small_door(b, door, [1, 7, 0]);
    small_door(b, SmallDoor::Opening, [1, 1, 7]);
    let stairs = with(state!("minecraft:cobblestone_stairs"), "facing", "south");
    let bricks = state!("minecraft:stone_bricks");
    for i in 0..6 {
        for x in 1..=3 {
            b.place(stairs, x, 6 - i, 1 + i);
        }
        if i < 5 {
            for x in 1..=3 {
                b.place(bricks, x, 5 - i, 1 + i);
            }
        }
    }
}
