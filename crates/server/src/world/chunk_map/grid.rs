use std::cell::Cell;

use super::ChunkPos;
use crate::world::pos_hash::PosMap;

const SIDE_BITS: i32 = 5;
const SIDE: i32 = 1 << SIDE_BITS;
const CELLS: usize = 1 << (2 * SIDE_BITS);
const NO_PAGE: u32 = u32::MAX;

struct Page {
    cells: [u8; CELLS],
    used: u32,
}

pub struct Grid {
    empty: u8,
    index: PosMap<ChunkPos, u32>,
    pages: Vec<Page>,
    free: Vec<u32>,
    last: Cell<(ChunkPos, u32)>,
}

impl Grid {
    pub fn new(empty: u8) -> Grid {
        Grid { empty, index: PosMap::default(), pages: Vec::new(), free: Vec::new(), last: Cell::new(((0, 0), NO_PAGE)) }
    }

    #[inline]
    pub fn get(&self, pos: ChunkPos) -> u8 {
        match self.find(page_of(pos)) {
            NO_PAGE => self.empty,
            page => self.pages[page as usize].cells[cell_of(pos)],
        }
    }

    pub fn put(&mut self, pos: ChunkPos, value: u8) -> u8 {
        let key = page_of(pos);
        let found = match self.find(key) {
            NO_PAGE if value == self.empty => return self.empty,
            NO_PAGE => self.open(key),
            page => page,
        };
        let page = &mut self.pages[found as usize];
        let old = std::mem::replace(&mut page.cells[cell_of(pos)], value);
        page.used = page.used + u32::from(value != self.empty) - u32::from(old != self.empty);
        if page.used == 0 {
            self.index.remove(&key);
            self.free.push(found);
            self.last.set((key, NO_PAGE));
        }
        old
    }

    #[inline]
    fn find(&self, key: ChunkPos) -> u32 {
        let (last, page) = self.last.get();
        if last == key {
            return page;
        }
        let page = self.index.get(&key).copied().unwrap_or(NO_PAGE);
        self.last.set((key, page));
        page
    }

    fn open(&mut self, key: ChunkPos) -> u32 {
        let page = self.free.pop().unwrap_or_else(|| {
            self.pages.push(Page { cells: [self.empty; CELLS], used: 0 });
            (self.pages.len() - 1) as u32
        });
        self.index.insert(key, page);
        self.last.set((key, page));
        page
    }
}

fn page_of((x, z): ChunkPos) -> ChunkPos {
    (x >> SIDE_BITS, z >> SIDE_BITS)
}

fn cell_of((x, z): ChunkPos) -> usize {
    ((x & (SIDE - 1)) << SIDE_BITS | (z & (SIDE - 1))) as usize
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use calcite_random::{LegacyRandom, RandomSource};

    use super::Grid;

    const EMPTY: u8 = 9;

    #[test]
    fn a_grid_answers_like_a_map() {
        let mut random = LegacyRandom::new(5);
        let mut grid = Grid::new(EMPTY);
        let mut map: BTreeMap<(i32, i32), u8> = BTreeMap::new();
        for _ in 0..20_000 {
            let pos = (random.next_int_bounded(90) - 45, random.next_int_bounded(4) * 40 - 80);
            let value = if random.next_int_bounded(3) == 0 { random.next_int_bounded(9) as u8 } else { EMPTY };
            let old = if value == EMPTY { map.remove(&pos) } else { map.insert(pos, value) };
            assert_eq!(grid.put(pos, value), old.unwrap_or(EMPTY));
            let asked = (random.next_int_bounded(90) - 45, random.next_int_bounded(4) * 40 - 80);
            assert_eq!(grid.get(asked), map.get(&asked).copied().unwrap_or(EMPTY));
        }
        map.keys().for_each(|&pos| {
            grid.put(pos, EMPTY);
        });
        assert!(grid.index.is_empty());
        assert_eq!(grid.free.len(), grid.pages.len());
    }
}
