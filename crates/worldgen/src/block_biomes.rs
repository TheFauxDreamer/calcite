use std::sync::Arc;

use calcite_rows::{locate, pack_bytes};

use crate::biome::Biome;
use crate::chunk::{SECTION_BLOCKS, block_index};

#[derive(Clone)]
pub struct BlockBiomes {
    palette: Arc<[Biome]>,
    bits: u8,
    words: Option<Arc<[u64]>>,
}

impl BlockBiomes {
    pub fn uniform(biome: Biome) -> BlockBiomes {
        BlockBiomes { palette: Arc::from([biome]), bits: 0, words: None }
    }

    pub fn sized(initial: Biome, bits: u8) -> BlockBiomes {
        BlockBiomes { palette: Arc::from([initial]), bits, words: (bits > 0).then(|| std::iter::repeat_n(0, long_count(bits)).collect()) }
    }

    pub fn from_packed(palette: Vec<Biome>, bits: u8, data: &[u64]) -> BlockBiomes {
        let words = (bits > 0).then(|| {
            assert!(data.len() >= long_count(bits), "a section's biomes have a word for every block");
            Arc::from(&data[..long_count(bits)])
        });
        BlockBiomes { palette: palette.into(), bits, words }
    }

    pub fn loaded(palette: Vec<Biome>, bits: u8, biome: impl Fn(usize) -> Biome) -> BlockBiomes {
        assert!(palette.len() <= 1 << bits, "a section's biome palette fits its ids");
        if bits == 0 {
            return BlockBiomes { palette: palette.into(), bits, words: None };
        }
        let mut words = vec![0; long_count(bits)];
        let mut last = (palette[0], 0);
        for index in 0..SECTION_BLOCKS {
            let wanted = biome(index);
            if wanted != last.0 {
                let id = palette.iter().position(|&known| known == wanted).expect("a loaded section's palette holds its biomes");
                last = (wanted, id as u64);
            }
            let (long, shift) = locate(bits, index);
            words[long] |= last.1 << shift;
        }
        BlockBiomes { palette: palette.into(), bits, words: Some(words.into()) }
    }

    pub fn palette(&self) -> &[Biome] {
        &self.palette
    }

    pub fn bits(&self) -> u8 {
        self.bits
    }

    pub fn words(&self) -> &[u64] {
        self.words.as_deref().unwrap_or(&[])
    }

    pub fn at(&self, index: usize) -> Biome {
        let Some(words) = &self.words else {
            return self.palette[0];
        };
        let (long, shift) = locate(self.bits, index);
        let id = (words[long] >> shift & ((1 << self.bits) - 1)) as usize;
        self.palette[id.min(self.palette.len() - 1)]
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> Biome {
        self.at(block_index(x, y, z))
    }

    pub(crate) fn builder(initial: Biome, bits: u8) -> BlockBiomesBuilder {
        let mut palette = Vec::with_capacity(1 << bits.min(6));
        palette.push(initial);
        BlockBiomesBuilder { palette, bits, ids: [0; SECTION_BLOCKS] }
    }
}

pub(crate) struct BlockBiomesBuilder {
    palette: Vec<Biome>,
    bits: u8,
    ids: [u8; SECTION_BLOCKS],
}

impl BlockBiomesBuilder {
    #[inline]
    pub(crate) fn registered(&self, biome: Biome) -> Option<u8> {
        self.palette.iter().position(|&known| known == biome).map(|id| id as u8)
    }

    #[inline]
    pub(crate) fn register(&mut self, biome: Biome) -> u8 {
        if let Some(id) = self.registered(biome) {
            return id;
        }
        assert!(self.palette.len() < 1 << self.bits, "a sized biome section holds every biome it is given");
        self.palette.push(biome);
        (self.palette.len() - 1) as u8
    }

    #[inline(always)]
    pub(crate) fn row(&mut self, [from, to]: [i32; 2], y: i32, z: i32) -> &mut [u8] {
        &mut self.ids[block_index(from, y, z)..=block_index(to, y, z)]
    }

    pub(crate) fn fill_untouched(&mut self, from: [i32; 3], to: [i32; 3], id: u8) {
        if id == 0 {
            return;
        }
        for y in from[1]..=to[1] {
            for z in from[2]..=to[2] {
                self.row([from[0], to[0]], y, z).fill(id);
            }
        }
    }

    pub(crate) fn finish(self) -> BlockBiomes {
        let words = (self.bits > 0).then(|| {
            let mut words: Arc<[u64]> = std::iter::repeat_n(0, long_count(self.bits)).collect();
            pack_bytes(&self.ids, self.bits, Arc::get_mut(&mut words).expect("new words are not shared"));
            words
        });
        BlockBiomes { palette: self.palette.into(), bits: self.bits, words }
    }
}

fn long_count(bits: u8) -> usize {
    SECTION_BLOCKS.div_ceil(64 / usize::from(bits))
}
