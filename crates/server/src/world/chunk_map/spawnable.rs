use super::{ChunkMap, ChunkPos};

const MOST_NEWS: usize = 4096;

#[derive(Default)]
pub struct News {
    chunks: Vec<ChunkPos>,
    missed: bool,
}

pub enum SpawnNews {
    Chunks(Vec<ChunkPos>),
    Everything,
}

impl News {
    pub(super) fn note(&mut self, pos: ChunkPos) {
        if self.missed {
            return;
        }
        if self.chunks.len() == MOST_NEWS {
            self.chunks = Vec::new();
            self.missed = true;
            return;
        }
        self.chunks.push(pos);
    }
}

impl ChunkMap {
    pub(super) fn ticking_changed(&mut self, pos: ChunkPos) {
        self.ticking_changes += 1;
        self.news.note(pos);
    }

    pub fn take_spawn_news(&mut self) -> SpawnNews {
        let News { chunks, missed } = std::mem::take(&mut self.news);
        if missed { SpawnNews::Everything } else { SpawnNews::Chunks(chunks) }
    }

    pub fn spawn_order_version(&self) -> u64 {
        self.updated_spawn_counter().changes()
    }

    pub fn each_spawn_candidate(&self, mut see: impl FnMut(ChunkPos)) {
        self.updated_spawn_counter().chunks().for_each(|(pos, _)| see(pos));
    }
}
