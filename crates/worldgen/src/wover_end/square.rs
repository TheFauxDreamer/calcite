//! `SquareBiomeMap` and `SquareBiomeChunk`: biomes in square cells whose sides are bent by noise, the older of World
//! Weaver's two maps.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use calcite_random::{LegacyRandom, RandomSource};

use super::picker::{Pick, Picker};
use crate::noise::OpenSimplexNoise;

const SIDE: i32 = 16;
const STARTS_SIDE: i32 = 8;
const CELLS: usize = (SIDE * SIDE) as usize;
const NOISE_SCALE: f64 = 0.2;
const MOST_CHUNKS: usize = 1024;
const CHUNK_X_SEED: i64 = 341_873_128_712;
const CHUNK_Z_SEED: i64 = 132_897_987_541;

type Cells = [u16; CELLS];

pub struct SquareMap {
    picker: Picker,
    noises: [OpenSimplexNoise; 2],
    size: i32,
    depth: i32,
    cells: i32,
    chunks: RwLock<HashMap<[i32; 2], Arc<Cells>>>,
}

impl SquareMap {
    pub fn new(seed: i64, size: i32, picker: Picker) -> SquareMap {
        let mut random = LegacyRandom::new(seed);
        let noises = [0; 2].map(|_: i32| OpenSimplexNoise::new(random.next_long()));
        let depth = (f64::from(size).ln() / 2.0f64.ln()).ceil() as i32 - 2;
        SquareMap { picker, noises, size, depth, cells: 1i32.wrapping_shl(depth as u32), chunks: RwLock::new(HashMap::new()) }
    }

    pub fn at(&self, x: f64, z: f64) -> &Pick {
        let index = self.raw(x, z);
        let pick = self.picker.pick(index);
        if self.picker.edge_of(index).is_none() {
            return pick;
        }
        let searched = pick.parent.unwrap_or(index);
        let size = f64::from(self.picker.pick(searched).edge_size);
        let around = [
            [size, 0.0],
            [-size, 0.0],
            [0.0, size],
            [0.0, -size],
            [-1.0, -1.0],
            [-1.0, 1.0],
            [1.0, -1.0],
            [1.0, 1.0],
        ];
        let bordered = around.iter().any(|[dx, dz]| !self.picker.is_same(searched, self.raw(x + dx, z + dz)));
        match self.picker.pick(searched).edge {
            Some(edge) if bordered => self.picker.pick(edge),
            _ => pick,
        }
    }

    fn raw(&self, block_x: f64, block_z: f64) -> usize {
        let mut x = block_x * f64::from(self.cells) / f64::from(self.size);
        let mut z = block_z * f64::from(self.cells) / f64::from(self.size);
        let (mut noise_x, mut noise_z) = (block_x * NOISE_SCALE, block_z * NOISE_SCALE);
        for step in 0..self.depth {
            let next_x = (x + self.noises[0].eval_2d(noise_x, noise_z)) / 2.0;
            let next_z = (z + self.noises[1].eval_2d(noise_x, noise_z)) / 2.0;
            (x, z) = (next_x, next_z);
            noise_x = noise_x / 2.0 + f64::from(step);
            noise_z = noise_z / 2.0 + f64::from(step);
        }
        let (cell_x, cell_z) = (x.floor() as i32, z.floor() as i32);
        if cell_x & 15 == 15 {
            x += f64::from((cell_z / 2) & 1);
        }
        if cell_z & 15 == 15 {
            z += f64::from((cell_x / 2) & 1);
        }
        let key = [(x / f64::from(SIDE)).floor() as i32, (z / f64::from(SIDE)).floor() as i32];
        let place = ((x.floor() as i32 & 15) << 4 | z.floor() as i32 & 15) as usize;
        if let Some(cells) = self.chunks.read().expect("no thread panics while it holds the chunks").get(&key) {
            return usize::from(cells[place]);
        }
        let seed = i64::from(key[0]).wrapping_mul(CHUNK_X_SEED).wrapping_add(i64::from(key[1]).wrapping_mul(CHUNK_Z_SEED));
        let cells = Arc::new(fill(&mut LegacyRandom::new(seed), &self.picker));
        let picked = usize::from(cells[place]);
        let mut chunks = self.chunks.write().expect("no thread panics while it holds the chunks");
        if chunks.len() >= MOST_CHUNKS {
            chunks.clear();
        }
        chunks.insert(key, cells);
        picked
    }
}

/// `new SquareBiomeChunk(random, picker)`. The biomes it starts from overwrite one another, their places overlapping.
fn fill(random: &mut LegacyRandom, picker: &Picker) -> Cells {
    let mut starts = [0; 32];
    for x in 0..STARTS_SIDE {
        for z in 0..STARTS_SIDE {
            starts[(x << 2 | z) as usize] = picker.choose(random);
        }
    }
    let mut cells = [0; CELLS];
    for x in 0..SIDE {
        for z in 0..SIDE {
            let start_x = (x + random.next_int_bounded(2)) >> 1 & 7;
            let start_z = (z + random.next_int_bounded(2)) >> 1 & 7;
            cells[(x << 4 | z) as usize] = picker.part_of(starts[(start_x << 2 | start_z) as usize], random) as u16;
        }
    }
    cells
}
