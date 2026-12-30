use calcite_data::BlockState;

use crate::chunk::{Chunk, HeightmapKind, Section, state};
use crate::container::Palette;

const LAYER_BITS: usize = 8;

impl Section {
    pub fn uniform_layer(&self, y: usize) -> Option<BlockState> {
        self.blocks.uniform_layer(y).then(|| state(self.blocks.get(y << LAYER_BITS)))
    }
}

impl Chunk {
    pub fn uniform_height(&self, kind: HeightmapKind) -> Option<i32> {
        self.height_packing().is_uniform(self.heightmap(kind)).then(|| self.height(kind, 0, 0))
    }

    pub fn uniform_biome(&self) -> Option<u32> {
        let mut biomes = self.sections.iter().map(|section| match section.biomes.palette() {
            Palette::Single(biome) => Some(biome),
            Palette::Indirect(_) | Palette::Global => None,
        });
        let first = biomes.next()??;
        biomes.all(|biome| biome == Some(first)).then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use calcite_data::BlockState;
    use calcite_random::{LegacyRandom, RandomSource};

    use crate::chunk::{Section, state};
    use crate::container::Container;
    use crate::height_packing::HeightPacking;

    fn check(section: &Section) -> usize {
        (0..16)
            .filter(|&y| {
                let states: Vec<BlockState> = (0..256).map(|at| state(section.blocks.get(y << 8 | at))).collect();
                let uniform = states.iter().all(|state| *state == states[0]).then_some(states[0]);
                assert_eq!(section.uniform_layer(y), uniform);
                let mut read = [0; 256];
                section.blocks.read_layer(y, &mut read);
                assert!((0..256).all(|at| section.blocks.row(y << 4 | at >> 4).get(at & 15) == read[at]));
                assert!(states.iter().zip(read).all(|(state, id)| u32::from(state.id()) == id));
                uniform.is_some()
            })
            .count()
    }

    #[test]
    fn a_uniform_layer_holds_one_state() {
        let mut section = Section::new(Container::single(1), Container::single(0));
        assert_eq!(check(&section), 16);
        let mut random = LegacyRandom::new(11);
        for step in 0..40u16 {
            let layer = random.next_int_bounded(16) as usize;
            section.fill_layer(layer, BlockState::from_id(step % 23).expect("a state"));
            check(&section);
            section.set_block([random.next_int_bounded(16) as usize, layer, random.next_int_bounded(16) as usize], BlockState::from_id(9).expect("a state"));
            check(&section);
            section.blocks.compact();
            check(&section);
        }
    }

    #[test]
    fn uniform_heights_are_told_apart() {
        let packing = HeightPacking::for_sections(24);
        for value in [0, 1, 4, 200, 384] {
            let mut longs = vec![0; packing.longs()];
            (0..256).for_each(|column| packing.set(&mut longs, column, value));
            assert!(packing.is_uniform(&longs));
            for column in [0, 1, 6, 7, 128, 251, 252, 255] {
                packing.set(&mut longs, column, value ^ 1);
                assert!(!packing.is_uniform(&longs));
                packing.set(&mut longs, column, value);
            }
        }
        assert!(!packing.is_uniform(&[]));
    }
}
