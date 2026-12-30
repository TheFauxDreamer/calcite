use std::cell::OnceCell;

use calcite_rows::locate;

use crate::biome::Biome;
use crate::block_biomes::BlockBiomes;
use crate::chunk::{ChunkBiomeView, SECTION_BLOCKS};

const LAYER: usize = 256;
const SIDE: i32 = 16;

type Borders = [u16; LAYER];

pub(crate) struct BiomeColumns {
    view: ChunkBiomeView,
    borders: Vec<OnceCell<Box<Borders>>>,
}

impl BiomeColumns {
    pub(crate) fn new(view: ChunkBiomeView) -> BiomeColumns {
        let borders = view.sections().iter().map(|_| OnceCell::new()).collect();
        BiomeColumns { view, borders }
    }

    pub(crate) fn run_below(&self, [x, y, z]: [i32; 3], lowest: i32) -> (Biome, i32) {
        let sections = self.view.sections();
        let min_y = self.view.min_y();
        let column = ((z & 15) << 4 | x & 15) as usize;
        let biome = self.view.biome(x, y, z);
        let mut bottom = y.clamp(min_y, min_y + sections.len() as i32 * SIDE - 1);
        loop {
            let section = ((bottom - min_y) >> 4) as usize;
            let within = bottom & 15;
            let found = self.borders(section, &sections[section]).map_or(0, |borders| borders[column] & (2u32 << within).wrapping_sub(1) as u16);
            if found != 0 {
                return (biome, bottom - within + found.ilog2() as i32);
            }
            bottom -= within;
            if bottom == min_y {
                return (biome, i32::MIN);
            }
            if bottom <= lowest || self.view.biome(x, bottom - 1, z) != biome {
                return (biome, bottom);
            }
            bottom -= 1;
        }
    }

    fn borders(&self, section: usize, biomes: &BlockBiomes) -> Option<&Borders> {
        (biomes.bits() > 0).then(|| &**self.borders[section].get_or_init(|| Box::new(borders(biomes))))
    }
}

fn borders(biomes: &BlockBiomes) -> Borders {
    let mut borders = [0; LAYER];
    let (bits, words) = (usize::from(biomes.bits()), biomes.words());
    let in_word = u64::BITS as usize / bits;
    if !bits.is_power_of_two() || in_word * bits != u64::BITS as usize || in_word > LAYER {
        let id = |index: usize| {
            let (word, shift) = locate(biomes.bits(), index);
            words[word] >> shift & ((1 << bits) - 1)
        };
        for index in LAYER..SECTION_BLOCKS {
            borders[index % LAYER] |= u16::from(id(index) != id(index - LAYER)) << (index / LAYER);
        }
        return borders;
    }
    let lowest_bits = u64::MAX / ((1 << bits) - 1);
    let in_layer = LAYER / in_word;
    for at in in_layer..words.len() {
        let mut changed = words[at] ^ words[at - in_layer];
        let mut fold = bits / 2;
        while fold > 0 {
            changed |= changed >> fold;
            fold /= 2;
        }
        changed &= lowest_bits;
        while changed != 0 {
            let column = at % in_layer * in_word + changed.trailing_zeros() as usize / bits;
            borders[column] |= 1 << (at / in_layer);
            changed &= changed - 1;
        }
    }
    borders
}

#[cfg(test)]
mod tests {
    use calcite_random::{LegacyRandom, RandomSource};

    use super::*;

    #[test]
    fn borders_are_where_the_biome_changes() {
        let mut random = LegacyRandom::new(9);
        for bits in 1..=6u8 {
            let palette: Vec<Biome> = (0..1 << bits).map(|id| id as Biome).collect();
            let mut wanted = vec![0 as Biome; SECTION_BLOCKS];
            for index in 0..SECTION_BLOCKS {
                let repeats = index >= LAYER && random.next_int_bounded(8) != 0;
                wanted[index] = if repeats { wanted[index - LAYER] } else { random.next_int_bounded(1 << bits) as Biome };
            }
            let found = borders(&BlockBiomes::loaded(palette, bits, |index| wanted[index]));
            for index in 0..SECTION_BLOCKS {
                let changes = index >= LAYER && wanted[index] != wanted[index - LAYER];
                assert_eq!(found[index % LAYER] >> (index / LAYER) & 1 != 0, changes, "{bits} bits at {index}");
            }
        }
    }
}
