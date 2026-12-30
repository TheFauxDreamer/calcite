use crate::passage::CELL_WORDS;

pub(crate) struct Cells {
    pub(crate) words: [u64; CELL_WORDS],
    pub(crate) filled: u64,
}

impl Cells {
    pub(crate) const NONE: Cells = Cells { words: [0; CELL_WORDS], filled: 0 };

    #[inline(always)]
    pub(crate) fn add(&mut self, word: usize, cells: u64) {
        self.words[word] |= cells;
        self.filled |= 1 << word;
    }

    pub(crate) fn clear(&mut self) {
        for word in set_bits(self.filled) {
            self.words[word] = 0;
        }
        self.filled = 0;
    }
}

#[inline(always)]
pub(crate) fn set_bits(mut bits: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let bit = (bits != 0).then(|| bits.trailing_zeros() as usize);
        bits &= bits.wrapping_sub(1);
        bit
    })
}

#[inline(always)]
pub(crate) fn write_level(levels: &mut [u64; 4], cells: u64, level: u8) {
    for (plane, bits) in levels.iter_mut().enumerate() {
        *bits = if level >> plane & 1 != 0 { *bits | cells } else { *bits & !cells };
    }
}

#[inline(always)]
pub(crate) fn at_least(levels: &[u64; 4], level: u8) -> u64 {
    let (mut above, mut equal) = (0, u64::MAX);
    for (plane, bits) in levels.iter().enumerate().rev() {
        if level >> plane & 1 == 0 {
            above |= equal & bits;
            equal &= !bits;
        } else {
            equal &= bits;
        }
    }
    above | equal
}

#[inline(always)]
pub(crate) fn gather(nibbles: u64) -> u64 {
    let bits = nibbles & 0x1111_1111_1111_1111;
    let bits = (bits | bits >> 3) & 0x0303_0303_0303_0303;
    let bits = (bits | bits >> 6) & 0x000F_000F_000F_000F;
    let bits = (bits | bits >> 12) & 0x0000_00FF_0000_00FF;
    (bits | bits >> 24) & 0xFFFF
}

#[inline(always)]
pub(crate) fn scatter(bits: u64) -> u64 {
    let bits = (bits | bits << 24) & 0x0000_00FF_0000_00FF;
    let bits = (bits | bits << 12) & 0x000F_000F_000F_000F;
    let bits = (bits | bits << 6) & 0x0303_0303_0303_0303;
    (bits | bits << 3) & 0x1111_1111_1111_1111
}
