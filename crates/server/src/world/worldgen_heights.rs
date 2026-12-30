use std::sync::OnceLock;

use calcite_world::Chunk;

use super::proto::Heightmap;

#[derive(Default)]
pub struct WorldgenHeights {
    surface: OnceLock<Vec<u64>>,
    ocean_floor: OnceLock<Vec<u64>>,
}

impl WorldgenHeights {
    pub fn saved([ocean_floor, surface]: &[Option<Vec<u64>>; 2]) -> WorldgenHeights {
        let primed = |saved: &Option<Vec<u64>>| saved.clone().map_or_else(OnceLock::new, OnceLock::from);
        WorldgenHeights { surface: primed(surface), ocean_floor: primed(ocean_floor) }
    }

    pub fn primed(&self) -> [Option<Vec<u64>>; 2] {
        [self.ocean_floor.get().cloned(), self.surface.get().cloned()]
    }

    /// The height a heightmap that is already there has for a column of the surface.
    pub fn primed_surface(&self, chunk: &Chunk, x: i32, z: i32) -> Option<i32> {
        self.surface.get().map(|_| self.first_available(chunk, Heightmap::WorldSurfaceWg, x, z))
    }

    /// `Heightmap.primeHeightmaps`: takes both from the blocks the chunk has now.
    pub fn prime(&mut self, chunk: &Chunk) {
        self.surface = OnceLock::from(Heightmap::WorldSurfaceWg.prime(chunk));
        self.ocean_floor = OnceLock::from(Heightmap::OceanFloorWg.prime(chunk));
    }

    pub fn first_available(&self, chunk: &Chunk, kind: Heightmap, x: i32, z: i32) -> i32 {
        let primed = match kind {
            Heightmap::OceanFloorWg => &self.ocean_floor,
            _ => &self.surface,
        };
        let longs = primed.get_or_init(|| kind.prime(chunk));
        let column = (x & 15) as usize + (z & 15) as usize * 16;
        let stored = chunk.height_packing().get(longs, column);
        stored as i32 + chunk.min_y
    }
}
