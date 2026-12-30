use fearless_simd::{Level, dispatch};

const BLOCKS: usize = 4096;
const BLOCK_WORDS: usize = BLOCKS / 64;
const KINDS: usize = 256;
const COUNTED_AT_ONCE: usize = 128;
const LAYER: usize = 256;
const CELL_LAYERS: usize = 1024;
const ROW: usize = 16;
const CELL_SIDE: usize = 4;
const BATCH: usize = 8;
const MOST_STEPS: usize = 5;
static GATHERS: [Gather; 9] = gathers();

pub type BlockBits = [u64; BLOCK_WORDS];

#[derive(Clone, Copy)]
struct Gather {
    steps: usize,
    shifts: [u32; MOST_STEPS],
    kept: [u64; MOST_STEPS],
    lowest: u64,
}

const fn repeated(run: u32, spacing: u32, times: u32) -> u64 {
    let mut found = 0;
    let mut time = 0;
    while time < times {
        found |= ((1 << run) - 1) << (time * spacing);
        time += 1;
    }
    found
}

const fn gathers() -> [Gather; 9] {
    let mut all = [Gather { steps: 0, shifts: [0; MOST_STEPS], kept: [0; MOST_STEPS], lowest: u64::MAX }; 9];
    let mut bits = 2;
    while bits < 9 {
        let per_long = u64::BITS / bits;
        let gather = &mut all[bits as usize];
        gather.lowest = repeated(1, bits, per_long);
        while (1 << gather.steps) < per_long {
            let step = gather.steps as u32;
            let (group, spacing) = (2 << step, bits << (step + 1));
            let whole = per_long / group;
            let left = per_long % group;
            gather.shifts[gather.steps] = (bits - 1) << step;
            gather.kept[gather.steps] = repeated(group, spacing, whole) | if left == 0 { 0 } else { repeated(left, 1, 1) << (whole * spacing) };
            gather.steps += 1;
        }
        bits += 1;
    }
    all
}

pub fn occurrences(ids: &[u8; BLOCKS], kinds: usize) -> [u16; KINDS] {
    let mut found = [0; KINDS];
    dispatch!(Level::new(), _ => count_kinds(ids, &mut found[..kinds]));
    found
}

#[inline(always)]
fn count_kinds(ids: &[u8; BLOCKS], found: &mut [u16]) {
    let mut left = BLOCKS as u16;
    for (kind, found) in found.iter_mut().enumerate() {
        if left == 0 {
            return;
        }
        for ids in ids.as_chunks::<COUNTED_AT_ONCE>().0 {
            *found += u16::from(ids.iter().fold(0u8, |count, &id| count + u8::from(id == kind as u8)));
        }
        left -= *found;
    }
}

pub fn cells_with(ids: &[u8; BLOCKS], wanted: &[u8]) -> u64 {
    dispatch!(Level::new(), _ => mark_cells(ids, wanted))
}

#[inline(always)]
fn mark_cells(ids: &[u8; BLOCKS], wanted: &[u8]) -> u64 {
    let mut cells = 0;
    for (cell_y, layers) in ids.as_chunks::<CELL_LAYERS>().0.iter().enumerate() {
        let mut seen = [0u8; LAYER];
        for &wanted in wanted {
            for layer in layers.as_chunks::<LAYER>().0 {
                for (seen, &id) in seen.iter_mut().zip(layer) {
                    *seen |= u8::from(id == wanted);
                }
            }
        }
        for (cell_z, rows) in seen.as_chunks::<{ ROW * CELL_SIDE }>().0.iter().enumerate() {
            let row = rows.as_chunks::<ROW>().0.iter().fold(0, |row, &next| row | u128::from_le_bytes(next));
            for (cell_x, &seen) in row.to_le_bytes().as_chunks::<CELL_SIDE>().0.iter().enumerate() {
                cells |= u64::from(u32::from_le_bytes(seen) != 0) << (cell_y << 4 | cell_z << 2 | cell_x);
            }
        }
    }
    cells
}

pub fn blocks_with(words: &[u64], bits: u8, wanted: &[u16]) -> BlockBits {
    let mut found = [0; BLOCK_WORDS];
    if wanted.is_empty() {
        return found;
    }
    dispatch!(Level::new(), _ => find_blocks(words, u32::from(bits), wanted, &mut found));
    found
}

#[inline(always)]
fn find_blocks(words: &[u64], bits: u32, wanted: &[u16], found: &mut BlockBits) {
    let gather = &GATHERS[bits as usize];
    let per_long = (u64::BITS / bits) as usize;
    let highest = gather.lowest << (bits - 1);
    let below_highest = highest - gather.lowest;
    for (batch, words) in words.chunks(BATCH).enumerate() {
        let mut long = [0u64; BATCH];
        long[..words.len()].copy_from_slice(words);
        let mut hits = [0u64; BATCH];
        for &wanted in wanted {
            let pattern = gather.lowest * u64::from(wanted);
            for (hits, long) in hits.iter_mut().zip(&long) {
                let difference = long ^ pattern;
                *hits |= !(((difference & below_highest) + below_highest) | difference) & highest;
            }
        }
        for hits in &mut hits {
            *hits >>= bits - 1;
        }
        for step in 0..gather.steps {
            let (shift, kept) = (gather.shifts[step], gather.kept[step]);
            for hits in &mut hits {
                *hits = (*hits | *hits >> shift) & kept;
            }
        }
        for (lane, &hits) in hits[..words.len()].iter().enumerate() {
            let at = (batch * BATCH + lane) * per_long;
            let Some(word) = found.get_mut(at / 64) else {
                return;
            };
            let shift = at % 64;
            *word |= hits << shift;
            if shift + per_long > 64
                && let Some(next) = found.get_mut(at / 64 + 1)
            {
                *next |= hits >> (64 - shift);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packing::pack_bytes;

    fn scattered(kinds: usize, seed: usize) -> [u8; BLOCKS] {
        std::array::from_fn(|index| (((index + seed).wrapping_mul(0x9E37_79B1) >> 13) % kinds) as u8)
    }

    #[test]
    fn packed_ids_are_found_in_every_width() {
        for bits in 1..=8u8 {
            let kinds = 1usize << bits;
            let ids = scattered(kinds, usize::from(bits));
            let mut words = vec![0; BLOCKS.div_ceil(64 / usize::from(bits))];
            pack_bytes(&ids, bits, &mut words);
            for wanted in [vec![], vec![0], vec![kinds as u16 - 1], vec![0, kinds as u16 / 2]] {
                let found = blocks_with(&words, bits, &wanted);
                for (index, &id) in ids.iter().enumerate() {
                    assert_eq!(found[index / 64] >> (index % 64) & 1 != 0, wanted.contains(&u16::from(id)), "{bits} bits, block {index}, looking for {wanted:?}");
                }
            }
        }
    }

    #[test]
    fn kinds_and_cells_are_counted_block_by_block() {
        for kinds in [1, 3, 17, 200] {
            let ids = scattered(kinds, kinds);
            let counted = occurrences(&ids, kinds);
            for (kind, &count) in counted.iter().enumerate() {
                assert_eq!(usize::from(count), ids.iter().filter(|&&id| usize::from(id) == kind).count());
            }
            let wanted = [0, kinds as u8 - 1];
            let cells = ids.iter().enumerate().filter(|(_, id)| wanted.contains(id)).fold(0u64, |cells, (index, _)| {
                cells | 1 << ((index >> 10 & 3) << 4 | (index >> 6 & 3) << 2 | (index >> 2 & 3))
            });
            assert_eq!(cells_with(&ids, &wanted), cells);
        }
    }
}
