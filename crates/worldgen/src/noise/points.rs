use std::arch::x86_64::{
    __m256, _mm256_add_pd, _mm256_add_ps, _mm256_and_ps, _mm256_mul_pd, _mm256_mul_ps, _mm256_permutevar8x32_ps, _mm256_set1_pd, _mm256_set1_ps, _mm256_setr_ps,
    _mm256_srli_epi32, _mm256_sub_pd, _mm256_sub_ps, _mm256_xor_ps,
};

use fearless_simd::prelude::*;
use fearless_simd::{Avx2, f32x8, u8x32};

use crate::mth::smoothstep;
use crate::noise::doubles::{WIDTH, floored, load_doubles, store_bytes, store_singles, wrapped};
use crate::noise::lanes::{code_tables, load, look_up, mix, widen};
use crate::noise::planes::Slope;
use crate::noise::stack::{Layer, POINTS};

const LANES: usize = 8;
const GROUPS: usize = POINTS / LANES;
const BOTH_SIDES: usize = 2 * POINTS;
const CORNERS: usize = 4;

struct Along {
    floors: [u8; POINTS],
    relatives: [f32; POINTS],
    alphas: [f32; POINTS],
}

#[target_feature(enable = "avx2")]
#[inline]
fn along(avx2: Avx2, places: &[f64; POINTS], frequency: f64, offset: f64) -> Along {
    let mut floors = [0; POINTS];
    let mut relatives = [0.0; POINTS];
    let (scale, offset) = (_mm256_set1_pd(frequency), _mm256_set1_pd(offset));
    for (group, places) in places.as_chunks::<WIDTH>().0.iter().enumerate() {
        let held = group * WIDTH..(group + 1) * WIDTH;
        let values = _mm256_add_pd(wrapped(_mm256_mul_pd(load_doubles(avx2, places), scale)), offset);
        let below = floored(values);
        store_bytes(avx2, below, &mut floors[held.clone()]);
        store_singles(avx2, _mm256_sub_pd(values, below), &mut relatives[held]);
    }
    Along { floors, relatives, alphas: relatives.map(smoothstep) }
}

fearless_simd::kernel!(
    pub(super) fn add_layers(avx2: Avx2, layers: &[Layer], places: &[[f64; POINTS]; 2], out: &mut [f32; POINTS]) {
        for layer in layers {
            let x = along(avx2, &places[0], layer.frequency, layer.noise.offset_x);
            let z = along(avx2, &places[1], layer.frequency, layer.noise.offset_z);
            add_layer(avx2, layer, [&x, &z], out);
        }
    }
);

#[target_feature(enable = "avx2")]
#[inline]
fn add_layer(avx2: Avx2, layer: &Layer, [x, z]: [&Along; 2], out: &mut [f32; POINTS]) {
    let noise = &layer.noise;
    let slope = Slope::of(layer);
    let tables = code_tables(avx2, noise);
    let across: [[u8; POINTS]; 2] = [0, 1].map(|step| x.floors.map(|floor| noise.permute_byte(floor.wrapping_add(step))));
    let mut codes = [[0; BOTH_SIDES]; CORNERS];
    for (corner, codes) in codes.iter_mut().enumerate() {
        let height = slope.floor.wrapping_add((corner >> 1) as u8);
        let rows = across[corner & 1].map(|across| noise.permute_byte(across.wrapping_add(height)));
        let places: [u8; BOTH_SIDES] = std::array::from_fn(|at| rows[at % POINTS].wrapping_add(z.floors[at % POINTS]).wrapping_add((at / POINTS) as u8));
        let places: u8x32<Avx2> = u8x32::from_slice(avx2, &places);
        u8x32::<Avx2>::simd_from(avx2, look_up(&tables, places.into())).store_slice(codes);
    }
    let all = f32::from_bits(u32::MAX);
    let x_signs = _mm256_setr_ps(0.0, -0.0, 0.0, 0.0, 0.0, -0.0, 0.0, -0.0);
    let x_held = _mm256_setr_ps(all, all, 0.0, 0.0, all, all, all, all);
    let z_signs = _mm256_setr_ps(0.0, 0.0, 0.0, -0.0, 0.0, 0.0, -0.0, -0.0);
    let z_held = _mm256_setr_ps(0.0, 0.0, all, all, all, all, all, all);
    let up_slopes = _mm256_setr_ps(1.0, 1.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0);
    let heights = [_mm256_set1_ps(slope.heights[0]), _mm256_set1_ps(slope.heights[1])];
    let (alpha_y, amplitude, one) = (_mm256_set1_ps(slope.alpha), _mm256_set1_ps(layer.amplitude), _mm256_set1_ps(1.0));
    for group in 0..GROUPS {
        let from = group * LANES;
        let held = from..from + LANES;
        let both = |near: __m256| [near, _mm256_sub_ps(near, one)];
        let (x_ways, z_ways) = (both(load(avx2, &x.relatives[held.clone()])), both(load(avx2, &z.relatives[held.clone()])));
        let (alpha_x, alpha_z) = (load(avx2, &x.alphas[held.clone()]), load(avx2, &z.alphas[held.clone()]));
        let corner = |x: usize, y: usize, z: usize| {
            let code = widen(&codes[x + y * 2], z * POINTS + from);
            let part = |way: __m256, signs: __m256, held: __m256| _mm256_and_ps(_mm256_xor_ps(way, _mm256_permutevar8x32_ps(signs, code)), _mm256_permutevar8x32_ps(held, code));
            let flat = _mm256_add_ps(part(x_ways[x], x_signs, x_held), part(z_ways[z], z_signs, z_held));
            let up = _mm256_permutevar8x32_ps(up_slopes, _mm256_srli_epi32::<1>(code));
            _mm256_add_ps(flat, _mm256_mul_ps(up, heights[y]))
        };
        let side = |z: usize| {
            let low = mix(alpha_x, corner(0, 0, z), corner(1, 0, z));
            let high = mix(alpha_x, corner(0, 1, z), corner(1, 1, z));
            mix(alpha_y, low, high)
        };
        let value = mix(alpha_z, side(0), side(1));
        let sum = _mm256_add_ps(load(avx2, &out[held.clone()]), _mm256_mul_ps(amplitude, value));
        f32x8::<Avx2>::simd_from(avx2, sum).store_slice(&mut out[held]);
    }
}
