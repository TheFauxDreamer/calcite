//! `CaveSurfaceCoatFeature`: the moss and the jadestone that cave biomes cover their caves with, chunk by chunk.

use calcite_data::BlockState;

use super::super::fill::set;
use super::super::surface::Cave;
use crate::feature::defs::BlockSet;
use crate::feature::level::{FeatureLevel, LevelReader};

const WIDTH: i32 = 16;
/// The columns that are looked at, one more than the chunk to each side.
const SPAN: i32 = WIDTH + 2;
const SIDES: [[i32; 3]; 6] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];

pub struct CoatDef {
    pub replaceable: BlockSet,
    pub protected: BlockSet,
    pub min_y: i32,
    pub max_y: i32,
    pub shell_depth: i32,
}

impl CoatDef {
    fn covers(&self, state: BlockState) -> bool {
        self.replaceable.contains(state) && !self.protected.contains(state)
    }

    /// Whether the block is passed over, as air is.
    fn is_decoration<L: LevelReader>(&self, level: &L, position: [i32; 3], state: BlockState) -> bool {
        !self.covers(state) && level.fluid(position).is_empty() && !level.collision_shape_full_block(state, position)
    }

    fn paints_with(&self, cave: Cave) -> bool {
        self.shell_depth > 0 && cave.has_walls() || cave.floor.is_some() || cave.ceiling.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    Solid,
    Rock,
    CaveAir,
    /// Air with nothing over it or nothing under it.
    OpenAir,
}

/// The chunk and the columns around it, with positions counted from the chunk's lowest corner.
struct Cells {
    cells: Vec<Cell>,
    corner: [i32; 3],
    height: i32,
}

impl Cells {
    fn index(&self, [x, y, z]: [i32; 3]) -> usize {
        (((x + 1) * SPAN + z + 1) * self.height + y) as usize
    }

    fn position(&self, at: [i32; 3]) -> [i32; 3] {
        std::array::from_fn(|axis| self.corner[axis] + at[axis])
    }

    fn at(&self, [x, y, z]: [i32; 3]) -> Option<Cell> {
        let inside = (-1..=WIDTH).contains(&x) && (-1..=WIDTH).contains(&z) && (0..self.height).contains(&y);
        inside.then(|| self.cells[self.index([x, y, z])])
    }

    fn touches(&self, at: [i32; 3], cell: Cell) -> bool {
        SIDES.iter().any(|&side| self.at(beside(at, side)) == Some(cell))
    }

    fn read_column<L: LevelReader>(&mut self, level: &L, def: &CoatDef, [x, z]: [i32; 2], paintable: bool) {
        // Where the air under this block starts, if it has a floor.
        let mut run: Option<i32> = None;
        let mut in_air = false;
        for y in 0..self.height {
            let position = self.position([x, y, z]);
            let state = level.block(position);
            let index = self.index([x, y, z]);
            if state.is_air() || def.is_decoration(level, position, state) {
                self.cells[index] = Cell::OpenAir;
                if !in_air {
                    in_air = true;
                    run = (y != 0).then_some(y);
                }
                continue;
            }
            self.cells[index] = if paintable && def.covers(state) { Cell::Rock } else { Cell::Solid };
            for y in run.map_or(0..0, |start| start..y) {
                let index = self.index([x, y, z]);
                self.cells[index] = Cell::CaveAir;
            }
            in_air = false;
            run = None;
        }
    }
}

fn beside(at: [i32; 3], side: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|axis| at[axis] + side[axis])
}

fn in_chunk([x, _, z]: [i32; 3]) -> bool {
    (0..WIDTH).contains(&x) && (0..WIDTH).contains(&z)
}

pub fn coat<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], def: &CoatDef) -> bool {
    let height = def.max_y - def.min_y + 1;
    if height <= 2 {
        return false;
    }
    let corner = [origin[0] & -16, def.min_y, origin[2] & -16];
    let columns = || (-1..=WIDTH).flat_map(|x| (-1..=WIDTH).map(move |z| [x, z]));
    let caves: Vec<Option<Cave>> = columns().map(|[x, z]| Cave::of(level.biome([corner[0] + x, origin[1], corner[2] + z]))).collect();
    let cave_at = |[x, _, z]: [i32; 3]| caves[((x + 1) * SPAN + z + 1) as usize];
    let paintable = |x: i32, z: i32| cave_at([x, 0, z]).is_some_and(|cave| def.paints_with(cave));
    if !columns().any(|[x, z]| in_chunk([x, 0, z]) && paintable(x, z)) {
        return false;
    }
    let mut cells = Cells { cells: vec![Cell::Solid; (SPAN * SPAN * height) as usize], corner, height };
    for [x, z] in columns() {
        cells.read_column(level, def, [x, z], paintable(x, z));
    }
    let edges = Edges::of(&cells);
    if edges.all.is_empty() {
        return false;
    }
    let Edges { mut seen, all: mut current, floors, ceilings } = edges;
    for depth in 1..=def.shell_depth {
        let mut next = Vec::new();
        for at in current {
            if !cells.touches(at, Cell::OpenAir)
                && let Some(wall) = cave_at(at).and_then(|cave| cave.wall(cells.position(at)))
            {
                set(level, random, cells.position(at), wall);
            }
            if depth == def.shell_depth {
                continue;
            }
            for side in SIDES {
                let at = beside(at, side);
                if in_chunk(at) && cells.at(at) == Some(Cell::Rock) && !std::mem::replace(&mut seen[cells.index(at)], true) {
                    next.push(at);
                }
            }
        }
        current = next;
    }
    for at in floors {
        if let Some(floor) = cave_at(at).and_then(|cave| cave.floor) {
            set(level, random, cells.position(at), floor);
        }
    }
    for at in ceilings {
        if let Some(ceiling) = cave_at(at).and_then(|cave| cave.ceiling) {
            set(level, random, cells.position(at), ceiling);
        }
    }
    true
}

/// The chunk's rock that a cave touches.
struct Edges {
    seen: Vec<bool>,
    all: Vec<[i32; 3]>,
    floors: Vec<[i32; 3]>,
    ceilings: Vec<[i32; 3]>,
}

impl Edges {
    fn of(cells: &Cells) -> Edges {
        let mut edges = Edges { seen: vec![false; cells.cells.len()], all: Vec::new(), floors: Vec::new(), ceilings: Vec::new() };
        for x in 0..WIDTH {
            for z in 0..WIDTH {
                for y in 0..cells.height {
                    let at = [x, y, z];
                    if cells.at(at) != Some(Cell::Rock) || cells.touches(at, Cell::OpenAir) || !cells.touches(at, Cell::CaveAir) {
                        continue;
                    }
                    edges.seen[cells.index(at)] = true;
                    edges.all.push(at);
                    if cells.at([x, y + 1, z]) == Some(Cell::CaveAir) {
                        edges.floors.push(at);
                    }
                    if cells.at([x, y - 1, z]) == Some(Cell::CaveAir) {
                        edges.ceilings.push(at);
                    }
                }
            }
        }
        edges
    }
}
