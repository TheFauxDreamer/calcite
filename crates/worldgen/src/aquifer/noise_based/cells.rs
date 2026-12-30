use crate::aquifer::FluidStatus;
use crate::mth::{block_key_x, block_key_y, block_key_z};

use super::Y_SPACING;
use super::nearest::{CANDIDATES, Nearest, order_of};

const UNSEEN: u32 = u32::MAX;

pub struct Cell {
    pub sources: [usize; CANDIDATES],
    x: [i32; CANDIDATES],
    y: [i32; CANDIDATES],
    z: [i32; CANDIDATES],
    highest: i32,
    pub visits: u32,
    pub settled: bool,
    pub uniform: Option<FluidStatus>,
    pub air_from: i32,
}

impl Cell {
    pub fn new(sources: [usize; CANDIDATES], locations: [i64; CANDIDATES]) -> Cell {
        let y = locations.map(block_key_y);
        Cell {
            sources,
            x: locations.map(block_key_x),
            y,
            z: locations.map(block_key_z),
            highest: y.into_iter().fold(i32::MIN, i32::max),
            visits: 0,
            settled: false,
            uniform: None,
            air_from: i32::MAX,
        }
    }
}

pub struct Cells {
    seen: Vec<u32>,
    cells: Vec<Cell>,
    current: usize,
    x: i32,
    z: i32,
    lowest_y: i32,
    highest_y: i32,
    nearest: Nearest,
    ranked: bool,
}

impl Cells {
    pub fn new(count: usize) -> Cells {
        Cells {
            seen: vec![UNSEEN; count],
            cells: Vec::new(),
            current: 0,
            x: 0,
            z: 0,
            lowest_y: 1,
            highest_y: 0,
            nearest: Nearest::default(),
            ranked: false,
        }
    }

    #[inline(always)]
    pub fn is_in(&self, [x, y, z]: [i32; 3]) -> bool {
        x == self.x && z == self.z && y >= self.lowest_y && y <= self.highest_y
    }

    pub fn has(&self, anchor: usize) -> bool {
        self.seen[anchor] != UNSEEN
    }

    pub fn add(&mut self, anchor: usize, cell: Cell) {
        self.seen[anchor] = self.cells.len() as u32;
        self.cells.push(cell);
    }

    pub fn enter(&mut self, anchor: usize, [x, z]: [i32; 2], lowest_y: i32) {
        self.current = self.seen[anchor] as usize;
        self.x = x;
        self.z = z;
        self.lowest_y = lowest_y;
        self.highest_y = lowest_y.wrapping_add(Y_SPACING - 1);
        self.ranked = false;
    }

    #[inline(always)]
    pub fn cell(&self) -> &Cell {
        &self.cells[self.current]
    }

    pub fn cell_mut(&mut self) -> &mut Cell {
        &mut self.cells[self.current]
    }

    #[inline(always)]
    pub fn highest_y(&self) -> i32 {
        self.highest_y
    }

    #[inline(always)]
    pub fn lowest_y(&self) -> i32 {
        self.lowest_y
    }

    pub fn highest_above(&self, order: usize) -> i32 {
        let cell = self.cell();
        cell.highest - cell.y[order]
    }

    #[inline(always)]
    pub fn source_of(&self, key: u32) -> usize {
        self.cell().sources[order_of(key)]
    }

    #[inline(always)]
    pub fn nearest_two(&mut self, y: i32) -> [u32; 2] {
        if !self.ranked {
            self.rank();
        }
        self.nearest.two(y - self.lowest_y)
    }

    pub fn next_after(&self, key: u32, y: i32) -> u32 {
        self.nearest.after(key, y - self.lowest_y)
    }

    fn rank(&mut self) {
        let cell = &self.cells[self.current];
        let across = std::array::from_fn(|order| {
            let dx = cell.x[order].wrapping_sub(self.x);
            let dz = cell.z[order].wrapping_sub(self.z);
            dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz))
        });
        self.nearest.rank(across, cell.y.map(|center| center.wrapping_sub(self.lowest_y)));
        self.ranked = true;
    }
}
