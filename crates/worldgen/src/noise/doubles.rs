use std::arch::x86_64::{
    __m256d, _CMP_GE_OQ, _CMP_LT_OQ, _mm256_add_pd, _mm256_and_pd, _mm256_blendv_pd, _mm256_cmp_pd, _mm256_cvtpd_ps, _mm256_cvttpd_epi32, _mm256_div_pd, _mm256_floor_pd,
    _mm256_movemask_pd, _mm256_mul_pd, _mm256_set1_pd, _mm256_setzero_pd, _mm256_sub_pd,
};

use fearless_simd::prelude::*;
use fearless_simd::{Avx2, f32x4, f64x4, i32x4};

use crate::noise::gradient::{HALF_ROUND_OFF, ROUND_OFF};

pub const WIDTH: usize = 4;
const ALL: i32 = 0b1111;

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn wrapped(values: __m256d) -> __m256d {
    let above = _mm256_cmp_pd::<_CMP_GE_OQ>(values, _mm256_set1_pd(-HALF_ROUND_OFF));
    let below = _mm256_cmp_pd::<_CMP_LT_OQ>(values, _mm256_set1_pd(HALF_ROUND_OFF));
    let inside = _mm256_and_pd(above, below);
    if _mm256_movemask_pd(inside) == ALL {
        return values;
    }
    let turns = _mm256_floor_pd(_mm256_add_pd(_mm256_div_pd(values, _mm256_set1_pd(ROUND_OFF)), _mm256_set1_pd(0.5)));
    let turned = _mm256_sub_pd(values, _mm256_mul_pd(turns, _mm256_set1_pd(ROUND_OFF)));
    _mm256_blendv_pd(turned, values, inside)
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn floored(values: __m256d) -> __m256d {
    _mm256_add_pd(_mm256_floor_pd(values), _mm256_setzero_pd())
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn store_bytes(avx2: Avx2, floors: __m256d, bytes: &mut [u8]) {
    let mut whole = [0; WIDTH];
    i32x4::<Avx2>::simd_from(avx2, _mm256_cvttpd_epi32(floors)).store_slice(&mut whole);
    for (byte, whole) in bytes.iter_mut().zip(whole) {
        *byte = whole as u8;
    }
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn store_singles(avx2: Avx2, values: __m256d, singles: &mut [f32]) {
    f32x4::<Avx2>::simd_from(avx2, _mm256_cvtpd_ps(values)).store_slice(singles);
}

#[target_feature(enable = "avx2")]
#[inline]
pub(super) fn load_doubles(avx2: Avx2, values: &[f64; WIDTH]) -> __m256d {
    f64x4::<Avx2>::from_slice(avx2, values).into()
}
