//! `ChunkWrapper`: a chunk as DH reads it, with DH's own height maps, its block light, and the hash it skips unchanged
//! chunks by.

use calcite_mod_api::ChunkSnapshot;

use crate::blocks::{FULLY_TRANSPARENT, Palette};

const WIDTH: usize = 16;

/// `ChunkLightStorage`: one light value per block, with fixed values above and below the level.
#[derive(Debug, Clone)]
pub struct LightStorage {
    min_y: i32,
    max_y: i32,
    above: u8,
    below: u8,
    values: Option<Vec<u8>>,
}

impl LightStorage {
    /// `createBlockLightStorage`.
    pub fn block(min_y: i32, max_y: i32) -> LightStorage {
        LightStorage { min_y, max_y, above: 0, below: 0, values: None }
    }

    /// `createSkyLightStorage`.
    pub fn sky(min_y: i32, max_y: i32) -> LightStorage {
        LightStorage { min_y, max_y, above: 15, below: 0, values: None }
    }

    fn index(&self, x: usize, y: i32, z: usize) -> usize {
        ((y - self.min_y) as usize * WIDTH + z) * WIDTH + x
    }

    pub fn get(&self, x: usize, y: i32, z: usize) -> u8 {
        if y < self.min_y {
            return self.below;
        }
        if y >= self.max_y {
            return self.above;
        }
        self.values.as_ref().map_or(0, |values| values[self.index(x, y, z)])
    }

    pub fn set(&mut self, x: usize, y: i32, z: usize, light: u8) {
        if y < self.min_y || y >= self.max_y {
            return;
        }
        let index = self.index(x, y, z);
        let size = (self.max_y - self.min_y) as usize * WIDTH * WIDTH;
        self.values.get_or_insert_with(|| vec![0; size])[index] = light;
    }

    pub fn clear(&mut self) {
        if let Some(values) = self.values.as_mut() {
            values.fill(0);
        }
    }
}

/// DH's height maps: the highest solid, light-blocking and non-air block of each column, `x * 16 + z`.
#[derive(Debug, Clone)]
struct Heights {
    solid: [i32; WIDTH * WIDTH],
    light_blocking: [i32; WIDTH * WIDTH],
    non_air: [i32; WIDTH * WIDTH],
}

/// One chunk, wrapped.
#[derive(Clone)]
pub struct DhChunk {
    pub data: ChunkSnapshot,
    pub x: i32,
    pub z: i32,
    /// `getInclusiveMinBuildHeight`.
    pub min_build: i32,
    /// `getExclusiveMaxBuildHeight`.
    pub max_build: i32,
    min_non_empty: i32,
    max_non_empty: i32,
    heights: Option<Box<Heights>>,
    pub block_light: LightStorage,
    pub sky_light: LightStorage,
    pub block_light_correct: bool,
    light_sources: Option<Vec<[i32; 3]>>,
}

impl DhChunk {
    /// `new ChunkWrapper(chunk, level)`, which `copy()` also is.
    pub fn new(data: ChunkSnapshot) -> DhChunk {
        let min_build = data.min_y();
        let sections = data.section_count();
        let max_build = min_build + sections as i32 * 16;
        let section_min = |index: usize| index as i32 * 16 + min_build;
        // `getMinNonEmptyHeight`.
        let min_non_empty = (0..sections).find(|&index| !data.section_has_only_air(index)).map_or(min_build, section_min);
        // `getMaxNonEmptyHeight`: the top of the highest section with blocks, or of the lowest if none has any.
        let mut max_non_empty = max_build;
        for index in (0..sections).rev() {
            max_non_empty = section_min(index) + 16;
            if !data.section_has_only_air(index) {
                break;
            }
        }
        DhChunk {
            x: data.x(),
            z: data.z(),
            min_build,
            max_build,
            min_non_empty,
            max_non_empty,
            heights: None,
            block_light: LightStorage::block(min_build, max_build),
            sky_light: LightStorage::sky(min_build, max_build),
            block_light_correct: false,
            light_sources: None,
            data,
        }
    }

    /// A fresh wrapper of the same chunk: `ChunkWrapper.copy`, which drops the light and height maps.
    pub fn copy(&self) -> DhChunk {
        DhChunk::new(self.data.clone())
    }

    pub fn min_non_empty(&self) -> i32 {
        self.min_non_empty
    }

    pub fn max_non_empty(&self) -> i32 {
        self.max_non_empty
    }

    /// The wrapper of the block at chunk-relative x and z: air outside the level.
    pub fn block(&self, palette: &Palette, x: usize, y: i32, z: usize) -> u32 {
        palette.block_of_state(self.data.block(x, y, z))
    }

    /// The wrapper of the biome there, `y` clamped into the level.
    pub fn biome(&self, palette: &Palette, x: usize, y: i32, z: usize) -> u32 {
        palette.biome_of(self.data.biome(x as i32, y, z as i32))
    }

    /// `getWorldBlockLightPosList`.
    pub fn light_sources(&mut self) -> &[[i32; 3]] {
        if self.light_sources.is_none() {
            self.light_sources = Some(self.data.light_sources());
        }
        self.light_sources.as_deref().unwrap_or_default()
    }

    /// `createDhHeightMaps`.
    pub fn create_height_maps(&mut self, palette: &Palette) {
        let mut heights = Heights { solid: [0; 256], light_blocking: [0; 256], non_air: [0; 256] };
        let bottom = self.min_non_empty;
        for x in 0..WIDTH {
            for z in 0..WIDTH {
                let mut solid = bottom;
                let mut light_blocking = bottom;
                let mut non_air = bottom;
                let mut y = self.max_non_empty;
                let mut block = palette.block(self.block(palette, x, y, z));
                while y > bottom && (solid == bottom || light_blocking == bottom) {
                    if non_air == bottom && !block.air {
                        non_air = y;
                    }
                    if solid == bottom && block.solid {
                        solid = y;
                    }
                    if light_blocking == bottom && block.opacity != FULLY_TRANSPARENT {
                        light_blocking = y;
                    }
                    y -= 1;
                    block = palette.block(self.block(palette, x, y, z));
                }
                heights.solid[x * WIDTH + z] = solid;
                heights.light_blocking[x * WIDTH + z] = light_blocking;
                heights.non_air[x * WIDTH + z] = non_air;
            }
        }
        self.heights = Some(Box::new(heights));
    }

    pub fn has_height_maps(&self) -> bool {
        self.heights.is_some()
    }

    fn heights(&self) -> &Heights {
        self.heights.as_deref().expect("DH builds its height maps before reading them")
    }

    pub fn solid_height(&self, x: usize, z: usize) -> i32 {
        self.heights().solid[x * WIDTH + z]
    }

    pub fn light_blocking_height(&self, x: usize, z: usize) -> i32 {
        self.heights().light_blocking[x * WIDTH + z]
    }

    pub fn non_air_height(&self, x: usize, z: usize) -> i32 {
        self.heights().non_air[x * WIDTH + z]
    }

    /// `getBlockBiomeHashCode`: what DH compares to the stored hash to skip a chunk that has not changed.
    pub fn block_biome_hash(&mut self, palette: &Palette) -> i32 {
        const BLOCK: i32 = 227;
        const BIOME: i32 = 701;
        const HEIGHT: i32 = 137;
        let mut hash: i32 = 31;
        let mix = |hash: &mut i32, block: i32, biome: Option<i32>, y: i32| {
            *hash = hash.wrapping_mul(BLOCK).wrapping_add(block);
            if let Some(biome) = biome {
                *hash = hash.wrapping_mul(BIOME).wrapping_add(biome);
            }
            *hash = hash.wrapping_mul(HEIGHT).wrapping_add(y);
        };
        let bottom = self.min_non_empty;
        let top = self.max_non_empty;
        let chunk_height = top - bottom;
        let step = if chunk_height >= 2048 {
            16
        } else if chunk_height >= 1024 {
            8
        } else if chunk_height >= 512 {
            4
        } else {
            2
        };
        for x in (0..WIDTH).step_by(2) {
            for z in (0..WIDTH).step_by(2) {
                let mut y = bottom;
                while y < top {
                    let block = palette.block(self.block(palette, x, y, z)).hash;
                    let biome = palette.biome(self.biome(palette, x, y, z)).hash;
                    mix(&mut hash, block, Some(biome), y);
                    y += step;
                }
            }
        }
        for x in 0..WIDTH {
            for z in 0..WIDTH {
                let light_blocking = self.light_blocking_height(x, z);
                let block = palette.block(self.block(palette, x, light_blocking, z)).hash;
                let biome = palette.biome(self.biome(palette, x, light_blocking, z)).hash;
                mix(&mut hash, block, Some(biome), light_blocking);
                let solid = self.solid_height(x, z);
                if solid != light_blocking {
                    // DH reads the block at the light-blocking height here, and the biome at the solid one.
                    let biome = palette.biome(self.biome(palette, x, solid, z)).hash;
                    mix(&mut hash, block, Some(biome), solid);
                }
            }
        }
        let (chunk_x, chunk_z) = (self.x, self.z);
        let sources = self.light_sources().to_vec();
        for [x, y, z] in sources {
            let block = palette.block(self.block(palette, (x - chunk_x * 16) as usize, y, (z - chunk_z * 16) as usize));
            if block.liquid || block.big_globe {
                continue;
            }
            mix(&mut hash, block.hash, None, y);
        }
        hash
    }
}

/// `AdjacentChunkHolder`: a chunk and the eight around it that DH had at hand, centre at index 4.
pub struct Adjacent {
    pub chunks: [Option<DhChunk>; 9],
}

impl Adjacent {
    /// Fills the holder from `nearby` in its order, as `AdjacentChunkHolder(centre, list)` does: the first chunk at
    /// each of the nine positions wins.
    pub fn new(center: DhChunk, nearby: Vec<DhChunk>) -> Adjacent {
        let (center_x, center_z) = (center.x, center.z);
        let mut chunks: [Option<DhChunk>; 9] = Default::default();
        chunks[4] = Some(center);
        let mut seen = [false; 9];
        for chunk in nearby {
            let (offset_x, offset_z) = (chunk.x - center_x, chunk.z - center_z);
            if !(-1..=1).contains(&offset_x) || !(-1..=1).contains(&offset_z) {
                continue;
            }
            let index = (4 + offset_x + offset_z * 3) as usize;
            if !std::mem::replace(&mut seen[index], true) && index != 4 {
                chunks[index] = Some(chunk);
            }
        }
        Adjacent { chunks }
    }

    pub fn index_of_block(&self, block_x: i32, block_z: i32) -> Option<usize> {
        let center = self.chunks[4].as_ref()?;
        let (offset_x, offset_z) = ((block_x >> 4) - center.x, (block_z >> 4) - center.z);
        if !(-1..=1).contains(&offset_x) || !(-1..=1).contains(&offset_z) {
            return None;
        }
        let index = (4 + offset_x + offset_z * 3) as usize;
        self.chunks[index].as_ref().map(|_| index)
    }

    pub fn center(&mut self) -> &mut DhChunk {
        self.chunks[4].as_mut().expect("the holder has its centre")
    }

    pub fn take_center(self) -> DhChunk {
        let [_, _, _, _, center, ..] = self.chunks;
        center.expect("the holder has its centre")
    }
}

/// `BeaconBeamDTO`: a beacon's position and its beam's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Beam {
    pub pos: [i32; 3],
    pub color: [u8; 3],
}

impl Beam {
    /// `Color.getRGB`.
    pub fn argb(&self) -> i32 {
        (0xff00_0000u32 | u32::from(self.color[0]) << 16 | u32::from(self.color[1]) << 8 | u32::from(self.color[2])) as i32
    }
}

/// `getAllActiveBeacons`: the beacons of the centre chunk whose beam reaches the sky.
pub fn active_beacons(palette: &Palette, holder: &mut Adjacent) -> Vec<Beam> {
    let sources = holder.center().light_sources().to_vec();
    let mut beams = Vec::new();
    for pos in sources {
        let center = holder.chunks[4].as_ref().expect("the holder has its centre");
        let block = center.block(palette, (pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
        if !palette.block(block).beacon {
            continue;
        }
        if let Some(color) = beacon_color(palette, holder, pos) {
            beams.push(Beam { pos, color });
        }
    }
    beams
}

/// `IChunkWrapper.getBeaconColor`.
fn beacon_color(palette: &Palette, holder: &Adjacent, [x, y, z]: [i32; 3]) -> Option<[u8; 3]> {
    for offset_x in -1..=1 {
        for offset_z in -1..=1 {
            let (base_x, base_z) = (x + offset_x, z + offset_z);
            let Some(index) = holder.index_of_block(base_x, base_z) else {
                continue;
            };
            let chunk = holder.chunks[index].as_ref().expect("indexed chunks are there");
            if !palette.block(chunk.block(palette, (base_x & 15) as usize, y - 1, (base_z & 15) as usize)).beacon_base {
                return None;
            }
        }
    }
    let center = holder.chunks[4].as_ref().expect("the holder has its centre");
    let (mut red, mut green, mut blue) = (0i32, 0i32, 0i32);
    let mut tinted = false;
    for above in y + 1..=center.max_non_empty() {
        let block = palette.block(center.block(palette, (x & 15) as usize, above, (z & 15) as usize));
        if !block.allows_beacon_beam {
            return None;
        }
        if let Some([r, g, b]) = block.beacon_tint {
            red += i32::from(r);
            green += i32::from(g);
            blue += i32::from(b);
            if tinted {
                red /= 2;
                green /= 2;
                blue /= 2;
            }
            tinted = true;
        }
    }
    Some(if tinted { [red as u8, green as u8, blue as u8] } else { [255, 255, 255] })
}
