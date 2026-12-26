use std::collections::HashSet;

use calcite_data::Direction;
use calcite_random::RandomSource;
use calcite_worldgen::HeightmapKind;

use super::Aercloud;
use crate::context::Context;
use crate::definition::SavedProvider;
use crate::generate::Stub;
use crate::geometry::{BoundingBox, random_horizontal};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::piece::Piece;

const PUFFS: i32 = 64;
const MARGIN: i32 = 16;

/// Cloud blocks by the chunk they are in, both in the order they came up.
#[derive(Default)]
pub struct Cloud {
    known: HashSet<[i32; 3]>,
    chunks: Vec<([i32; 2], Vec<[i32; 3]>)>,
}

impl Cloud {
    /// One rounded clump from a corner. Java draws each bound again on every turn of its loops.
    pub fn puff(&mut self, random: &mut impl RandomSource, [corner_x, corner_y, corner_z]: [i32; 3], size: i32) {
        let mut x = corner_x;
        while x < corner_x + random.next_int_bounded(4) + 3 * size {
            let mut y = corner_y;
            while y < corner_y + random.next_int_bounded(1) + 2 {
                let mut z = corner_z;
                while z < corner_z + random.next_int_bounded(4) + 3 * size {
                    if (x - corner_x) + (y - corner_y) + (z - corner_z) < 4 * size + random.next_int_bounded(2) {
                        self.add([x, y, z]);
                    }
                    z += 1;
                }
                y += 1;
            }
            x += 1;
        }
    }

    fn add(&mut self, position: [i32; 3]) {
        if !self.known.insert(position) {
            return;
        }
        let chunk = [position[0] >> 4, position[2] >> 4];
        match self.chunks.iter_mut().find(|(each, _)| *each == chunk) {
            Some((_, positions)) => positions.push(position),
            None => self.chunks.push((chunk, vec![position])),
        }
    }

    pub fn into_chunks(self) -> impl Iterator<Item = ([i32; 2], Vec<[i32; 3]>)> {
        self.chunks.into_iter()
    }
}

pub fn cloud_piece(positions: Vec<[i32; 3]>, blocks: SavedProvider, bb: BoundingBox, direction: Direction) -> Piece {
    Piece::oriented(PieceKind::LargeAercloud, 0, bb, direction, LegacyData::Aercloud(Aercloud { positions, blocks }))
}

pub fn find<'g>(ctx: &mut Context, blocks: SavedProvider, size: i32, range_y: i32) -> Stub<'g> {
    let position = ctx.on_top_of_chunk_center(HeightmapKind::WorldSurfaceWg);
    Stub::new(position, move |ctx| {
        let [mut x, mut z] = [ctx.min_block_x(), ctx.min_block_z()];
        let min_y = ctx.dimension.min_y;
        let random = &mut ctx.random;
        let southward = random.next_boolean();
        let first_y = min_y + random.next_int_bounded(range_y);
        let mut y = first_y;
        let x_tendency = random.next_int_bounded(3) - 1;
        let z_tendency = random.next_int_bounded(3) - 1;
        let mut cloud = Cloud::default();
        for _ in 0..PUFFS {
            x += random.next_int_bounded(3) - 1 + x_tendency;
            y += if random.next_int_bounded(10) == 0 { random.next_int_bounded(3) - 1 } else { 0 };
            let step = random.next_int_bounded(3) - 1 + z_tendency;
            z += if southward { step } else { -step };
            cloud.puff(random, [x, y, z], size);
        }
        let direction = random_horizontal(random);
        cloud
            .into_chunks()
            .map(|([chunk_x, chunk_z], positions)| {
                let [min_x, min_z] = [chunk_x << 4, chunk_z << 4];
                let bb = BoundingBox::new(min_x, (first_y - MARGIN).max(0), min_z, min_x + 15, y + MARGIN, min_z + 15);
                cloud_piece(positions, blocks, bb, direction)
            })
            .collect()
    })
}
