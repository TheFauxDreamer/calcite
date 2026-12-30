
use std::sync::atomic::{AtomicU64, Ordering};

use calcite_data::BlockState;
use calcite_lighting::{ChunkBlocks, Passage, Passages, passage};
use calcite_rows::blocks_with;
use calcite_world::{Chunk, Container, Palette, Section};

const WIDEST_BYTE: u8 = 8;

static REVISIONS: AtomicU64 = AtomicU64::new(0);

pub struct LightBlocks {
    min_section_y: i32,
    revision: u64,
    sections: Vec<Option<Container>>,
}

impl LightBlocks {
    pub fn from_chunk(chunk: &Chunk) -> LightBlocks {
        LightBlocks {
            min_section_y: chunk.min_y >> 4,
            revision: next_revision(),
            sections: chunk
                .sections
                .iter()
                .map(|section| (!section.has_only_air()).then(|| section.blocks.clone()))
                .collect(),
        }
    }

    pub(super) fn set_section(&mut self, index: usize, blocks: Option<Container>) {
        if let Some(slot) = self.sections.get_mut(index) {
            *slot = blocks;
            self.revision = next_revision();
        }
    }
}

impl ChunkBlocks for LightBlocks {
    #[inline(always)]
    fn min_section_y(&self) -> i32 {
        self.min_section_y
    }

    #[inline(always)]
    fn section_count(&self) -> usize {
        self.sections.len()
    }

    #[inline(always)]
    fn has_only_air(&self, section: usize) -> bool {
        self.sections[section].is_none()
    }

    #[inline(always)]
    fn block_state(&self, local_x: i32, y: i32, local_z: i32) -> BlockState {
        let index = (y >> 4) - self.min_section_y;
        if (index as u32) >= (self.sections.len() as u32) {
            return BlockState::AIR;
        }
        match &self.sections[index as usize] {
            None => BlockState::AIR,
            Some(blocks) => state(blocks.get(((((y & 15) << 4 | local_z) << 4) | local_x) as usize)),
        }
    }

    fn may_emit_light(&self, section: usize) -> bool {
        let Some(blocks) = &self.sections[section] else {
            return false;
        };
        match blocks.palette() {
            Palette::Single(id) => emits_light(id),
            Palette::Indirect(entries) => entries.iter().any(emits_light),
            Palette::Global => true,
        }
    }

    fn for_each_light_emitter(&self, section: usize, visit: impl FnMut(usize, BlockState)) {
        let Some(blocks) = &self.sections[section] else {
            return;
        };
        for_each_light_emitter_in(blocks, visit);
    }

    fn for_each_in_section(&self, section: usize, mut visit: impl FnMut(usize, BlockState)) {
        let Some(blocks) = &self.sections[section] else {
            for index in 0..4096 {
                visit(index, BlockState::AIR);
            }
            return;
        };
        for_each_in_container(blocks, visit);
    }

    fn section_blocks(&self, section: usize, out: &mut [u32; 4096]) -> Option<u32> {
        let Some(blocks) = &self.sections[section] else {
            return Some(u32::from(BlockState::AIR.id()));
        };
        if let Palette::Single(id) = blocks.palette() {
            return Some(id);
        }
        blocks.unpack_into(out);
        None
    }

    fn revision(&self) -> Option<u64> {
        Some(self.revision)
    }

    fn passages(&self, section: usize) -> Passages {
        self.sections[section].as_ref().map_or_else(|| Passages::all(Passage::Open), passages_of)
    }
}

fn next_revision() -> u64 {
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

fn passages_of(blocks: &Container) -> Passages {
    match blocks.palette() {
        Palette::Single(id) => Passages::all(passage(state(id))),
        Palette::Indirect(_) if blocks.bits() == 0 => Passages::all(passage(state(blocks.get(0)))),
        Palette::Indirect(entries) if blocks.bits() <= WIDEST_BYTE => {
            let (mut open, mut partial) = (Vec::new(), Vec::new());
            for (slot, id) in entries.iter().enumerate() {
                match passage(state(id)) {
                    Passage::Closed => {}
                    Passage::Open => open.push(slot as u16),
                    Passage::Partial => partial.push(slot as u16),
                }
            }
            blocks.with_words(|words| Passages { open: blocks_with(words, blocks.bits(), &open), partial: blocks_with(words, blocks.bits(), &partial) })
        }
        Palette::Indirect(_) | Palette::Global => {
            let mut found = Passages::all(Passage::Closed);
            for_each_in_container(blocks, |index, state| found.set(index, passage(state)));
            found
        }
    }
}

fn for_each_light_emitter_in(blocks: &Container, mut visit: impl FnMut(usize, BlockState)) {
    match blocks.palette() {
        Palette::Single(id) => {
            let block = state(id);
            if block.light().emission() != 0 {
                for index in 0..4096 {
                    visit(index, block);
                }
            }
        }
        Palette::Indirect(entries) if blocks.bits() <= WIDEST_BYTE => {
            let emitters: Vec<u16> = entries.iter().enumerate().filter(|&(_, id)| emits_light(id)).map(|(slot, _)| slot as u16).collect();
            if emitters.is_empty() || blocks.bits() == 0 {
                return;
            }
            let found = blocks.with_words(|words| blocks_with(words, blocks.bits(), &emitters));
            for (at, mut bits) in found.into_iter().enumerate() {
                while bits != 0 {
                    let index = at << 6 | bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    visit(index, state(blocks.get(index)));
                }
            }
        }
        _ => {
            let mut ids = [0u32; 4096];
            blocks.unpack_into(&mut ids);
            for (index, &id) in ids.iter().enumerate() {
                let block = state(id);
                if block.light().emission() != 0 {
                    visit(index, block);
                }
            }
        }
    }
}

fn for_each_in_container(blocks: &Container, mut visit: impl FnMut(usize, BlockState)) {
    if let Palette::Single(id) = blocks.palette() {
        let block = state(id);
        for index in 0..4096 {
            visit(index, block);
        }
        return;
    }
    let mut ids = [0u32; 4096];
    blocks.unpack_into(&mut ids);
    for (index, &id) in ids.iter().enumerate() {
        visit(index, state(id));
    }
}

#[derive(Clone, Copy)]
pub(super) struct ChunkView<'a> {
    min_y: i32,
    sections: &'a [Section],
}

impl<'a> ChunkView<'a> {
    pub(super) fn of(chunk: &'a Chunk) -> ChunkView<'a> {
        ChunkView { min_y: chunk.min_y, sections: &chunk.sections }
    }
}

impl ChunkBlocks for ChunkView<'_> {
    #[inline(always)]
    fn min_section_y(&self) -> i32 {
        self.min_y >> 4
    }

    #[inline(always)]
    fn section_count(&self) -> usize {
        self.sections.len()
    }

    #[inline(always)]
    fn has_only_air(&self, section: usize) -> bool {
        self.sections[section].has_only_air()
    }

    #[inline(always)]
    fn block_state(&self, local_x: i32, y: i32, local_z: i32) -> BlockState {
        let index = usize::try_from((y - self.min_y) >> 4).ok();
        match index.and_then(|index| self.sections.get(index)) {
            None => BlockState::AIR,
            Some(section) if section.has_only_air() => BlockState::AIR,
            Some(section) => state(section.blocks.get(((((y & 15) << 4 | local_z) << 4) | local_x) as usize)),
        }
    }

    fn may_emit_light(&self, section: usize) -> bool {
        match self.sections[section].blocks.palette() {
            Palette::Single(id) => emits_light(id),
            Palette::Indirect(entries) => entries.iter().any(emits_light),
            Palette::Global => true,
        }
    }

    fn for_each_light_emitter(&self, section: usize, visit: impl FnMut(usize, BlockState)) {
        for_each_light_emitter_in(&self.sections[section].blocks, visit);
    }

    fn for_each_in_section(&self, section: usize, visit: impl FnMut(usize, BlockState)) {
        for_each_in_container(&self.sections[section].blocks, visit);
    }

    fn section_blocks(&self, section: usize, out: &mut [u32; 4096]) -> Option<u32> {
        let blocks = &self.sections[section].blocks;
        if let Palette::Single(id) = blocks.palette() {
            return Some(id);
        }
        blocks.unpack_into(out);
        None
    }
}

fn state(id: u32) -> BlockState {
    u16::try_from(id).ok().and_then(BlockState::from_id).unwrap_or(BlockState::AIR)
}

fn emits_light(id: u32) -> bool {
    state(id).light().emission() != 0
}
