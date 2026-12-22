use calcite_data::Direction;
use calcite_random::{LegacyRandom, RandomSource};

use crate::context::Context;
use crate::generate::Stub;
use crate::geometry::{BoundingBox, random_horizontal};
use crate::kind::PieceKind;
use crate::legacy::{LegacyData, Side, exit};
use crate::piece::{Piece, PieceData, find_collision, move_below_sea_level};
use crate::random::set_large_feature_seed;
use crate::tuning::{Stronghold as Tuning, StrongholdPiece, StrongholdWeight, legacy};

const START_OFFSET: i32 = 2;
const START_SIZE: [i32; 3] = [5, 11, 5];
const LOWEST_FILLER_Y: i32 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SmallDoor {
    Opening,
    WoodDoor,
    Grates,
    IronDoor,
}

pub enum Room {
    Straight { left: bool, right: bool },
    PrisonHall,
    LeftTurn,
    RightTurn,
    RoomCrossing { room: i32 },
    StraightStairsDown,
    StairsDown { source: bool },
    FiveCrossing { left_low: bool, left_high: bool, right_low: bool, right_high: bool },
    ChestCorridor { has_placed_chest: bool },
    /// `tuff_golem`: Friends & Foes' mixin has placed its golem here (kept in memory only, as its field is).
    Library { tall: bool, tuff_golem: bool },
    PortalRoom { has_placed_spawner: bool },
    FillerCorridor { steps: i32 },
}

pub struct StrongholdData {
    pub room: Room,
    pub entry_door: SmallDoor,
}

struct Weight {
    weight: StrongholdWeight,
    placed: i32,
}

impl Weight {
    fn can_place(&self, depth: i32) -> bool {
        let below_max = self.weight.max == 0 || self.placed < self.weight.max;
        below_max && self.weight.deeper_than.is_none_or(|deeper_than| depth > deeper_than)
    }
}

struct Builder<'r> {
    tuning: &'static Tuning,
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    weights: Vec<Weight>,
    imposed: Option<StrongholdPiece>,
    previous: Option<StrongholdPiece>,
    portal_room: Option<usize>,
    random: &'r mut LegacyRandom,
}

fn shape(piece: StrongholdPiece) -> ([i32; 3], [i32; 3], PieceKind) {
    match piece {
        StrongholdPiece::Straight => ([-1, -1, 0], [5, 5, 7], PieceKind::StrongholdStraight),
        StrongholdPiece::PrisonHall => ([-1, -1, 0], [9, 5, 11], PieceKind::StrongholdPrisonHall),
        StrongholdPiece::LeftTurn => ([-1, -1, 0], [5, 5, 5], PieceKind::StrongholdLeftTurn),
        StrongholdPiece::RightTurn => ([-1, -1, 0], [5, 5, 5], PieceKind::StrongholdRightTurn),
        StrongholdPiece::RoomCrossing => ([-4, -1, 0], [11, 7, 11], PieceKind::StrongholdRoomCrossing),
        StrongholdPiece::StraightStairsDown => ([-1, -7, 0], [5, 11, 8], PieceKind::StrongholdStraightStairsDown),
        StrongholdPiece::StairsDown => ([-1, -7, 0], [5, 11, 5], PieceKind::StrongholdStairsDown),
        StrongholdPiece::FiveCrossing => ([-4, -3, 0], [10, 9, 11], PieceKind::StrongholdFiveCrossing),
        StrongholdPiece::ChestCorridor => ([-1, -1, 0], [5, 5, 7], PieceKind::StrongholdChestCorridor),
        StrongholdPiece::Library => ([-4, -1, 0], [14, 11, 15], PieceKind::StrongholdLibrary),
        StrongholdPiece::PortalRoom => ([-4, -1, 0], [11, 8, 16], PieceKind::StrongholdPortalRoom),
    }
}

const LOW_LIBRARY_HEIGHT: i32 = 6;
const FILLER_OFFSET: [i32; 3] = [-1, -1, 0];
const FILLER_SIZE: [i32; 2] = [5, 5];
const FILLER_PROBE: i32 = 4;

fn random_door(random: &mut impl RandomSource) -> SmallDoor {
    match random.next_int_bounded(5) {
        2 => SmallDoor::WoodDoor,
        3 => SmallDoor::Grates,
        4 => SmallDoor::IronDoor,
        _ => SmallDoor::Opening,
    }
}

fn room(piece: &Piece) -> &Room {
    match &piece.data {
        PieceData::Legacy(LegacyData::Stronghold(data)) => &data.room,
        _ => panic!("a stronghold piece holds stronghold data"),
    }
}

impl Builder<'_> {
    fn fits(&self, bb: &BoundingBox) -> bool {
        bb.min_y > self.tuning.lowest_y && find_collision(&self.pieces, bb).is_none()
    }

    fn create(&mut self, piece: StrongholdPiece, foot: [i32; 3], direction: Direction, depth: i32) -> Option<Piece> {
        let (offset, size, kind) = shape(piece);
        let mut bb = BoundingBox::orient_box(foot, offset, size, direction);
        if !self.fits(&bb) {
            if piece != StrongholdPiece::Library {
                return None;
            }
            bb = BoundingBox::orient_box(foot, offset, [size[0], LOW_LIBRARY_HEIGHT, size[2]], direction);
            if !self.fits(&bb) {
                return None;
            }
        }
        let entry_door = if piece == StrongholdPiece::PortalRoom { SmallDoor::Opening } else { random_door(self.random) };
        let room = match piece {
            StrongholdPiece::Straight => {
                let left = self.random.next_int_bounded(2) == 0;
                let right = self.random.next_int_bounded(2) == 0;
                Room::Straight { left, right }
            }
            StrongholdPiece::PrisonHall => Room::PrisonHall,
            StrongholdPiece::LeftTurn => Room::LeftTurn,
            StrongholdPiece::RightTurn => Room::RightTurn,
            StrongholdPiece::RoomCrossing => Room::RoomCrossing { room: self.random.next_int_bounded(5) },
            StrongholdPiece::StraightStairsDown => Room::StraightStairsDown,
            StrongholdPiece::StairsDown => Room::StairsDown { source: false },
            StrongholdPiece::FiveCrossing => {
                let left_low = self.random.next_boolean();
                let left_high = self.random.next_boolean();
                let right_low = self.random.next_boolean();
                let right_high = self.random.next_int_bounded(3) > 0;
                Room::FiveCrossing { left_low, left_high, right_low, right_high }
            }
            StrongholdPiece::ChestCorridor => Room::ChestCorridor { has_placed_chest: false },
            StrongholdPiece::Library => Room::Library { tall: bb.y_span() > LOW_LIBRARY_HEIGHT, tuff_golem: false },
            StrongholdPiece::PortalRoom => Room::PortalRoom { has_placed_spawner: false },
        };
        let data = StrongholdData { room, entry_door };
        Some(Piece::oriented(kind, depth, bb, direction, LegacyData::Stronghold(data)))
    }

    fn filler(&self, foot: [i32; 3], direction: Direction, depth: i32) -> Option<Piece> {
        let [width, height] = FILLER_SIZE;
        let probe = BoundingBox::orient_box(foot, FILLER_OFFSET, [width, height, FILLER_PROBE], direction);
        let collision = find_collision(&self.pieces, &probe)?.bb;
        if collision.min_y != probe.min_y {
            return None;
        }
        for length in (1..=2).rev() {
            let shorter = BoundingBox::orient_box(foot, FILLER_OFFSET, [width, height, length], direction);
            if !collision.intersects(&shorter) {
                let bb = BoundingBox::orient_box(foot, FILLER_OFFSET, [width, height, length + 1], direction);
                if bb.min_y <= LOWEST_FILLER_Y {
                    return None;
                }
                let steps = if direction.axis() == 2 { bb.z_span() } else { bb.x_span() };
                let data = StrongholdData { room: Room::FillerCorridor { steps }, entry_door: SmallDoor::Opening };
                return Some(Piece::oriented(PieceKind::StrongholdFillerCorridor, depth, bb, direction, LegacyData::Stronghold(data)));
            }
        }
        None
    }

    fn piece_from_small_door(&mut self, foot: [i32; 3], direction: Direction, depth: i32) -> Option<Piece> {
        let any = self.weights.iter().any(|weight| weight.weight.max > 0 && weight.placed < weight.weight.max);
        if !any {
            return None;
        }
        let total: i32 = self.weights.iter().map(|weight| weight.weight.weight).sum();
        if let Some(imposed) = self.imposed.take()
            && let Some(piece) = self.create(imposed, foot, direction, depth)
        {
            return Some(piece);
        }
        for _ in 0..self.tuning.attempts {
            let mut selection = self.random.next_int_bounded(total);
            for index in 0..self.weights.len() {
                let weight = &self.weights[index];
                selection -= weight.weight.weight;
                if selection < 0 {
                    let candidate = weight.weight.piece;
                    if !weight.can_place(depth) || self.previous == Some(candidate) {
                        break;
                    }
                    if let Some(piece) = self.create(candidate, foot, direction, depth) {
                        self.weights[index].placed += 1;
                        self.previous = Some(candidate);
                        let weight = &self.weights[index];
                        if !(weight.weight.max == 0 || weight.placed < weight.weight.max) {
                            self.weights.remove(index);
                        }
                        return Some(piece);
                    }
                }
            }
        }
        self.filler(foot, direction, depth)
    }

    fn generate_and_add(&mut self, foot: [i32; 3], direction: Direction, depth: i32) {
        if depth > self.tuning.max_depth {
            return;
        }
        let start = self.pieces[0].bb;
        let max = self.tuning.max_distance;
        if (foot[0] - start.min_x).abs() > max || (foot[2] - start.min_z).abs() > max {
            return;
        }
        if let Some(piece) = self.piece_from_small_door(foot, direction, depth + 1) {
            self.pieces.push(piece);
            self.pending.push(self.pieces.len() - 1);
        }
    }

    fn child(&mut self, index: usize, side: Side, a: i32, b: i32) {
        let piece = &self.pieces[index];
        let (bb, depth) = (piece.bb, piece.gen_depth);
        if let Some((foot, direction)) = piece.orientation.and_then(|orientation| exit(&bb, orientation, side, a, b)) {
            self.generate_and_add(foot, direction, depth);
        }
    }

    fn add_children(&mut self, index: usize) {
        let orientation = self.pieces[index].orientation;
        let north_or_east = matches!(orientation, Some(Direction::North | Direction::East));
        match *room(&self.pieces[index]) {
            Room::Straight { left, right } => {
                self.child(index, Side::Forward, 1, 1);
                if left {
                    self.child(index, Side::Left, 1, 2);
                }
                if right {
                    self.child(index, Side::Right, 1, 2);
                }
            }
            Room::PrisonHall | Room::StraightStairsDown | Room::ChestCorridor { .. } => self.child(index, Side::Forward, 1, 1),
            Room::LeftTurn => self.child(index, if north_or_east { Side::Left } else { Side::Right }, 1, 1),
            Room::RightTurn => self.child(index, if north_or_east { Side::Right } else { Side::Left }, 1, 1),
            Room::RoomCrossing { .. } => {
                self.child(index, Side::Forward, 4, 1);
                self.child(index, Side::Left, 1, 4);
                self.child(index, Side::Right, 1, 4);
            }
            Room::StairsDown { source } => {
                if source {
                    self.imposed = Some(StrongholdPiece::FiveCrossing);
                }
                self.child(index, Side::Forward, 1, 1);
            }
            Room::FiveCrossing { left_low, left_high, right_low, right_high } => {
                let (low, high) = if matches!(orientation, Some(Direction::West | Direction::North)) { (5, 3) } else { (3, 5) };
                self.child(index, Side::Forward, 5, 1);
                if left_low {
                    self.child(index, Side::Left, low, 1);
                }
                if left_high {
                    self.child(index, Side::Left, high, 7);
                }
                if right_low {
                    self.child(index, Side::Right, low, 1);
                }
                if right_high {
                    self.child(index, Side::Right, high, 7);
                }
            }
            Room::PortalRoom { .. } => self.portal_room = Some(index),
            Room::Library { .. } | Room::FillerCorridor { .. } => {}
        }
    }
}

fn layout(ctx: &mut Context, tuning: &'static Tuning) -> (Vec<Piece>, bool) {
    let direction = random_horizontal(&mut ctx.random);
    let foot = [ctx.block_x(START_OFFSET), tuning.start_y, ctx.block_z(START_OFFSET)];
    let bb = BoundingBox::piece_box(foot, direction, START_SIZE);
    let data = StrongholdData { room: Room::StairsDown { source: true }, entry_door: SmallDoor::Opening };
    let start = Piece::oriented(PieceKind::StrongholdStart, 0, bb, direction, LegacyData::Stronghold(data));
    let mut builder = Builder {
        tuning,
        pieces: vec![start],
        pending: Vec::new(),
        weights: tuning.pieces.iter().map(|&weight| Weight { weight, placed: 0 }).collect(),
        imposed: None,
        previous: None,
        portal_room: None,
        random: &mut ctx.random,
    };
    builder.add_children(0);
    while !builder.pending.is_empty() {
        let pick = builder.random.next_int_bounded(builder.pending.len() as i32) as usize;
        let index = builder.pending.remove(pick);
        builder.add_children(index);
    }
    let found_portal = builder.portal_room.is_some();
    let mut pieces = builder.pieces;
    let sea_level = ctx.dimension.sea_level();
    let min_y = ctx.dimension.generator_min_y();
    move_below_sea_level(&mut pieces, sea_level, min_y, &mut ctx.random, tuning.below_sea_level);
    (pieces, found_portal)
}

pub fn stronghold<'g>(ctx: &mut Context) -> Option<Stub<'g>> {
    let position = [ctx.min_block_x(), 0, ctx.min_block_z()];
    Some(Stub::new(position, |ctx| {
        let tuning = &legacy().stronghold;
        let mut tries = 0i64;
        loop {
            let (seed, chunk) = (ctx.seed, ctx.chunk);
            set_large_feature_seed(&mut ctx.random, seed.wrapping_add(tries), chunk);
            tries += 1;
            let (pieces, found_portal) = layout(ctx, tuning);
            if !pieces.is_empty() && found_portal {
                return pieces;
            }
        }
    }))
}
