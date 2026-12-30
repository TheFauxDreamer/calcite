use std::collections::HashSet;
use std::hash::Hash;

use calcite_data::Direction;
use calcite_java::{GrowingHashSet, JavaHash, block_pos_hash};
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

#[derive(Clone, PartialEq, Eq, Hash)]
struct Position([i32; 3]);

impl JavaHash for Position {
    fn java_hash(&self) -> i32 {
        block_pos_hash(self.0)
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Column([i32; 2]);

impl JavaHash for Column {
    fn java_hash(&self) -> i32 {
        chunk_hash(self.0)
    }
}

/// `ChunkPos.hash`.
pub fn chunk_hash([x, z]: [i32; 2]) -> i32 {
    let [x, z] = [x, z ^ -559_038_737].map(|part| part.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    x ^ z
}

/// The order a Java `HashSet` walks what was added to it, on which the order of saved clouds depends.
fn hash_order<T: JavaHash + Eq + Hash + Clone>(added: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut set = GrowingHashSet::default();
    for each in added {
        set.insert(each);
    }
    set.into_ordered()
}

/// A cloud piece keeps its blocks in a `HashSet`, filled again when the piece is loaded.
pub fn kept_order(positions: impl IntoIterator<Item = [i32; 3]>) -> Vec<[i32; 3]> {
    hash_order(positions.into_iter().map(Position)).into_iter().map(|position| position.0).collect()
}

/// Cloud blocks in the order they came up.
#[derive(Default)]
pub struct Cloud {
    known: HashSet<[i32; 3]>,
    positions: Vec<[i32; 3]>,
}

fn chunk_of([x, _, z]: [i32; 3]) -> [i32; 2] {
    [x >> 4, z >> 4]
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
        if self.known.insert(position) {
            self.positions.push(position);
        }
    }

    /// The chunks in the order they came up, each with its blocks.
    pub fn into_chunks(self) -> Vec<([i32; 2], Vec<[i32; 3]>)> {
        let mut chunks: Vec<([i32; 2], Vec<[i32; 3]>)> = Vec::new();
        for position in self.positions {
            let chunk = chunk_of(position);
            match chunks.iter_mut().find(|(each, _)| *each == chunk) {
                Some((_, positions)) => positions.push(position),
                None => chunks.push((chunk, vec![position])),
            }
        }
        chunks
    }

    /// As `into_chunks`, for a structure that collects both the chunks and all the blocks by hash.
    pub fn into_hashed_chunks(self) -> Vec<([i32; 2], Vec<[i32; 3]>)> {
        // `computeIfAbsent` puts a new chunk before the others of its bucket, as adding them the other way round does.
        let mut columns: Vec<Column> = Vec::new();
        for column in self.positions.iter().map(|&position| Column(chunk_of(position))) {
            if !columns.contains(&column) {
                columns.push(column);
            }
        }
        let chunks = hash_order(columns.into_iter().rev());
        let positions = kept_order(self.positions);
        chunks.into_iter().map(|Column(chunk)| (chunk, positions.iter().copied().filter(|&position| chunk_of(position) == chunk).collect())).collect()
    }
}

pub fn cloud_piece(positions: Vec<[i32; 3]>, blocks: SavedProvider, bb: BoundingBox, direction: Direction) -> Piece {
    // The structure's own set of the chunk's blocks fills the piece's.
    let positions = kept_order(kept_order(positions));
    Piece::oriented(PieceKind::LargeAercloud, 0, bb, direction, LegacyData::Aercloud(Aercloud { positions, blocks }))
}

pub fn find<'g>(ctx: &mut Context, blocks: SavedProvider, size: i32, range_y: i32) -> Stub<'g> {
    let position = ctx.on_top_of_chunk_center(HeightmapKind::WorldSurfaceWg);
    Stub::new(position, move |ctx| {
        let [mut x, mut z] = [ctx.min_block_x(), ctx.min_block_z()];
        let bottom = ctx.dimension.land_bottom();
        let random = &mut ctx.random;
        let southward = random.next_boolean();
        let first_y = bottom + random.next_int_bounded(range_y);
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
            .into_iter()
            .map(|([chunk_x, chunk_z], positions)| {
                let [min_x, min_z] = [chunk_x << 4, chunk_z << 4];
                let bb = BoundingBox::new(min_x, (first_y - MARGIN).max(0), min_z, min_x + 15, y + MARGIN, min_z + 15);
                cloud_piece(positions, blocks, bb, direction)
            })
            .collect()
    })
}
