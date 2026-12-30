use std::arch::x86_64::{
    __m256i, _mm256_add_epi8, _mm256_add_ps, _mm256_and_ps, _mm256_mul_ps, _mm256_permutevar8x32_ps, _mm256_set1_epi8, _mm256_set1_ps, _mm256_setr_ps, _mm256_srli_epi32,
    _mm256_sub_ps, _mm256_xor_ps,
};

use fearless_simd::prelude::*;
use fearless_simd::{Avx2, f32x8, u8x32};

use crate::noise::lanes::{Side, code_tables, load, look_up, mix, widen};
use crate::noise::perlin::fudge_y;
use crate::noise::stack::Layer;
use crate::volume::Volume;

pub const SIDE: usize = 16;
const LANES: usize = 8;
const GROUPS: usize = SIDE / LANES;
const BOTH_SIDES: usize = 2 * SIDE;

type Codes = [u8; BOTH_SIDES];

struct Along {
    floors: Codes,
    relatives: [f32; SIDE],
    alphas: [f32; SIDE],
}

pub(super) struct Slope {
    pub(super) floor: u8,
    pub(super) heights: [f32; 2],
    pub(super) alpha: f32,
}

impl Along {
    fn of(layer: &Layer, volume: &Volume) -> Along {
        let sides: [Side; SIDE] = std::array::from_fn(|z| Side::at(volume.block_z(z as i32), layer.frequency, layer.noise.offset_z));
        let floors = std::array::from_fn(|at| sides[at % SIDE].floor.wrapping_add((at / SIDE) as u8));
        Along { floors, relatives: sides.map(|side| side.relative), alphas: sides.map(|side| side.alpha) }
    }
}

impl Slope {
    pub(super) fn of(layer: &Layer) -> Slope {
        let noise = &layer.noise;
        let height = match layer.smear {
            None => noise.relative_y0,
            Some(fudge) => {
                let relative = noise.offset_y - f64::from(noise.floor_y0);
                (relative - fudge_y(0.0, relative, fudge)) as f32
            }
        };
        Slope { floor: noise.floor_y0 as u8, heights: [height, height - 1.0], alpha: noise.alpha_y0 }
    }
}

fearless_simd::kernel!(
    pub(super) fn add_layers(avx2: Avx2, layers: &[Layer], out: &mut [f32], volume: &Volume) {
        for layer in layers {
            let along = Along::of(layer, volume);
            let slope = Slope::of(layer);
            let tables = code_tables(avx2, &layer.noise);
            for (x, row) in out.as_chunks_mut::<SIDE>().0.iter_mut().enumerate() {
                let side = Side::at(volume.block_x(x as i32), layer.frequency, layer.noise.offset_x);
                add_row(avx2, (layer, &tables), row, side, &along, &slope);
            }
        }
    }
);

#[target_feature(enable = "avx2")]
#[inline]
fn add_row(avx2: Avx2, (layer, tables): (&Layer, &[__m256i; 8]), row: &mut [f32; SIDE], side: Side, along: &Along, slope: &Slope) {
    let all = f32::from_bits(u32::MAX);
    let across_slopes = _mm256_setr_ps(1.0, -1.0, 0.0, 0.0, 1.0, -1.0, 1.0, -1.0);
    let across_held = _mm256_setr_ps(all, all, 0.0, 0.0, all, all, all, all);
    let along_signs = _mm256_setr_ps(0.0, 0.0, 0.0, -0.0, 0.0, 0.0, -0.0, -0.0);
    let along_held = _mm256_setr_ps(0.0, 0.0, all, all, all, all, all, all);
    let up_slopes = _mm256_setr_ps(1.0, 1.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0);
    let across = [side.relative, side.relative - 1.0].map(|x| _mm256_and_ps(_mm256_mul_ps(_mm256_set1_ps(x), across_slopes), across_held));
    let heights = slope.heights.map(|height| _mm256_set1_ps(height));
    let (alpha_x, alpha_y, amplitude) = (_mm256_set1_ps(side.alpha), _mm256_set1_ps(slope.alpha), _mm256_set1_ps(layer.amplitude));
    let floors: u8x32<Avx2> = u8x32::from_slice(avx2, &along.floors);
    let mut codes: [Codes; 4] = [[0; BOTH_SIDES]; 4];
    for (corner, codes) in codes.iter_mut().enumerate() {
        let (x_step, y_step) = (corner as u8 & 1, corner as u8 >> 1);
        let across = layer.noise.permute_byte(side.floor.wrapping_add(x_step));
        let row = layer.noise.permute_byte(across.wrapping_add(slope.floor).wrapping_add(y_step));
        let found = look_up(tables, _mm256_add_epi8(floors.into(), _mm256_set1_epi8(row as i8)));
        u8x32::<Avx2>::simd_from(avx2, found).store_slice(codes);
    }
    for group in 0..GROUPS {
        let from = group * LANES;
        let near = load(avx2, &along.relatives[from..from + LANES]);
        let depths = [near, _mm256_sub_ps(near, _mm256_set1_ps(1.0))];
        let corner = |x: usize, y: usize, z: usize| {
            let code = widen(&codes[x + y * 2], z * SIDE + from);
            let ahead = _mm256_and_ps(_mm256_xor_ps(depths[z], _mm256_permutevar8x32_ps(along_signs, code)), _mm256_permutevar8x32_ps(along_held, code));
            let flat = _mm256_add_ps(_mm256_permutevar8x32_ps(across[x], code), ahead);
            let up = _mm256_permutevar8x32_ps(up_slopes, _mm256_srli_epi32::<1>(code));
            _mm256_add_ps(flat, _mm256_mul_ps(up, heights[y]))
        };
        let near_side = mix(alpha_y, mix(alpha_x, corner(0, 0, 0), corner(1, 0, 0)), mix(alpha_x, corner(0, 1, 0), corner(1, 1, 0)));
        let far_side = mix(alpha_y, mix(alpha_x, corner(0, 0, 1), corner(1, 0, 1)), mix(alpha_x, corner(0, 1, 1), corner(1, 1, 1)));
        let value = mix(load(avx2, &along.alphas[from..from + LANES]), near_side, far_side);
        let sum = _mm256_add_ps(load(avx2, &row[from..from + LANES]), _mm256_mul_ps(amplitude, value));
        f32x8::<Avx2>::simd_from(avx2, sum).store_slice(&mut row[from..from + LANES]);
    }
}
