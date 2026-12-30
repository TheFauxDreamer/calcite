use std::sync::Arc;

use calcite_world::{Chunk, Container};
use calcite_worldgen::chunk::ChunkBiomeView;
use calcite_worldgen::{Biome, ChunkBiomes, NoiseGrid};

use crate::world::chunk_map::{ChunkPos, ChunkStatus};
use crate::world::pos_hash::PosMap;
use crate::world::proto::{Draft, Proto};

pub enum NoiseSource<'a> {
    Grid(&'a ChunkBiomes),
    Sections(&'a [Container], i32),
}

impl NoiseSource<'_> {
    pub fn noise_biome(&self, [x, y, z]: [i32; 3]) -> Biome {
        match self {
            NoiseSource::Grid(grid) => grid.noise_biome([x, y, z]),
            NoiseSource::Sections(sections, min_y) => {
                let quart_y = (y - (min_y >> 2)).clamp(0, sections.len() as i32 * 4 - 1);
                let slot = ((quart_y & 3) << 4) | ((z & 3) << 2) | (x & 3);
                sections[(quart_y >> 2) as usize].get(slot as usize) as Biome
            }
        }
    }
}

#[derive(Clone)]
pub enum SharedNoise {
    Grid(Arc<ChunkBiomes>),
    Sections(Arc<[Container]>, i32),
    Drafted(ChunkBiomeView),
    Stored(Arc<[Container]>, i32),
}

impl SharedNoise {
    pub fn of_draft(draft: &Draft) -> SharedNoise {
        match draft.raw.shared_noise_biomes() {
            Some(grid) => SharedNoise::Grid(grid),
            None => SharedNoise::Drafted(draft.raw.biome_view()),
        }
    }

    pub fn of_proto(proto: &Proto) -> SharedNoise {
        match proto.noise_biomes() {
            Some(sections) => SharedNoise::Sections(sections.into(), proto.chunk.min_y),
            None => SharedNoise::of_chunk(&proto.chunk),
        }
    }

    pub fn of_chunk(chunk: &Chunk) -> SharedNoise {
        SharedNoise::Stored(chunk.sections.iter().map(|section| section.biomes.clone()).collect(), chunk.min_y)
    }

    fn noise_biome(&self, [x, y, z]: [i32; 3]) -> Biome {
        match self {
            SharedNoise::Grid(grid) => grid.noise_biome([x, y, z]),
            SharedNoise::Sections(sections, min_y) => NoiseSource::Sections(sections, *min_y).noise_biome([x, y, z]),
            SharedNoise::Drafted(view) => view.biome(x << 2, y << 2, z << 2),
            SharedNoise::Stored(sections, min_y) => {
                let above_bottom = ((y << 2) - min_y).clamp(0, sections.len() as i32 * 16 - 1);
                let slot = ((above_bottom & 15) << 8) | ((z & 3) << 6) | ((x & 3) << 2);
                sections[(above_bottom >> 4) as usize].get(slot as usize) as Biome
            }
        }
    }
}

pub fn noise_grid(pos: ChunkPos, min_section_y: i32, section_count: usize, around: &[SharedNoise; 9]) -> NoiseGrid {
    NoiseGrid::gather([pos.0, pos.1], min_section_y, section_count, |quart| {
        let [x, _, z] = quart;
        let slot = ((z >> 2) - pos.1 + 1) * 3 + (x >> 2) - pos.0 + 1;
        around[slot as usize].noise_biome(quart)
    })
}

#[derive(Default)]
pub struct LentNoise(PosMap<ChunkPos, SharedNoise>);

impl LentNoise {
    pub fn lend_draft(&mut self, pos: ChunkPos, draft: &Draft) {
        if draft.proto.status >= ChunkStatus::NoiseBiomes {
            self.0.insert(pos, SharedNoise::of_draft(draft));
        }
    }

    pub fn lend_proto(&mut self, pos: ChunkPos, proto: &Proto) {
        if proto.status >= ChunkStatus::NoiseBiomes {
            self.0.insert(pos, SharedNoise::of_proto(proto));
        }
    }

    pub fn returned(&mut self, pos: ChunkPos) {
        self.0.remove(&pos);
    }

    pub fn source(&self, pos: ChunkPos) -> Option<&SharedNoise> {
        self.0.get(&pos)
    }
}
