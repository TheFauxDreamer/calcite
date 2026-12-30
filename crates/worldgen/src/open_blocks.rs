use fearless_simd::prelude::*;
use fearless_simd::{Level, dispatch, f32x8};

pub(crate) const WORD_BITS: usize = 64;
const LANES: usize = 8;

pub(crate) struct OpenBlocks {
    words: Vec<u64>,
    per_column: usize,
}

impl OpenBlocks {
    pub(crate) fn all(columns: usize, size_y: usize) -> OpenBlocks {
        let per_column = size_y.div_ceil(WORD_BITS);
        OpenBlocks { words: vec![u64::MAX; per_column * columns], per_column }
    }

    pub(crate) fn below_density(density: &[f32], size_y: usize) -> OpenBlocks {
        let mut open = OpenBlocks::all(density.len() / size_y, size_y);
        let level = Level::new();
        dispatch!(level, simd => mark(simd, density, size_y, &mut open.words));
        open
    }

    pub(crate) fn close(&mut self, word: usize, closed: &[u64]) {
        for (words, closed) in self.words.chunks_exact_mut(self.per_column).zip(closed) {
            words[word] = !closed;
        }
    }

    pub(crate) fn replace(&mut self, word: usize, open: &OpenBlocks) {
        for (words, open) in self.words.chunks_exact_mut(self.per_column).zip(&open.words) {
            words[word] = *open;
        }
    }

    pub(crate) fn column(&self, column: usize) -> &[u64] {
        &self.words[column * self.per_column..][..self.per_column]
    }
}

#[inline(always)]
fn mark<S: Simd>(simd: S, density: &[f32], size_y: usize, words: &mut [u64]) {
    let zero = f32x8::splat(simd, 0.0);
    for (column, words) in density.chunks_exact(size_y).zip(words.chunks_exact_mut(size_y.div_ceil(WORD_BITS))) {
        for (word, densities) in words.iter_mut().zip(column.chunks(WORD_BITS)) {
            let mut solid = 0;
            let (groups, rest) = densities.as_chunks::<LANES>();
            for (group, lanes) in groups.iter().enumerate() {
                solid |= f32x8::from_slice(simd, lanes).simd_gt(zero).to_bitmask() << (group * LANES);
            }
            for (at, &density) in rest.iter().enumerate() {
                solid |= u64::from(density > 0.0) << (groups.len() * LANES + at);
            }
            *word = !solid;
        }
    }
}

pub(crate) fn highest_set(words: &[u64], below: usize, flip: u64) -> Option<usize> {
    if below == 0 {
        return None;
    }
    let last = below - 1;
    let mut at = last / WORD_BITS;
    let mut word = (words[at] ^ flip) & (u64::MAX >> (WORD_BITS - 1 - last % WORD_BITS));
    loop {
        if word != 0 {
            return Some(at * WORD_BITS + WORD_BITS - 1 - word.leading_zeros() as usize);
        }
        at = at.checked_sub(1)?;
        word = words[at] ^ flip;
    }
}
