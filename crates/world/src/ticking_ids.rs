use calcite_data::BlockState;
use calcite_rows::cells_with;

use crate::chunk::state;
use crate::conductors::Conductors;
use crate::container::{Container, Palette};

const CELLS_PER_LAYER: u64 = 0xFFFF;

#[derive(Clone, Copy, Default)]
pub(crate) struct TickingIds {
    pub(crate) cells: u64,
    pub(crate) layers: u16,
    ids: u16,
    pub(crate) conductors: Conductors,
}

impl TickingIds {
    pub(crate) fn of(blocks: &Container, ticking: bool) -> TickingIds {
        let ids = ids_of(blocks);
        let cells = if ticking { cells_of(blocks, ids) } else { 0 };
        TickingIds { ids, cells, layers: layers_of(blocks, ids, cells), conductors: Conductors::of(blocks) }
    }

    pub(crate) fn of_bytes(blocks: &Container, palette: &[BlockState], ids: &[u8; 4096], ticking: bool) -> TickingIds {
        let cells = if ticking { cells_of_bytes(palette, ids) } else { 0 };
        let found = TickingIds::of(blocks, false);
        TickingIds { cells, layers: layers_of(blocks, found.ids, cells), ..found }
    }

    pub(crate) fn placed(&mut self, blocks: &Container, bits_before: u8, index: usize, placed: BlockState) {
        self.learn(blocks, bits_before, index, placed);
        if placed.is_randomly_ticking() {
            self.cells |= 1 << cell_of(index);
            self.layers |= 1 << layer_of(index);
        }
    }

    pub(crate) fn layer_placed(&mut self, blocks: &Container, bits_before: u8, y: usize, placed: BlockState) {
        self.learn(blocks, bits_before, y << 8, placed);
        if placed.is_randomly_ticking() {
            self.cells |= CELLS_PER_LAYER << cell_of(y << 8);
            self.layers |= 1 << y;
        }
    }

    pub(crate) fn forget_spots(&mut self) {
        self.cells = 0;
        self.layers = 0;
    }

    fn learn(&mut self, blocks: &Container, bits_before: u8, index: usize, placed: BlockState) {
        if blocks.bits() != bits_before {
            self.ids = ids_of(blocks);
            self.conductors = Conductors::of(blocks);
            return;
        }
        if matches!(blocks.palette(), Palette::Global) {
            return;
        }
        let id = blocks.id_at(index);
        self.conductors.learn(id, placed);
        if placed.is_randomly_ticking() {
            self.ids |= 1u16.checked_shl(id).unwrap_or(0);
        }
    }

    #[inline]
    pub(crate) fn may_tick(self, id: u32) -> bool {
        may_tick(self.ids, id)
    }
}

pub fn cell_of(index: usize) -> usize {
    (index >> 10 & 3) << 4 | (index >> 6 & 3) << 2 | (index >> 2 & 3)
}

fn layer_of(index: usize) -> usize {
    index >> 8 & 15
}

#[inline]
fn may_tick(ids: u16, id: u32) -> bool {
    id >= u16::BITS || ids >> id & 1 != 0
}

fn ticks_at(blocks: &Container, ids: u16, index: usize) -> bool {
    let id = blocks.id_at(index);
    match blocks.palette() {
        Palette::Indirect(entries) if id >= u16::BITS => entries.get(id as usize).is_some_and(|value| state(value).is_randomly_ticking()),
        Palette::Indirect(_) | Palette::Single(_) => may_tick(ids, id),
        Palette::Global => state(id).is_randomly_ticking(),
    }
}

fn layers_of(blocks: &Container, ids: u16, cells: u64) -> u16 {
    let ticks = |index: usize| cells >> cell_of(index) & 1 != 0 && ticks_at(blocks, ids, index);
    let near = |layer: usize| cells >> cell_of(layer << 8) & CELLS_PER_LAYER != 0;
    (0..16).filter(|&layer| near(layer) && (0..256).any(|at| ticks(layer << 8 | at))).fold(0, |layers, layer| layers | 1 << layer)
}

fn ids_of(blocks: &Container) -> u16 {
    match blocks.palette() {
        Palette::Single(value) => u16::from(state(value).is_randomly_ticking()),
        Palette::Indirect(entries) => entries
            .iter()
            .take(u16::BITS as usize)
            .enumerate()
            .fold(0, |ids, (id, value)| ids | u16::from(state(value).is_randomly_ticking()) << id),
        Palette::Global => u16::MAX,
    }
}

fn cells_of(blocks: &Container, ids: u16) -> u64 {
    if matches!(blocks.palette(), Palette::Single(_)) {
        return u64::MAX;
    }
    (0..64 * 64).filter(|&index| ticks_at(blocks, ids, index)).fold(0, |cells, index| cells | 1 << cell_of(index))
}

fn cells_of_bytes(palette: &[BlockState], ids: &[u8; 4096]) -> u64 {
    let ticking: Vec<u8> = palette.iter().enumerate().filter(|(_, block)| block.is_randomly_ticking()).map(|(id, _)| id as u8).collect();
    cells_with(ids, &ticking)
}

#[cfg(test)]
mod tests {
    use calcite_data::{Block, BlockState};

    use super::cell_of;
    use crate::chunk::Section;
    use crate::container::Container;

    fn ticking_cells(section: &Section) -> u64 {
        (0..4096).filter(|&index| section.randomly_ticking_block(index).is_some()).fold(0, |cells, index| cells | 1 << cell_of(index))
    }

    fn ticking_layers(section: &Section) -> u16 {
        (0..4096).filter(|&index| section.randomly_ticking_block(index).is_some()).fold(0, |layers, index| layers | 1 << (index >> 8))
    }

    fn named(name: &str) -> BlockState {
        Block::from_name(name).expect("a vanilla block").default_state()
    }

    #[test]
    fn every_ticking_block_keeps_its_cell() {
        let mut section = Section::new(Container::single(0), Container::single(0));
        let (stone, grass, lava) = (named("minecraft:stone"), named("minecraft:grass_block"), named("minecraft:lava"));
        section.fill_layer(3, stone);
        section.set_block([5, 3, 9], grass);
        assert_eq!(section.ticking_cells(), ticking_cells(&section));
        for id in 0..40 {
            section.set_block([id as usize % 16, 8, id as usize / 16], BlockState::from_id(id * 7 + 1).expect("a state"));
        }
        section.set_block([15, 15, 15], lava);
        section.fill_layer(12, grass);
        let live = ticking_cells(&section);
        assert_eq!(section.ticking_cells() & live, live);
        let layers = ticking_layers(&section);
        assert_eq!(section.ticking_layers() & layers, layers);
        let blocks = section.blocks.clone();
        section.replace_blocks(blocks);
        assert_eq!(section.ticking_cells(), live);
        assert_eq!(section.ticking_layers(), layers);
    }

    #[test]
    fn bytes_make_the_same_section_as_the_ids_one_by_one() {
        let palette: Vec<BlockState> = ["minecraft:stone", "minecraft:grass_block", "minecraft:lava", "minecraft:ice", "minecraft:dirt"].into_iter().map(named).collect();
        for bits in [4, 5] {
            let ids: [u8; 4096] = std::array::from_fn(|index| if (index >> 8) % 3 == 0 { (index * 7 % 5) as u8 } else { 0 });
            let mut packed = Section::new(Container::single(0), Container::single(0));
            packed.replace_blocks_narrow(&palette, &ids, bits);
            for (index, &id) in ids.iter().enumerate() {
                assert_eq!(packed.blocks.get(index), u32::from(palette[usize::from(id)].id()));
            }
            assert_eq!(packed.ticking_cells(), ticking_cells(&packed));
            assert_eq!(packed.ticking_layers(), ticking_layers(&packed));
            let mut plain = packed.clone();
            plain.replace_blocks(packed.blocks.clone());
            assert_eq!((plain.ticking_blocks, plain.ticking_fluids, plain.non_air), (packed.ticking_blocks, packed.ticking_fluids, packed.non_air));
        }
    }

    #[test]
    fn a_section_without_ticking_blocks_forgets_its_cells() {
        let mut section = Section::new(Container::single(0), Container::single(0));
        section.set_block([1, 2, 3], named("minecraft:grass_block"));
        section.set_block([1, 2, 3], named("minecraft:dirt"));
        assert_eq!(section.ticking_cells(), 0);
        assert_eq!(section.ticking_layers(), 0);
    }
}
