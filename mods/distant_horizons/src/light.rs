//! `DhLightingEngine.bakeChunkBlockLighting`: DH's own block light for a chunk, spread from the light sources of the
//! chunk and of the neighbours DH had at hand.

use crate::blocks::Palette;
use crate::chunk::{Adjacent, DhChunk};

/// `EDhDirection.ALL`'s offsets.
const DIRECTIONS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// Bakes `center`'s block light with the given neighbours (fresh copies, as `tryGetChunk` gives) and returns it.
pub fn bake_block_light(palette: &Palette, center: DhChunk, neighbours: Vec<DhChunk>) -> DhChunk {
    let mut holder = Adjacent::new(center, neighbours);
    // `StableLightPosStack`: a stack of positions per light level.
    let mut stacks: [Vec<[i32; 3]>; 16] = Default::default();
    for slot in holder.chunks.iter_mut().flatten() {
        let (chunk_x, chunk_z) = (slot.x, slot.z);
        let sources = slot.light_sources().to_vec();
        for [x, y, z] in sources {
            let (rel_x, rel_z) = ((x - chunk_x * 16) as usize, (z - chunk_z * 16) as usize);
            let block = palette.block(slot.block(palette, rel_x, y, rel_z));
            let light = block.light_emission;
            slot.block_light.set(rel_x, y, rel_z, light);
            if block.big_globe {
                continue;
            }
            stacks[usize::from(light.min(15))].push([x, y, z]);
        }
    }
    holder.center().block_light.clear();
    for level in (0..16).rev() {
        while let Some(at) = stacks[level].pop() {
            let light = level as i32;
            for offset in DIRECTIONS {
                let neighbour = [at[0] + offset[0], at[1] + offset[1], at[2] + offset[2]];
                let Some(index) = holder.index_of_block(neighbour[0], neighbour[2]) else {
                    continue;
                };
                let chunk = holder.chunks[index].as_mut().expect("indexed chunks are there");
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
    let mut center = holder.take_center();
    center.block_light_correct = true;
    center
}
