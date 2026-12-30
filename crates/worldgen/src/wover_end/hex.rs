//! `HexBiomeMap` and `HexBiomeChunk`: biomes in hexagonal cells, their borders bent by noise. The arithmetic keeps
//! Java's mix of floats and doubles.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use calcite_random::{LegacyRandom, RandomSource};

use super::picker::{Pick, Picker};
use crate::noise::OpenSimplexNoise;

const SIDE: usize = 32;
const SIDE_SHIFT: u32 = 5;
const SIDE_MASK: i32 = 31;
const CELLS: usize = SIDE * SIDE;
/// The biomes a chunk starts from, and the side of the square each of them is dropped in.
const STARTS: i32 = 16;
const START_SIDE: i32 = 8;
const NEIGHBORS: [[i32; 6]; 2] = [[1, -1, 32, -32, 33, 31], [1, -1, 32, -32, -31, -33]];
const PART_CHANCE: i32 = 4;

const CELL_SCALE: f32 = 8.0;
const MOST_ITERATIONS: f64 = 5.0;
const BEND: f32 = 0.2;
const TURN: f64 = 0.4;
const HEXAGON_SCALE: f32 = 1.1555;
const FLAT_PART: f32 = 0.3333;
const EDGE_SAMPLES: usize = 8;
const MOST_CHUNKS: usize = 1024;

type Cells = [u16; CELLS];

pub struct HexMap {
    picker: Picker,
    noises: [OpenSimplexNoise; 2],
    iterations: i8,
    scale: f32,
    seed: i32,
    inner_radius: f32,
    coefficient: f32,
    sin: f32,
    cos: f32,
    circle: [[f32; 2]; EDGE_SAMPLES],
    chunks: RwLock<HashMap<[i32; 2], Arc<Cells>>>,
}

/// `MathHelper.getSeed(seed, x, y)`.
fn chunk_seed(seed: i32, x: i32, y: i32) -> i32 {
    let mixed = seed.wrapping_add(x.wrapping_mul(374_761_393)).wrapping_add(y.wrapping_mul(668_265_263));
    let mixed = (mixed ^ (mixed >> 13)).wrapping_mul(1_274_126_177);
    mixed ^ (mixed >> 16)
}

impl HexMap {
    pub fn new(seed: i64, size: i32, picker: Picker) -> HexMap {
        let scale = size as f32 / CELL_SCALE;
        let mut random = LegacyRandom::new(seed);
        let noises = [0; 2].map(|_: i32| OpenSimplexNoise::new(i64::from(random.next_int())));
        let root = 3.0f64.sqrt() as f32;
        HexMap {
            picker,
            noises,
            iterations: (f64::from(scale).ln() / 2.0f64.ln()).ceil().min(MOST_ITERATIONS) as i32 as i8,
            scale,
            seed: random.next_int(),
            inner_radius: root * 0.5,
            coefficient: 0.25 * root,
            sin: TURN.sin() as f32,
            cos: TURN.cos() as f32,
            circle: std::array::from_fn(|index| {
                let angle = f64::from(index as f32 / 4.0 * std::f32::consts::PI);
                [angle.sin() as f32, angle.cos() as f32]
            }),
            chunks: RwLock::new(HashMap::new()),
        }
    }

    pub fn at(&self, x: f64, z: f64) -> &Pick {
        let index = self.raw(x, z);
        let Some((edge, size)) = self.picker.edge_of(index) else {
            return self.picker.pick(index);
        };
        let size = size as f32;
        let bordered = self.circle.iter().any(|[dx, dz]| {
            let beside = self.raw(x + f64::from(size * dx), z + f64::from(size * dz));
            !self.picker.is_same(beside, index)
        });
        self.picker.pick(if bordered { edge } else { index })
    }

    fn raw(&self, x: f64, z: f64) -> usize {
        let scale = f64::from(self.scale);
        let (x, z) = (x / scale * f64::from(self.inner_radius), z / scale);
        let (sin, cos) = (f64::from(self.sin), f64::from(self.cos));
        let (x, z) = (x * cos - z * sin, x * sin + z * cos);
        let bend_x = self.noise(x, z, 0) * f64::from(BEND);
        let bend_z = self.noise(z, x, 1) * f64::from(BEND);
        let (mut x, z) = (x + bend_x, z + bend_z);
        let mut cell_z = z.floor() as i32;
        let offset = cell_z & 1 == 1;
        if offset {
            x += 0.5;
        }
        let mut cell_x = x.floor() as i32;
        let in_x = (x - f64::from(cell_x) - 0.5) as f32;
        let in_z = (z - f64::from(cell_z) - 0.5) as f32;
        if in_z.abs() < FLAT_PART || self.inside_hexagon(in_z * self.inner_radius, in_x) {
            return self.cell(cell_x, cell_z);
        }
        match (in_x < 0.0, offset) {
            (true, true) => cell_x -= 1,
            (false, false) => cell_x += 1,
            _ => {}
        }
        cell_z += if in_z < 0.0 { -1 } else { 1 };
        self.cell(cell_x, cell_z)
    }

    fn inside_hexagon(&self, x: f32, z: f32) -> bool {
        let dx = f64::from(x.abs() / HEXAGON_SCALE);
        let dy = f64::from(z.abs() / HEXAGON_SCALE);
        let coefficient = f64::from(self.coefficient);
        dy <= coefficient && coefficient * dx + 0.25 * dy <= f64::from(self.coefficient * 0.5)
    }

    fn noise(&self, x: f64, z: f64, first: usize) -> f64 {
        let mut result = 0.0;
        for step in 1..=self.iterations {
            let noise = &self.noises[(first + step as usize - 1) & 1];
            let step = f64::from(step);
            result += noise.eval_2d(x * step, z * step) / step;
        }
        result
    }

    fn cell(&self, mut x: i32, mut z: i32) -> usize {
        let (mut chunk_x, mut chunk_z) = (x >> SIDE_SHIFT, z >> SIDE_SHIFT);
        if (z >> 2) & 1 == 0 && x & SIDE_MASK == SIDE_MASK {
            x = 0;
            chunk_x += 1;
        } else if (x >> 2) & 1 == 0 && z & SIDE_MASK == SIDE_MASK {
            z = 0;
            chunk_z += 1;
        }
        let place = ((x & SIDE_MASK) << SIDE_SHIFT | z & SIDE_MASK) as usize;
        let key = [chunk_x, chunk_z];
        if let Some(cells) = self.chunks.read().expect("no thread panics while it holds the chunks").get(&key) {
            return usize::from(cells[place]);
        }
        let cells = Arc::new(grow(&mut LegacyRandom::new(i64::from(chunk_seed(self.seed, chunk_x, chunk_z))), &self.picker));
        let picked = usize::from(cells[place]);
        let mut chunks = self.chunks.write().expect("no thread panics while it holds the chunks");
        if chunks.len() >= MOST_CHUNKS {
            chunks.clear();
        }
        chunks.insert(key, cells);
        picked
    }
}

type Buffer = [Option<u16>; CELLS];

fn circle(buffer: &mut Buffer, center: i32, biome: u16, mask: Option<u16>) {
    let around = NEIGHBORS[(center & 1) as usize].map(|step| center + step);
    for index in std::iter::once(center).chain(around) {
        if let Some(cell) = usize::try_from(index).ok().and_then(|index| buffer.get_mut(index))
            && *cell == mask
        {
            *cell = Some(biome);
        }
    }
}

/// `new HexBiomeChunk(random, picker)`: sixteen biomes grow until they meet, then a quarter of the cells turn into parts
/// of theirs.
fn grow(random: &mut LegacyRandom, picker: &Picker) -> Cells {
    let mut buffers: [Buffer; 2] = [[None; CELLS]; 2];
    for index in 0..STARTS {
        let x = (index >> 2) * START_SIDE + random.next_int_bounded(START_SIDE);
        let z = (index & 3) * START_SIDE + random.next_int_bounded(START_SIDE);
        let biome = picker.choose(random) as u16;
        circle(&mut buffers[0], x << SIDE_SHIFT | z, biome, None);
    }
    let mut current = 0;
    let mut growing = true;
    while growing {
        let [first, second] = &mut buffers;
        let (from, to) = if current == 0 { (&*first, second) } else { (&*second, first) };
        current ^= 1;
        growing = false;
        for index in SIDE as i32..(CELLS - SIDE) as i32 {
            let z = index & SIDE_MASK;
            if z == 0 || z == SIDE_MASK {
                continue;
            }
            let Some(biome) = from[index as usize] else {
                growing = true;
                continue;
            };
            to[index as usize] = Some(biome);
            let beside = (index + NEIGHBORS[(z & 1) as usize][random.next_int_bounded(6) as usize]) as usize;
            if to[beside].is_none() {
                to[beside] = Some(biome);
            }
        }
    }
    let cells = &mut buffers[current];
    let last = SIDE - 1;
    let place = |x: usize, z: usize| x << SIDE_SHIFT | z;
    for index in 0..SIDE {
        cells[place(index, 0)] = cells[place(index, 2)];
        cells[place(0, index)] = cells[place(2, index)];
        cells[place(index, last)] = cells[place(index, last - 2)];
        cells[place(last, index)] = cells[place(last - 2, index)];
    }
    for index in 0..CELLS {
        match cells[index] {
            None => cells[index] = Some(picker.choose(random) as u16),
            Some(biome) if random.next_int_bounded(PART_CHANCE) == 0 => {
                let part = picker.part_of(usize::from(biome), random) as u16;
                circle(cells, index as i32, part, Some(biome));
            }
            Some(_) => {}
        }
    }
    std::array::from_fn(|index| cells[index].expect("every cell has a biome by now"))
}
