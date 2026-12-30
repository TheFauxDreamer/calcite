use crate::container::ceil_log2;

const COLUMNS: usize = 256;
const SECTION_HEIGHT: usize = 16;

const RECIPROCAL_BITS: u32 = 16;
const WIDTHS: usize = 65;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeightPacking {
    bits: u32,
    per_long: u32,
    reciprocal: u32,
}

static PACKINGS: [HeightPacking; WIDTHS] = {
    let mut packings = [HeightPacking::of_width(1); WIDTHS];
    let mut bits = 1;
    while bits < WIDTHS {
        packings[bits] = HeightPacking::of_width(bits as u32);
        bits += 1;
    }
    packings
};

impl HeightPacking {
    const fn of_width(bits: u32) -> HeightPacking {
        let per_long = u64::BITS / bits;
        HeightPacking { bits, per_long, reciprocal: (1 << RECIPROCAL_BITS) / per_long + 1 }
    }

    #[inline]
    pub fn for_sections(sections: usize) -> HeightPacking {
        PACKINGS[usize::from(ceil_log2(sections * SECTION_HEIGHT + 1))]
    }

    pub fn longs(self) -> usize {
        COLUMNS.div_ceil(self.per_long as usize)
    }

    #[inline]
    fn place(self, column: usize) -> (usize, u32) {
        let column = column as u32;
        let long = column * self.reciprocal >> RECIPROCAL_BITS;
        (long as usize, (column - long * self.per_long) * self.bits)
    }

    #[inline]
    pub fn get(self, longs: &[u64], column: usize) -> u64 {
        let (long, shift) = self.place(column);
        longs.get(long).map_or(0, |long| long >> shift & self.mask())
    }

    pub fn set(self, longs: &mut [u64], column: usize, value: u64) {
        let (long, shift) = self.place(column);
        if let Some(long) = longs.get_mut(long) {
            *long = (*long & !(self.mask() << shift)) | ((value & self.mask()) << shift);
        }
    }

    pub fn is_uniform(self, longs: &[u64]) -> bool {
        if longs.len() < self.longs() {
            return false;
        }
        let value = self.get(longs, 0);
        let filled = |entries: usize| (0..entries).fold(0, |word, entry| word | value << (entry * self.bits as usize));
        let per_long = self.per_long as usize;
        let (whole, rest) = (filled(per_long), COLUMNS % per_long);
        longs[..COLUMNS / per_long].iter().all(|&long| long == whole) && (rest == 0 || longs[COLUMNS / per_long] == filled(rest))
    }

    fn mask(self) -> u64 {
        (1 << self.bits) - 1
    }
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, PACKINGS};

    #[test]
    fn every_column_has_the_place_division_gives() {
        for packing in &PACKINGS[1..] {
            for column in 0..COLUMNS {
                let per_long = 64 / packing.bits as usize;
                assert_eq!(packing.place(column), (column / per_long, (column % per_long) as u32 * packing.bits));
            }
        }
    }
}
