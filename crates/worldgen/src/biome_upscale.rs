#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::{
    __m256d, _CMP_GT_OQ, _mm_cvtsi128_si32, _mm_unpacklo_epi16, _mm256_add_pd, _mm256_blendv_pd, _mm256_castpd_si256, _mm256_castsi256_si128, _mm256_cmp_pd,
    _mm256_extracti128_si256, _mm256_min_pd, _mm256_set1_epi64x, _mm256_set1_pd, _mm256_setr_pd, _mm256_setzero_pd, _mm256_shuffle_epi8,
};

use crate::biome::Biome;
use crate::biome_manager::{fiddles, square};
use crate::block_biomes::{BlockBiomes, BlockBiomesBuilder};
use crate::chunk::SECTION_QUARTS;

const SIZE: i32 = 6;
const CELLS: i32 = 5;
const CORNERS: usize = 8;
const SECTION_CORNERS: usize = (SIZE * SIZE * SIZE) as usize;
const CELL_SIZE: usize = 4;
const CELL_BLOCKS: usize = CELL_SIZE * CELL_SIZE * CELL_SIZE;
#[cfg(target_arch = "x86_64")]
const FIRST_BYTES: i64 = 0x0800;

pub struct NoiseGrid {
    min_quart: [i32; 3],
    y_size: i32,
    biomes: Vec<Biome>,
}

impl NoiseGrid {
    pub fn gather([chunk_x, chunk_z]: [i32; 2], min_section_y: i32, section_count: usize, mut noise_biome: impl FnMut([i32; 3]) -> Biome) -> NoiseGrid {
        let min_quart = [(chunk_x << 2) - 1, (min_section_y << 2) - 1, (chunk_z << 2) - 1];
        let y_size = section_count as i32 * SECTION_QUARTS + 2;
        let mut biomes = Vec::with_capacity((SIZE * SIZE * y_size) as usize);
        for x in 0..SIZE {
            for z in 0..SIZE {
                for y in 0..y_size {
                    biomes.push(noise_biome([min_quart[0] + x, min_quart[1] + y, min_quart[2] + z]));
                }
            }
        }
        NoiseGrid { min_quart, y_size, biomes }
    }
}

pub struct CachedBiomes {
    grid: NoiseGrid,
    zoom_seed: i64,
}

struct SectionFiddles {
    known: [[f64; 3]; SECTION_CORNERS],
}

impl CachedBiomes {
    pub fn new(grid: NoiseGrid, zoom_seed: i64) -> CachedBiomes {
        CachedBiomes { grid, zoom_seed }
    }

    #[inline(always)]
    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        ((x * SIZE + z) * self.grid.y_size + y) as usize
    }

    #[inline(always)]
    fn noise_biome(&self, x: i32, y: i32, z: i32) -> Biome {
        self.grid.biomes[self.index(x, y, z)]
    }

    #[inline]
    fn fiddle(&self, fiddles_known: &mut SectionFiddles, below: i32, [x, y, z]: [i32; 3]) -> [f64; 3] {
        let slot = &mut fiddles_known.known[((x * SIZE + z) * SIZE + y) as usize];
        if slot[0].is_nan() {
            let [min_x, min_y, min_z] = self.grid.min_quart;
            *slot = fiddles(self.zoom_seed, [min_x + x, min_y + below + y, min_z + z]);
        }
        *slot
    }

    pub fn fill_section(&self, [min_x, min_y, min_z]: [i32; 3]) -> BlockBiomes {
        let section_quart_y = (min_y >> 2) - self.grid.min_quart[1];
        let count = self.possible_biome_count(section_quart_y);
        let initial = self.noise_biome(1, section_quart_y, 1);
        if count <= 1 {
            return BlockBiomes::uniform(initial);
        }
        let mut builder = BlockBiomes::builder(initial, ceil_log2(count));
        self.fill_upscaled(&mut builder, [min_x, min_y, min_z]);
        builder.finish()
    }

    fn possible_biome_count(&self, section_quart_y: i32) -> usize {
        let mut distinct = [0 as Biome; 64];
        let mut len = 0usize;
        let mut extra: Vec<Biome> = Vec::new();
        let mut last = None;
        for x in 0..SIZE {
            for z in 0..SIZE {
                let base = self.index(x, section_quart_y - 1, z);
                for &biome in &self.grid.biomes[base..base + SIZE as usize] {
                    if last.replace(biome) == Some(biome) || distinct[..len].contains(&biome) {
                        continue;
                    }
                    if len < distinct.len() {
                        distinct[len] = biome;
                        len += 1;
                    } else if !extra.contains(&biome) {
                        extra.push(biome);
                    }
                }
            }
        }
        len + extra.len()
    }

    fn fill_upscaled(&self, biomes: &mut BlockBiomesBuilder, min: [i32; 3]) {
        let below = (min[1] >> 2) - self.grid.min_quart[1] - 1;
        let mut known = SectionFiddles { known: [[f64::NAN; 3]; SECTION_CORNERS] };
        for quart_x in 0..CELLS {
            for quart_z in 0..CELLS {
                for quart_y in 0..CELLS {
                    let from = [cell_start(quart_x), cell_start(quart_y), cell_start(quart_z)];
                    let to = [cell_end(quart_x), cell_end(quart_y), cell_end(quart_z)];
                    let py = below + quart_y;
                    let first = self.noise_biome(quart_x, py, quart_z);
                    if self.is_uniform(first, quart_x, py, quart_z) {
                        let id = biomes.register(first);
                        biomes.fill_untouched(from, to, id);
                        continue;
                    }
                    let corner = |index: usize| [quart_x + (index >> 2 & 1) as i32, quart_y + (index >> 1 & 1) as i32, quart_z + (index & 1) as i32];
                    let corner_fiddles: [[f64; 3]; CORNERS] = std::array::from_fn(|index| self.fiddle(&mut known, below, corner(index)));
                    let closest = CornerSquares::of(&corner_fiddles).closest();
                    let corner_biomes: [Biome; CORNERS] = std::array::from_fn(|index| {
                        let [x, y, z] = corner(index);
                        self.noise_biome(x, below + y, z)
                    });
                    let ids = corner_ids(biomes, &corner_biomes, &closest, (from, to));
                    for y in from[1]..=to[1] {
                        for z in from[2]..=to[2] {
                            let nearest = &closest[cell_index([from[0], y, z])..];
                            for (id, &corner) in biomes.row([from[0], to[0]], y, z).iter_mut().zip(nearest) {
                                *id = ids[usize::from(corner)];
                            }
                        }
                    }
                }
            }
        }
    }

    fn is_uniform(&self, first: Biome, x: i32, y: i32, z: i32) -> bool {
        let y_size = self.grid.y_size as usize;
        let b00 = self.index(x, y, z);
        let b01 = b00 + y_size;
        let b10 = b00 + SIZE as usize * y_size;
        let b11 = b10 + y_size;
        let biomes = &self.grid.biomes;
        biomes[b00 + 1] == first
            && biomes[b01] == first
            && biomes[b01 + 1] == first
            && biomes[b10] == first
            && biomes[b10 + 1] == first
            && biomes[b11] == first
            && biomes[b11 + 1] == first
    }
}

type ClosestCorners = [u8; CELL_BLOCKS];

fn cell_index(block: [i32; 3]) -> usize {
    let [x, y, z] = block.map(|block| (block as usize + CELL_SIZE / 2) % CELL_SIZE);
    y << 4 | z << 2 | x
}

fn corner_ids(biomes: &mut BlockBiomesBuilder, corner_biomes: &[Biome; CORNERS], closest: &ClosestCorners, (from, to): ([i32; 3], [i32; 3])) -> [u8; CORNERS] {
    if let Some(known) = known_ids(biomes, corner_biomes) {
        return known;
    }
    let mut ids = [u8::MAX; CORNERS];
    for x in from[0]..=to[0] {
        for z in from[2]..=to[2] {
            for y in from[1]..=to[1] {
                let nearest = usize::from(closest[cell_index([x, y, z])]);
                if ids[nearest] == u8::MAX {
                    ids[nearest] = biomes.register(corner_biomes[nearest]);
                }
            }
        }
    }
    ids
}

fn known_ids(biomes: &BlockBiomesBuilder, corner_biomes: &[Biome; CORNERS]) -> Option<[u8; CORNERS]> {
    let mut ids = [0; CORNERS];
    for (id, &biome) in ids.iter_mut().zip(corner_biomes) {
        *id = biomes.registered(biome)?;
    }
    Some(ids)
}

struct CornerSquares {
    across: [[f64; CELL_SIZE]; CORNERS],
    up: [[f64; CELL_SIZE]; CORNERS],
    along: [[f64; CELL_SIZE]; CORNERS],
}

impl CornerSquares {
    fn of(fiddles: &[[f64; 3]; CORNERS]) -> CornerSquares {
        let squares = |axis: usize, bit: usize| -> [[f64; CELL_SIZE]; CORNERS] {
            std::array::from_fn(|corner| {
                let far = if corner & bit == 0 { 0.0 } else { 1.0 };
                std::array::from_fn(|step| square(step as f64 * 0.25 - far + fiddles[corner][axis]))
            })
        };
        CornerSquares { across: squares(0, 4), up: squares(1, 2), along: squares(2, 1) }
    }

    fn closest(&self) -> ClosestCorners {
        #[cfg(target_arch = "x86_64")]
        if let Some(avx2) = fearless_simd::Level::new().as_avx2() {
            return closest_by_row(avx2, self);
        }
        self.closest_by_block()
    }

    fn closest_by_block(&self) -> ClosestCorners {
        std::array::from_fn(|index| {
            let (y, z, x) = (index >> 4, index >> 2 & 3, index & 3);
            let mut closest = 0;
            let mut closest_distance = f64::INFINITY;
            for corner in 0..CORNERS {
                let distance = self.across[corner][x] + self.up[corner][y] + self.along[corner][z];
                if closest_distance > distance {
                    closest = corner as u8;
                    closest_distance = distance;
                }
            }
            closest
        })
    }
}

#[cfg(target_arch = "x86_64")]
fearless_simd::kernel!(
    fn closest_by_row(_avx2: Avx2, squares: &CornerSquares) -> ClosestCorners {
        let mut closest = [0; CELL_BLOCKS];
        let across: [__m256d; CORNERS] = squares.across.map(|[x0, x1, x2, x3]| _mm256_setr_pd(x0, x1, x2, x3));
        let first_bytes = _mm256_set1_epi64x(FIRST_BYTES);
        for (y, layer) in closest.as_chunks_mut::<{ CELL_SIZE * CELL_SIZE }>().0.iter_mut().enumerate() {
            let slabs: [__m256d; CORNERS] = std::array::from_fn(|corner| _mm256_add_pd(across[corner], _mm256_set1_pd(squares.up[corner][y])));
            for (z, row) in layer.as_chunks_mut::<CELL_SIZE>().0.iter_mut().enumerate() {
                let mut distances = _mm256_set1_pd(f64::INFINITY);
                let mut nearest = _mm256_setzero_pd();
                for (corner, &slab) in slabs.iter().enumerate() {
                    let distance = _mm256_add_pd(slab, _mm256_set1_pd(squares.along[corner][z]));
                    let nearer = _mm256_cmp_pd::<_CMP_GT_OQ>(distances, distance);
                    distances = _mm256_min_pd(distance, distances);
                    nearest = _mm256_blendv_pd(nearest, _mm256_set1_pd(f64::from_bits(corner as u64)), nearer);
                }
                let pairs = _mm256_shuffle_epi8(_mm256_castpd_si256(nearest), first_bytes);
                let bytes = _mm_unpacklo_epi16(_mm256_castsi256_si128(pairs), _mm256_extracti128_si256::<1>(pairs));
                *row = _mm_cvtsi128_si32(bytes).to_le_bytes();
            }
        }
        closest
    }
);

fn cell_start(quart: i32) -> i32 {
    ((quart << 2) - 2).max(0)
}

fn cell_end(quart: i32) -> i32 {
    ((quart << 2) + 2).min(16) - 1
}

fn ceil_log2(value: usize) -> u8 {
    if value <= 1 { 0 } else { (usize::BITS - (value - 1).leading_zeros()) as u8 }
}

#[cfg(test)]
mod tests {
    use calcite_random::{LegacyRandom, RandomSource};

    use super::*;

    #[test]
    fn both_searches_find_the_same_corners() {
        let mut random = LegacyRandom::new(7);
        for round in 0..2000 {
            let coarse = round % 2 == 0;
            let corners: [[f64; 3]; CORNERS] =
                std::array::from_fn(|_| std::array::from_fn(|_| if coarse { f64::from(random.next_int_bounded(3)) * 0.45 - 0.45 } else { random.next_double() * 0.9 - 0.45 }));
            let squares = CornerSquares::of(&corners);
            assert_eq!(squares.closest(), squares.closest_by_block());
        }
    }
}
