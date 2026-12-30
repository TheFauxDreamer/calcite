use calcite_data::BlockState;

use crate::chunk::ChunkBlocks;
use crate::occlusion::opacity;

pub(crate) const CELL_WORDS: usize = 64;
const CACHED: usize = 1024;
const BLOCKING: u8 = 15;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Passage {
    Closed,
    Open,
    Partial,
}

pub fn passage(state: BlockState) -> Passage {
    let light = state.light();
    match opacity(light) {
        BLOCKING.. => Passage::Closed,
        1 if light.shape() == 0 => Passage::Open,
        _ => Passage::Partial,
    }
}

#[derive(Clone)]
pub struct Passages {
    pub open: [u64; CELL_WORDS],
    pub partial: [u64; CELL_WORDS],
}

impl Passages {
    pub fn all(passage: Passage) -> Passages {
        let filled = |wanted| if passage == wanted { [u64::MAX; CELL_WORDS] } else { [0; CELL_WORDS] };
        Passages { open: filled(Passage::Open), partial: filled(Passage::Partial) }
    }

    pub fn set(&mut self, index: usize, passage: Passage) {
        let bit = 1 << (index & 63);
        match passage {
            Passage::Closed => {}
            Passage::Open => self.open[index >> 6] |= bit,
            Passage::Partial => self.partial[index >> 6] |= bit,
        }
    }
}

struct Known {
    section: i64,
    revision: u64,
    passages: Passages,
}

pub(crate) struct KnownPassages(Vec<Option<Box<Known>>>);

impl KnownPassages {
    pub(crate) fn new() -> KnownPassages {
        KnownPassages((0..CACHED).map(|_| None).collect())
    }

    pub(crate) fn of(&mut self, node: i64, blocks: &impl ChunkBlocks, section: usize) -> Passages {
        let Some(revision) = blocks.revision() else {
            return blocks.passages(section);
        };
        let place = ((node >> 42 & 3) << 8 | (node >> 20 & 7) << 5 | node & 31) as usize;
        if let Some(known) = &self.0[place]
            && known.section == node
            && known.revision == revision
        {
            return known.passages.clone();
        }
        let passages = blocks.passages(section);
        self.0[place] = Some(Box::new(Known { section: node, revision, passages: passages.clone() }));
        passages
    }
}
