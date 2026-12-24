//! `DhLightingEngine.bakeChunkBlockLighting`: DH's own block light for a chunk, spread from the light sources of the
//! chunk and of the neighbours DH had at hand.

use crate::blocks::Palette;
use crate::chunk::DhChunk;

/// `EDhDirection.ALL`'s offsets.
const DIRECTIONS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// Bakes `center`'s block light with the given neighbours (fresh copies, as `tryGetChunk` gives) and returns it.
pub fn bake_block_light(palette: &Palette, center: DhChunk, neighbours: Vec<DhChunk>) -> DhChunk {
    let mut chunks = Vec::with_capacity(neighbours.len() + 1);
    chunks.push(center);
    chunks.extend(neighbours);
    bake_among(palette, &mut chunks, 0);
    chunks.swap_remove(0)
}

/// Bakes the block light of `chunks[center]` with the chunks around it in `chunks`, each the first of its position in
/// slice order, as DH's `nearbyChunkList`. The neighbours keep what the bake writes into them, as DH's wrappers do.
pub fn bake_among(palette: &Palette, chunks: &mut [DhChunk], center: usize) {
    let (center_x, center_z) = (chunks[center].x, chunks[center].z);
    let mut slots: [Option<usize>; 9] = [None; 9];
    slots[4] = Some(center);
    for (index, chunk) in chunks.iter().enumerate() {
        let (offset_x, offset_z) = (chunk.x - center_x, chunk.z - center_z);
        if (-1..=1).contains(&offset_x) && (-1..=1).contains(&offset_z) {
            let slot = (4 + offset_x + offset_z * 3) as usize;
            if slots[slot].is_none() {
                slots[slot] = Some(index);
            }
        }
    }
    let slot_of = |block_x: i32, block_z: i32| -> Option<usize> {
        let (offset_x, offset_z) = ((block_x >> 4) - center_x, (block_z >> 4) - center_z);
        if !(-1..=1).contains(&offset_x) || !(-1..=1).contains(&offset_z) {
            return None;
        }
        slots[(4 + offset_x + offset_z * 3) as usize]
    };
    // `StableLightPosStack`: a stack of positions per light level.
    let mut stacks: [Vec<[i32; 3]>; 16] = Default::default();
    for index in slots.iter().flatten().copied() {
        let chunk = &mut chunks[index];
        let (chunk_x, chunk_z) = (chunk.x, chunk.z);
        let sources = chunk.light_sources().to_vec();
        for [x, y, z] in sources {
            let (rel_x, rel_z) = ((x - chunk_x * 16) as usize, (z - chunk_z * 16) as usize);
            let block = palette.block(chunk.block(palette, rel_x, y, rel_z));
            let light = block.light_emission;
            chunk.block_light.set(rel_x, y, rel_z, light);
            if block.big_globe {
                continue;
            }
            stacks[usize::from(light.min(15))].push([x, y, z]);
        }
    }
    chunks[center].block_light.clear();
    for level in (0..16).rev() {
        while let Some(at) = stacks[level].pop() {
            let light = level as i32;
            for offset in DIRECTIONS {
                let neighbour = [at[0] + offset[0], at[1] + offset[1], at[2] + offset[2]];
                let Some(index) = slot_of(neighbour[0], neighbour[2]) else {
                    continue;
                };
                let chunk = &mut chunks[index];
                if neighbour[1] < chunk.min_non_empty() || neighbour[1] >= chunk.max_build {
                    continue;
                }
                let (rel_x, rel_z) = ((neighbour[0] & 15) as usize, (neighbour[2] & 15) as usize);
                let current = i32::from(chunk.block_light.get(rel_x, neighbour[1], rel_z));
                if current >= light - 1 {
                    continue;
                }
                let opacity = i32::from(palette.block(chunk.block(palette, rel_x, neighbour[1], rel_z)).opacity);
                let target = light - opacity.max(1);
                if target > current {
                    chunk.block_light.set(rel_x, neighbour[1], rel_z, target as u8);
                    stacks[target as usize].push(neighbour);
                }
            }
        }
    }
    chunks[center].block_light_correct = true;
}
