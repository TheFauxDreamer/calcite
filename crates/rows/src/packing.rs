use fearless_simd::{Level, dispatch};

const GROUP: usize = 8;
const BATCH: usize = 8;
const RECIPROCAL_SHIFT: u32 = 32;
const BYTE_PAIRS: u64 = 0x00FF_00FF_00FF_00FF;
const SHORT_PAIRS: u64 = 0x0000_FFFF_0000_FFFF;
const LOW_HALF: u64 = 0xFFFF_FFFF;
static RECIPROCALS: [u64; 65] = reciprocals();
static PER_LONG: [usize; 65] = per_long();

const fn per_long() -> [usize; 65] {
    let mut table = [0; 65];
    let mut bits = 1;
    while bits <= 64 {
        table[bits] = 64 / bits;
        bits += 1;
    }
    table
}

const fn reciprocals() -> [u64; 65] {
    let mut table = [0; 65];
    let mut bits = 1;
    while bits <= 64 {
        table[bits] = (1u64 << RECIPROCAL_SHIFT).div_ceil(64 / bits as u64);
        bits += 1;
    }
    table
}

#[inline(always)]
pub fn locate(bits: u8, index: usize) -> (usize, usize) {
    let width = usize::from(bits);
    let long = ((index as u64 * RECIPROCALS[width]) >> RECIPROCAL_SHIFT) as usize;
    (long, (index - long * PER_LONG[width]) * width)
}

pub fn pack_bytes(ids: &[u8], bits: u8, words: &mut [u64]) {
    dispatch!(Level::new(), _ => pack_batches(ids, usize::from(bits), words));
}

#[inline(always)]
fn pack_batches(ids: &[u8], width: usize, words: &mut [u64]) {
    let per_long = PER_LONG[width];
    for (batch, words) in words.chunks_mut(BATCH).enumerate() {
        let mut packed = [0; BATCH];
        for from in (0..per_long).step_by(GROUP) {
            let kept = u64::MAX >> (u64::BITS as usize - (per_long - from).min(GROUP) * 8);
            let groups: [u64; BATCH] = std::array::from_fn(|lane| group_at(ids, (batch * BATCH + lane) * per_long + from));
            for (packed, group) in packed.iter_mut().zip(groups) {
                *packed |= joined(group & kept, width) << (from * width);
            }
        }
        words.copy_from_slice(&packed[..words.len()]);
    }
}

#[inline(always)]
fn group_at(ids: &[u8], from: usize) -> u64 {
    if let Some((group, _)) = ids.get(from..).and_then(<[u8]>::split_first_chunk) {
        return u64::from_le_bytes(*group);
    }
    let mut last = [0; GROUP];
    let rest = ids.get(from..).unwrap_or_default();
    last[..rest.len()].copy_from_slice(rest);
    u64::from_le_bytes(last)
}

#[inline(always)]
fn joined(bytes: u64, width: usize) -> u64 {
    let pairs = bytes & BYTE_PAIRS | bytes >> (8 - width) & BYTE_PAIRS << width;
    let quads = pairs & SHORT_PAIRS | pairs >> (16 - 2 * width) & SHORT_PAIRS << (2 * width);
    quads & LOW_HALF | quads >> (32 - 4 * width) & LOW_HALF << (4 * width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_bytes_are_found_where_they_were_put() {
        for bits in 1..=8 {
            let ids: Vec<u8> = (0..4096).map(|index| (index * 31 % (1 << bits)) as u8).collect();
            let mut words = vec![0; ids.len().div_ceil(64 / usize::from(bits))];
            pack_bytes(&ids, bits, &mut words);
            for (index, &id) in ids.iter().enumerate() {
                let (long, shift) = locate(bits, index);
                assert_eq!((words[long] >> shift & ((1 << bits) - 1)) as u8, id, "{bits} bits at {index}");
            }
        }
    }
}
