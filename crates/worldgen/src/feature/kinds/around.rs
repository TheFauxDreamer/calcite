use calcite_data::{BlockState, Direction};
use calcite_physics::SupportType;

use crate::feature::faces::bit;
use crate::feature::level::LevelReader;
use crate::feature::traits::collision_faces;

const SIDE: usize = 3;
const CELLS: usize = SIDE * SIDE * SIDE;
const UNREAD: Cell = Cell { state: BlockState::AIR, sturdy: 0, attached: 0, open: false };
const STEPS: [isize; 6] = [-3, 3, -9, 9, -1, 1];
const CORNERS: u32 = 1 | 1 << 2 | 1 << 6 | 1 << 8 | 1 << 18 | 1 << 20 | 1 << 24 | 1 << 26;

pub const CENTER: usize = CELLS / 2;

#[derive(Clone, Copy)]
pub struct Cell {
    pub state: BlockState,
    pub open: bool,
    sturdy: u8,
    attached: u8,
}

impl Cell {
    fn of<L: LevelReader + ?Sized>(level: &L, state: BlockState, position: [i32; 3], is_open: &impl Fn(BlockState) -> bool) -> Cell {
        let (sturdy, full) = solid_faces(level, state, position);
        Cell { state, sturdy, attached: sturdy | full, open: is_open(state) }
    }

    pub fn is_sturdy(self, face: Direction) -> bool {
        self.sturdy & bit(face) != 0
    }

    pub fn holds(self, face: Direction) -> bool {
        self.attached & bit(face) != 0
    }
}

pub struct Around {
    center: [i32; 3],
    read: u32,
    closed: u32,
    gathered: bool,
    cells: [Cell; CELLS],
}

impl Around {
    pub fn new(center: [i32; 3]) -> Around {
        Around { center, read: 0, closed: 0, gathered: false, cells: [UNREAD; CELLS] }
    }

    pub fn gathered<L: LevelReader + ?Sized>(level: &L, center: [i32; 3], is_open: impl Fn(BlockState) -> bool) -> Around {
        let mut around = Around::new(center);
        let Some(states) = level.blocks_around(center) else {
            return around;
        };
        let mut last = None::<Cell>;
        for (cell, state) in states.into_iter().enumerate().filter(|&(cell, _)| CORNERS & 1 << cell == 0) {
            let known = match last {
                Some(last) if last.state == state => last,
                _ => Cell::of(level, state, around.position(cell), &is_open),
            };
            around.cells[cell] = known;
            around.closed |= u32::from(!known.open) << cell;
            last = (!state.has_dynamic_shape()).then_some(known);
        }
        around.read = !CORNERS;
        around.gathered = true;
        around
    }

    #[inline(always)]
    pub fn beside(cell: usize, direction: Direction) -> usize {
        cell.wrapping_add_signed(STEPS[direction as usize])
    }

    #[inline(always)]
    pub fn all_closed(&self, cells: [usize; 3]) -> bool {
        cells.into_iter().all(|cell| self.closed & 1 << cell != 0)
    }

    pub fn position(&self, cell: usize) -> [i32; 3] {
        let [x, y, z] = self.center;
        [x + (cell % SIDE) as i32 - 1, y + (cell / SIDE % SIDE) as i32 - 1, z + (cell / (SIDE * SIDE)) as i32 - 1]
    }

    pub fn forget(&mut self, changed: usize) {
        if self.gathered {
            self.read &= !(1 << changed);
            self.closed &= !(1 << changed);
        } else {
            self.read = 0;
        }
    }

    pub fn cell<L: LevelReader + ?Sized>(&mut self, level: &L, cell: usize, is_open: impl Fn(BlockState) -> bool) -> Cell {
        if self.read & 1 << cell == 0 {
            let position = self.position(cell);
            self.cells[cell] = Cell::of(level, level.block(position), position, &is_open);
            self.read |= 1 << cell;
        }
        self.cells[cell]
    }
}

fn solid_faces<L: LevelReader + ?Sized>(level: &L, state: BlockState, position: [i32; 3]) -> (u8, u8) {
    if !state.has_dynamic_shape() {
        return (state.sturdy_faces(), collision_faces(state));
    }
    Direction::ALL.into_iter().fold((0, 0), |(sturdy, full), face| {
        (
            sturdy | u8::from(level.face_sturdy(state, position, face, SupportType::Full)) << face as u8,
            full | u8::from(level.collision_face_full(state, position, face)) << face as u8,
        )
    })
}
