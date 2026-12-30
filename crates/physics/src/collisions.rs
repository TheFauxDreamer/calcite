use calcite_data::BlockState;

use crate::aabb::Aabb;
use crate::blocks::collision_always_empty;
use crate::context::CollisionContext;
use crate::getter::{BlockGetter, CollisionGetter, SectionShapes};
use crate::java::floor;
use crate::shape::{BoxShape, EPSILON, VoxelShape};
use crate::tuning::tuning;
use crate::vec::distance_squared;

const FACE: u8 = 1;
const EDGE: u8 = 2;
const CORNER: u8 = 3;
const CENTER: f64 = 0.5;
const ROW: usize = 16;

type CachedChunk<G> = Option<((i32, i32), Option<<G as CollisionGetter>::Chunk>)>;

pub struct BlockCollisions<'a, G: CollisionGetter> {
    getter: G,
    context: &'a CollisionContext,
    entity: BoxShape,
    origin: [i32; 3],
    size: [i64; 3],
    cursor: [i64; 3],
    cached: CachedChunk<G>,
    row: [BlockState; ROW],
    walk: Walk,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Walk {
    Fresh,
    Every,
    Inner,
}

impl<'a, G: CollisionGetter> BlockCollisions<'a, G> {
    pub fn new(getter: G, context: &'a CollisionContext, area: Aabb) -> BlockCollisions<'a, G> {
        let low = |axis: usize| floor(area.min[axis] - EPSILON) - 1;
        let high = |axis: usize| floor(area.max[axis] + EPSILON) + 1;
        let origin = [low(0), low(1), low(2)];
        let size = [0, 1, 2].map(|axis| i64::from(high(axis)) - i64::from(origin[axis]) + 1);
        BlockCollisions {
            getter,
            context,
            entity: BoxShape::new(area),
            origin,
            size,
            cursor: [0; 3],
            cached: None,
            row: [BlockState::AIR; ROW],
            walk: Walk::Fresh,
        }
    }

    fn narrow(&mut self) {
        let high = [0, 1, 2].map(|axis| i64::from(self.origin[axis]) + self.size[axis] - 1);
        let one_section = (0..3).all(|axis| i64::from(self.origin[axis] >> 4) == high[axis] >> 4);
        self.walk = Walk::Every;
        if !one_section {
            return;
        }
        let chunk = self.chunk(self.origin[0], self.origin[2]);
        match chunk.map_or(SectionShapes::Air, |chunk| chunk.section_shapes(self.origin[1])) {
            SectionShapes::Air => self.cursor[2] = self.size[2],
            SectionShapes::Plain => {
                self.walk = Walk::Inner;
                self.origin = self.origin.map(|axis| axis + 1);
                self.size = self.size.map(|axis| axis - 2);
            }
            SectionShapes::Any => {}
        }
    }

    fn collide(&self, state: BlockState, pos: [i32; 3]) -> Option<([i32; 3], VoxelShape)> {
        touched_shape((&self.getter, state), self.context, &self.entity, pos).map(|shape| (pos, shape))
    }

    fn state(&mut self, chunk: G::Chunk, pos: [i32; 3]) -> BlockState {
        let at = pos[0] as usize % ROW;
        if at == 0 || self.cursor[0] == 0 {
            let end = (at as i64 + self.size[0] - self.cursor[0]).min(ROW as i64) as usize;
            chunk.read_row(pos, &mut self.row[at..end]);
        }
        self.row[at]
    }

    fn chunk(&mut self, x: i32, z: i32) -> Option<G::Chunk> {
        let key = (x >> 4, z >> 4);
        match self.cached {
            Some((cached_key, chunk)) if cached_key == key => chunk,
            _ => {
                let chunk = self.getter.chunk_for_collisions(key.0, key.1);
                self.cached = Some((key, chunk));
                chunk
            }
        }
    }

    fn skip_to_chunk_end(&mut self, x: i32) {
        self.cursor[0] = i64::from((x | 15) - self.origin[0]).min(self.size[0] - 1);
        self.advance();
    }

    fn advance(&mut self) {
        self.cursor[0] += 1;
        if self.cursor[0] == self.size[0] {
            self.cursor[0] = 0;
            self.cursor[1] += 1;
            if self.cursor[1] == self.size[1] {
                self.cursor[1] = 0;
                self.cursor[2] += 1;
            }
        }
    }
}

impl<G: CollisionGetter> Iterator for BlockCollisions<'_, G> {
    type Item = ([i32; 3], VoxelShape);

    fn next(&mut self) -> Option<Self::Item> {
        if self.walk == Walk::Fresh {
            self.narrow();
        }
        while self.cursor[2] < self.size[2] {
            let local = self.cursor;
            let pos = [0, 1, 2].map(|axis| self.origin[axis] + local[axis] as i32);
            if self.walk == Walk::Inner {
                let state = match self.cached {
                    Some((_, Some(chunk))) => self.state(chunk, pos),
                    _ => BlockState::AIR,
                };
                self.advance();
                match self.collide(state, pos) {
                    Some(found) => return Some(found),
                    None => continue,
                }
            }
            let chunk = self.chunk(pos[0], pos[2]);
            let shapes = chunk.map_or(SectionShapes::Air, |chunk| chunk.section_shapes(pos[1]));
            let border_row = (1..3).any(|axis| local[axis] == 0 || local[axis] == self.size[axis] - 1);
            if shapes == SectionShapes::Air || shapes == SectionShapes::Plain && border_row {
                self.skip_to_chunk_end(pos[0]);
                continue;
            }
            let state = chunk.map_or(BlockState::AIR, |chunk| self.state(chunk, pos));
            self.advance();
            let kind = (0..3)
                .filter(|&axis| local[axis] == 0 || local[axis] == self.size[axis] - 1)
                .count() as u8;
            if kind == CORNER || kind != 0 && shapes == SectionShapes::Plain {
                continue;
            }
            if kind == FACE && !state.has_large_collision_shape() || kind == EDGE && state.block() != tuning().moving_piston {
                continue;
            }
            if let Some(found) = self.collide(state, pos) {
                return Some(found);
            }
        }
        None
    }
}

fn touched_shape<G: CollisionGetter>((getter, state): (&G, BlockState), context: &CollisionContext, entity: &BoxShape, pos: [i32; 3]) -> Option<VoxelShape> {
    if collision_always_empty(state) {
        return None;
    }
    let shape = context.collision_shape(state, getter, pos);
    if shape.is_block() {
        let corner = pos.map(f64::from);
        return entity.area().intersects(&Aabb { min: corner, max: corner.map(|value| value + 1.0) }).then(|| shape.moved_to_block(pos));
    }
    let moved = shape.moved_to_block(pos);
    (!moved.is_empty() && entity.overlaps(&moved)).then_some(moved)
}

struct Region<G: CollisionGetter> {
    low: [i32; 3],
    high: [i32; 3],
    chunks: [[Option<G::Chunk>; 2]; 2],
}

impl<G: CollisionGetter> Region<G> {
    fn plain(getter: &G, area: &Aabb) -> Option<Region<G>> {
        let low = area.min.map(|value| floor(value - EPSILON) - 1);
        let high = area.max.map(|value| floor(value + EPSILON) + 1);
        let sides = [0, 2].map(|axis| (low[axis] >> 4, high[axis] >> 4));
        if sides.iter().any(|&(first, last)| last - first > 1) {
            return None;
        }
        let [(low_x, high_x), (low_z, high_z)] = sides;
        let alone = low_x == high_x && low_z == high_z;
        let mut chunks = [[None; 2]; 2];
        for z in low_z..=high_z {
            for x in low_x..=high_x {
                let chunk = getter.unnoted_chunk(x, z)?;
                if let Some(chunk) = chunk {
                    let sections = (low[1] >> 4..=high[1] >> 4).map(|section| section << 4);
                    for y in sections {
                        if chunk.section_shapes(y) == SectionShapes::Any || !alone && chunk.section_has_fluids(y) {
                            return None;
                        }
                    }
                }
                chunks[(z - low_z) as usize][(x - low_x) as usize] = chunk;
            }
        }
        for z in low_z..=high_z {
            let row = &chunks[(z - low_z) as usize];
            getter.note_chunk(low_x, z, row[0].is_some());
            if low_x != high_x {
                getter.note_chunk(high_x, z, row[1].is_some());
                getter.note_chunk(low_x, z, row[0].is_some());
            }
        }
        Some(Region { low, high, chunks })
    }

    fn visit(&self, getter: &G, context: &CollisionContext, area: Aabb, visit: &mut impl FnMut([i32; 3], VoxelShape)) {
        let entity = BoxShape::new(area);
        let mut states = [BlockState::AIR; ROW];
        for z in self.low[2] + 1..self.high[2] {
            let row = &self.chunks[((z >> 4) - (self.low[2] >> 4)) as usize];
            for y in self.low[1] + 1..self.high[1] {
                for (chunk, side) in row.iter().zip(self.low[0] >> 4..) {
                    let Some(chunk) = chunk else {
                        continue;
                    };
                    let (from, to) = ((side << 4).max(self.low[0] + 1), ((side + 1) << 4).min(self.high[0]));
                    if from >= to {
                        continue;
                    }
                    let states = &mut states[..(to - from) as usize];
                    chunk.read_row([from, y, z], states);
                    for (x, &state) in (from..).zip(&*states) {
                        if let Some(shape) = touched_shape((getter, state), context, &entity, [x, y, z]) {
                            visit([x, y, z], shape);
                        }
                    }
                }
            }
        }
    }
}

pub fn visit_block_collisions<G: CollisionGetter>(getter: G, context: &CollisionContext, area: Aabb, mut visit: impl FnMut([i32; 3], VoxelShape)) {
    match Region::plain(&getter, &area) {
        Some(region) => region.visit(&getter, context, area, &mut visit),
        None => BlockCollisions::new(getter, context, area).for_each(|(pos, shape)| visit(pos, shape)),
    }
}

pub fn no_block_collision<G: CollisionGetter>(getter: G, context: &CollisionContext, area: Aabb) -> bool {
    BlockCollisions::new(getter, context, area).next().is_none()
}

pub fn find_supporting_block<G: CollisionGetter>(getter: G, context: &CollisionContext, area: Aabb, position: [f64; 3]) -> Option<[i32; 3]> {
    let mut best: Option<[i32; 3]> = None;
    let mut best_distance = f64::MAX;
    visit_block_collisions(getter, context, area, |block, _| {
        let center = block.map(|value| f64::from(value) + CENTER);
        let distance = distance_squared(center, position);
        if distance < best_distance || distance == best_distance && best.is_none_or(|current| compare(current, block) < 0) {
            best = Some(block);
            best_distance = distance;
        }
    });
    best
}

fn compare([x, y, z]: [i32; 3], [other_x, other_y, other_z]: [i32; 3]) -> i32 {
    if y != other_y {
        y.wrapping_sub(other_y)
    } else if z != other_z {
        z.wrapping_sub(other_z)
    } else {
        x.wrapping_sub(other_x)
    }
}
