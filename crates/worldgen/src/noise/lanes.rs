use std::arch::x86_64::{
    __m256, __m256d, __m256i, _CMP_GE_OQ, _CMP_LT_OQ, _mm_cvtsi64_si128, _mm256_add_epi8, _mm256_add_pd, _mm256_add_ps, _mm256_and_pd, _mm256_and_ps, _mm256_and_si256,
    _mm256_blendv_epi8, _mm256_blendv_pd, _mm256_broadcastsi128_si256, _mm256_cmp_pd, _mm256_cvtepu8_epi32, _mm256_div_pd, _mm256_mul_pd, _mm256_mul_ps,
    _mm256_permutevar8x32_ps, _mm256_set1_epi8, _mm256_set1_pd, _mm256_set1_ps, _mm256_setr_ps, _mm256_setzero_pd, _mm256_shuffle_epi8, _mm256_slli_epi16, _mm256_srli_epi16,
    _mm256_srli_epi32, _mm256_sub_pd, _mm256_sub_ps, _mm256_xor_ps,
};

use fearless_simd::prelude::*;
use fearless_simd::{Avx2, f32x8, u8x16, u8x32};

use crate::mth::{floor, smoothstep};
use crate::noise::doubles::{WIDTH, floored, load_doubles, store_bytes, store_singles, wrapped};
use crate::noise::gradient::{GradientNoise, wrap};
use crate::noise::perlin::SMEAR_EPSILON;
use crate::noise::stack::Layer;
use crate::noise::volume::VolumePoints;
use crate::volume::Volume;

const LANES: usize = 8;
const BYTES: usize = 32;
const BLOCK: usize = 64;
const CELL_SIDES: usize = 4;
const ROWS: usize = CELL_SIDES * BLOCK;

type Rows = [u8; ROWS];
type Codes = [u8; ROWS + LANES];

#[derive(Default)]
pub struct Lanes {
    sums: Vec<f32>,
    wanted: Vec<bool>,
    xs: Vec<Side>,
    zs: Vec<Side>,
    floors: Vec<u8>,
    alphas: Vec<f32>,
    gradients: Vec<f32>,
    codes: Vec<[Codes; 2]>,
    places: Vec<usize>,
    filled: Vec<bool>,
}

#[derive(Clone, Copy)]
pub(super) struct Side {
    pub(super) floor: u8,
    pub(super) relative: f32,
    pub(super) alpha: f32,
}

struct Height {
    rows: usize,
    padded: usize,
}

impl Side {
    pub(super) fn at(block: i32, scale: f64, offset: f64) -> Side {
        let value = wrap(f64::from(block) * scale) + offset;
        let floor = floor(value);
        let relative = (value - f64::from(floor)) as f32;
        Side { floor: floor as u8, relative, alpha: smoothstep(relative) }
    }
}

impl Lanes {
    fn start(&mut self, points: &VolumePoints, height: &Height) {
        self.wanted.clear();
        match points.mask {
            None => self.wanted.resize(points.volume.len() / height.rows * (height.padded / LANES), true),
            Some(mask) => {
                for column in mask.chunks_exact(height.rows) {
                    self.wanted.extend(column.chunks(LANES).map(|group| group.contains(&true)));
                }
            }
        }
    }

    #[inline(always)]
    fn prepare(&mut self, layer: &Layer, volume: &Volume, xz_scale: f64) {
        let noise = &layer.noise;
        self.xs.clear();
        self.xs.extend((0..volume.size_x).map(|x| Side::at(volume.block_x(x), xz_scale, noise.offset_x)));
        self.zs.clear();
        self.zs.extend((0..volume.size_z).map(|z| Side::at(volume.block_z(z), xz_scale, noise.offset_z)));
        self.places.clear();
        for (z, side) in self.zs.iter().enumerate() {
            let place = if z > 0 && self.zs[z - 1].floor == side.floor { self.places[z - 1] } else { z };
            self.places.push(place);
        }
        self.filled.resize(self.zs.len(), false);
        if self.codes.len() < self.zs.len() {
            self.codes.resize(self.zs.len(), [[0; ROWS + LANES]; 2]);
        }
    }
}

#[target_feature(enable = "avx2")]
fn prepare_rows(avx2: Avx2, layer: &Layer, volume: &Volume, y_scale: f64, height: &Height, lanes: &mut Lanes) {
    let Lanes { floors, alphas, gradients, .. } = lanes;
    floors.resize(height.padded, 0);
    alphas.resize(height.padded, 0.0);
    gradients.resize(height.padded, 0.0);
    let offset = _mm256_set1_pd(layer.noise.offset_y);
    for start in (0..height.padded).step_by(WIDTH) {
        let held = start..start + WIDTH;
        let blocks: [f64; WIDTH] = std::array::from_fn(|at| f64::from(volume.block_y((start + at) as i32)) * y_scale);
        let original = load_doubles(avx2, &blocks);
        let y = _mm256_add_pd(wrapped(original), offset);
        let below = floored(y);
        let relative = _mm256_sub_pd(y, below);
        let gradient = match layer.smear {
            None => relative,
            Some(fudge) => _mm256_sub_pd(relative, fudge_rows(original, relative, _mm256_set1_pd(fudge))),
        };
        store_bytes(avx2, below, &mut floors[held.clone()]);
        store_singles(avx2, relative, &mut alphas[held.clone()]);
        store_singles(avx2, gradient, &mut gradients[held]);
    }
    for alpha in alphas.iter_mut() {
        *alpha = smoothstep(*alpha);
    }
}

#[target_feature(enable = "avx2")]
#[inline]
fn fudge_rows(original: __m256d, relative: __m256d, fudge: __m256d) -> __m256d {
    let from_zero = _mm256_cmp_pd::<_CMP_GE_OQ>(original, _mm256_setzero_pd());
    let lower = _mm256_cmp_pd::<_CMP_LT_OQ>(original, relative);
    let limit = _mm256_blendv_pd(relative, original, _mm256_and_pd(from_zero, lower));
    _mm256_mul_pd(floored(_mm256_add_pd(_mm256_div_pd(limit, fudge), _mm256_set1_pd(SMEAR_EPSILON))), fudge)
}

fearless_simd::kernel!(
    pub(super) fn add_layers(avx2: Avx2, layers: &[Layer], out: &mut [f32], points: &VolumePoints, scale: [f64; 2], amplitude: f32, lanes: &mut Lanes) {
        let volume = points.volume;
        let rows = volume.size_y as usize;
        let height = Height { rows, padded: rows.next_multiple_of(LANES) };
        lanes.start(points, &height);
        let mut padded = std::mem::take(&mut lanes.sums);
        if height.padded != rows {
            padded.clear();
            for column in out.chunks_exact(rows) {
                padded.extend_from_slice(column);
                padded.resize(padded.len().next_multiple_of(LANES), 0.0);
            }
        }
        let sums = if height.padded == rows { &mut *out } else { &mut padded[..] };
        for layer in layers {
            let frequency = layer.frequency;
            lanes.prepare(layer, volume, scale[0] * frequency);
            prepare_rows(avx2, layer, volume, scale[1] * frequency, &height, lanes);
            add_layer(avx2, &layer.noise, amplitude * layer.amplitude, &height, lanes, sums);
        }
        if height.padded != rows {
            for (column, sums) in out.chunks_exact_mut(rows).zip(padded.chunks_exact(height.padded)) {
                column.copy_from_slice(&sums[..rows]);
            }
        }
        lanes.sums = padded;
    }
);

#[target_feature(enable = "avx2")]
fn add_layer(avx2: Avx2, noise: &GradientNoise, amplitude: f32, height: &Height, lanes: &mut Lanes, sums: &mut [f32]) {
    let Lanes { wanted, xs, zs, floors, alphas, gradients, codes, places, filled, .. } = lanes;
    let tables = code_tables(avx2, noise);
    let slopes = _mm256_setr_ps(1.0, 1.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0);
    let one = _mm256_set1_ps(1.0);
    let amplitude = _mm256_set1_ps(amplitude);
    let groups = height.padded / LANES;
    let mut rows: Rows = [0; ROWS];
    let mut start = 0;
    while start < height.rows {
        let count = (height.rows - start).min(BLOCK);
        let first_group = start / LANES;
        let block_groups = count.div_ceil(LANES);
        let mut held = None;
        for (x, x_side) in xs.iter().enumerate() {
            if held != Some(x_side.floor) {
                held = Some(x_side.floor);
                filled.fill(false);
                fill_rows(noise, x_side.floor, &floors[start..start + count], &mut rows);
            }
            let alpha_x = _mm256_set1_ps(x_side.alpha);
            for (z, z_side) in zs.iter().enumerate() {
                let column = x * zs.len() + z;
                let column_groups = column * groups + first_group;
                let wanted = &wanted[column_groups..column_groups + block_groups];
                if !wanted.contains(&true) {
                    continue;
                }
                let place = places[z];
                let codes = &mut codes[place];
                let known = std::mem::replace(&mut filled[place], true);
                for (step, codes) in codes.iter_mut().enumerate().filter(|_| !known) {
                    let shift = _mm256_set1_epi8(z_side.floor.wrapping_add(step as u8) as i8);
                    let mut at = 0;
                    while at < CELL_SIDES * count {
                        let row: u8x32<Avx2> = u8x32::from_slice(avx2, &rows[at..at + BYTES]);
                        let found = look_up(&tables, _mm256_add_epi8(row.into(), shift));
                        u8x32::<Avx2>::simd_from(avx2, found).store_slice(&mut codes[at..at + BYTES]);
                        at += BYTES;
                    }
                }
                let dots = corner_dots(x_side.relative, z_side.relative);
                let alpha_z = _mm256_set1_ps(z_side.alpha);
                for (group, &wanted) in wanted.iter().enumerate() {
                    if !wanted {
                        continue;
                    }
                    let row = start + group * LANES;
                    let below = load(avx2, &gradients[row..row + LANES]);
                    let above = _mm256_sub_ps(below, one);
                    let alpha_y = load(avx2, &alphas[row..row + LANES]);
                    let corner = |side: usize, z: usize, height: __m256| {
                        let code = widen(&codes[z], side * count + group * LANES);
                        let flat = _mm256_permutevar8x32_ps(dots[side % 2 + z * 2], code);
                        let slope = _mm256_permutevar8x32_ps(slopes, _mm256_srli_epi32::<1>(code));
                        _mm256_add_ps(flat, _mm256_mul_ps(slope, height))
                    };
                    let x00 = mix(alpha_x, corner(0, 0, below), corner(1, 0, below));
                    let x10 = mix(alpha_x, corner(2, 0, above), corner(3, 0, above));
                    let x01 = mix(alpha_x, corner(0, 1, below), corner(1, 1, below));
                    let x11 = mix(alpha_x, corner(2, 1, above), corner(3, 1, above));
                    let value = mix(alpha_z, mix(alpha_y, x00, x10), mix(alpha_y, x01, x11));
                    let at = column_groups * LANES + group * LANES;
                    let sum = _mm256_add_ps(load(avx2, &sums[at..at + LANES]), _mm256_mul_ps(amplitude, value));
                    f32x8::<Avx2>::simd_from(avx2, sum).store_slice(&mut sums[at..at + LANES]);
                }
            }
        }
        start += count;
    }
}

#[inline]
fn fill_rows(noise: &GradientNoise, x: u8, floors: &[u8], rows: &mut Rows) {
    let count = floors.len();
    let sides = [noise.permute_byte(x), noise.permute_byte(x.wrapping_add(1))];
    let level = floors.iter().all(|&y| y == floors[0]);
    for side in 0..CELL_SIDES {
        let hash = sides[side % 2].wrapping_add((side / 2) as u8);
        if level {
            rows[side * count..(side + 1) * count].fill(noise.permute_byte(hash.wrapping_add(floors[0])));
            continue;
        }
        for (row, &y) in rows[side * count..(side + 1) * count].iter_mut().zip(floors) {
            *row = noise.permute_byte(hash.wrapping_add(y));
        }
    }
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn code_tables(avx2: Avx2, noise: &GradientNoise) -> [__m256i; 8] {
    std::array::from_fn(|part| {
        let table: u8x16<Avx2> = u8x16::from_slice(avx2, &noise.gradient_codes[part * 16..part * 16 + 16]);
        _mm256_broadcastsi128_si256(table.into())
    })
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn look_up(tables: &[__m256i; 8], index: __m256i) -> __m256i {
    let nibble = _mm256_set1_epi8(0x0f);
    let low = _mm256_and_si256(index, nibble);
    let (by_16, by_32, by_64) = (_mm256_slli_epi16::<3>(index), _mm256_slli_epi16::<2>(index), _mm256_slli_epi16::<1>(index));
    let pair = |at: usize| _mm256_blendv_epi8(_mm256_shuffle_epi8(tables[at], low), _mm256_shuffle_epi8(tables[at + 1], low), by_16);
    let first = _mm256_blendv_epi8(pair(0), pair(2), by_32);
    let second = _mm256_blendv_epi8(pair(4), pair(6), by_32);
    let both = _mm256_blendv_epi8(first, second, by_64);
    _mm256_and_si256(_mm256_blendv_epi8(both, _mm256_srli_epi16::<4>(both), index), nibble)
}

#[target_feature(enable = "avx2")]
#[inline]
fn corner_dots(x: f32, z: f32) -> [__m256; 4] {
    let (minus, plus) = (-0.0, 0.0);
    let all = f32::from_bits(u32::MAX);
    let x_signs = _mm256_setr_ps(plus, minus, plus, plus, plus, minus, plus, minus);
    let z_signs = _mm256_setr_ps(plus, plus, plus, minus, plus, plus, minus, minus);
    let has_x = _mm256_setr_ps(all, all, plus, plus, all, all, all, all);
    let has_z = _mm256_setr_ps(plus, plus, all, all, all, all, all, all);
    let part = |value: f32, signs: __m256, has: __m256| _mm256_and_ps(_mm256_xor_ps(_mm256_set1_ps(value), signs), has);
    let (x0, x1) = (part(x, x_signs, has_x), part(x - 1.0, x_signs, has_x));
    let (z0, z1) = (part(z, z_signs, has_z), part(z - 1.0, z_signs, has_z));
    [_mm256_add_ps(x0, z0), _mm256_add_ps(x1, z0), _mm256_add_ps(x0, z1), _mm256_add_ps(x1, z1)]
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn mix(alpha: __m256, from: __m256, to: __m256) -> __m256 {
    _mm256_add_ps(from, _mm256_mul_ps(alpha, _mm256_sub_ps(to, from)))
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn load(avx2: Avx2, values: &[f32]) -> __m256 {
    f32x8::<Avx2>::from_slice(avx2, values).into()
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn widen(codes: &[u8], at: usize) -> __m256i {
    let bytes: [u8; LANES] = codes[at..at + LANES].try_into().expect("the slice holds eight codes");
    _mm256_cvtepu8_epi32(_mm_cvtsi64_si128(i64::from_le_bytes(bytes)))
}
