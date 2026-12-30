use calcite_data::BlockState;
use calcite_lighting::LightLayer;
use calcite_world::{Chunk, HeightmapKind};

use super::Level;
use super::chunk_map::{ChunkMap, ChunkPos, SpawnNews};
use super::interaction::within_edges;
use super::pos_hash::PosMap;

const WORLD_BOUND: i32 = 30_000_000;
const NO_BIOME: u16 = u16::MAX;
const OPEN_SKY: i32 = 15;
const LAST_COLUMN: f64 = 15.0;
const NO_EDGES: [f64; 4] = [f64::NAN; 4];

const KNOWN: u8 = 1;
const FLAT: u8 = 1 << 1;
const BRIGHT: u8 = 1 << 2;
const STRUCTURES: u8 = 1 << 3;
const TICKING: u8 = 1 << 4;
const SHOWN: u8 = 1 << 5;
const WITHIN_BORDER: u8 = 1 << 6;
const FACTS: u8 = KNOWN | FLAT | BRIGHT | STRUCTURES;

#[derive(Clone, Copy)]
pub struct Ground {
    pub pos: ChunkPos,
    writes: u64,
    lights: u64,
    solid: u32,
    open: u32,
    inhabited: u32,
    top: i16,
    floor: u16,
    biome: u16,
    solid_layers: u16,
    open_layers: u16,
    min_section: i8,
    flags: u8,
}

fn bit(holds: bool, flag: u8) -> u8 {
    if holds { flag } else { 0 }
}

impl Ground {
    fn unread(pos: ChunkPos) -> Ground {
        Ground {
            pos,
            writes: 0,
            lights: 0,
            solid: 0,
            open: 0,
            inhabited: 0,
            top: 0,
            floor: 0,
            biome: NO_BIOME,
            solid_layers: 0,
            open_layers: 0,
            min_section: 0,
            flags: 0,
        }
    }

    fn has(&self, flag: u8) -> bool {
        self.flags & flag != 0
    }

    fn set(&mut self, flag: u8, holds: bool) {
        self.flags = self.flags & !flag | bit(holds, flag);
    }

    fn forget_facts(&mut self) {
        self.flags &= !FACTS;
        self.biome = NO_BIOME;
        self.solid = 0;
        self.open = 0;
    }

    fn follow(&mut self, chunk_map: &ChunkMap) {
        self.set(TICKING, chunk_map.is_ticking(self.pos));
        self.set(SHOWN, chunk_map.can_position_tick(self.pos));
    }

    fn follow_border(&mut self, [min_x, max_x, min_z, max_z]: [f64; 4]) {
        let (x, z) = (f64::from(self.pos.0 << 4), f64::from(self.pos.1 << 4));
        let within = |x: f64, z: f64| within_edges(([min_x, max_x], [min_z, max_z]), x, z);
        self.set(WITHIN_BORDER, within(x, z) && within(x + LAST_COLUMN, z + LAST_COLUMN));
    }

    pub fn can_spawn_entities(&self) -> bool {
        self.flags & (SHOWN | WITHIN_BORDER) == SHOWN | WITHIN_BORDER
    }

    pub fn holds(&self, x: i32, z: i32) -> bool {
        (x >> 4, z >> 4) == self.pos
    }

    pub fn biome(&self) -> Option<u32> {
        (self.biome != NO_BIOME).then_some(u32::from(self.biome))
    }

    pub fn lacks_structures(&self) -> bool {
        self.flags & (KNOWN | STRUCTURES) == KNOWN
    }

    pub fn surface(&self) -> Option<i32> {
        self.has(FLAT).then_some(i32::from(self.top))
    }

    pub fn state(&self, y: i32) -> Option<BlockState> {
        let top = self.surface()?;
        if y >= top {
            return Some(BlockState::AIR);
        }
        (y == top - 1 && self.floor != 0).then(|| BlockState::from_report_id(self.floor))
    }

    pub fn floor(&self) -> Option<BlockState> {
        (self.has(FLAT) && self.floor != 0).then(|| BlockState::from_report_id(self.floor))
    }

    pub fn is_even(&self, y: i32) -> bool {
        self.has(WITHIN_BORDER) && self.lacks_structures() && self.floor != 0 && self.surface() == Some(y)
    }

    pub fn is_bright(&self, y: i32) -> bool {
        self.has(BRIGHT) && y == i32::from(self.top)
    }

    pub fn conducts(&self, y: i32) -> Option<bool> {
        let section = (y >> 4) - i32::from(self.min_section);
        let whole = 1u32.checked_shl(u32::try_from(section).ok()?)?;
        if self.solid & whole != 0 {
            return Some(true);
        }
        if self.open & whole != 0 {
            return Some(false);
        }
        let top = self.surface()?;
        if y >= top {
            return Some(false);
        }
        if (top - 1) >> 4 != y >> 4 {
            return None;
        }
        let layer = 1u16 << (y & 15);
        (self.solid_layers & layer != 0).then_some(true).or_else(|| (self.open_layers & layer != 0).then_some(false))
    }

    fn read_sections(&mut self, chunk: &Chunk) {
        self.min_section = (chunk.min_y >> 4) as i8;
        for (index, section) in (0..u32::BITS).zip(chunk.sections.iter()) {
            self.solid |= u32::from(section.conducts_everywhere()) << index;
            self.open |= u32::from(section.has_only_air()) << index;
        }
        self.biome = chunk.uniform_biome().and_then(|biome| u16::try_from(biome).ok()).unwrap_or(NO_BIOME);
    }

    fn read_surface(&mut self, chunk: &Chunk) {
        let Some(top) = chunk.uniform_height(HeightmapKind::WorldSurface).map(|height| height + 1).and_then(|top| i16::try_from(top).ok()) else {
            return;
        };
        self.top = top;
        self.set(FLAT, true);
        self.floor = 0;
        self.solid_layers = 0;
        self.open_layers = 0;
        let below = i32::from(top) - 1;
        let Some(section) = chunk.section_index(below).and_then(|index| chunk.sections.get(index)) else {
            return;
        };
        for y in 0..=(below & 15) as usize {
            let Some(state) = section.uniform_layer(y).filter(|state| !state.has_dynamic_shape()) else {
                continue;
            };
            let layers = if state.is_redstone_conductor() { &mut self.solid_layers } else { &mut self.open_layers };
            *layers |= 1 << y;
            if y == (below & 15) as usize {
                self.floor = state.id();
            }
        }
    }
}

pub struct SpawnGrid {
    order: Option<u64>,
    edges: [f64; 4],
    grounds: Vec<Ground>,
    index: PosMap<ChunkPos, u32>,
}

impl Default for SpawnGrid {
    fn default() -> SpawnGrid {
        SpawnGrid { order: None, edges: NO_EDGES, grounds: Vec::new(), index: PosMap::default() }
    }
}

impl SpawnGrid {
    fn at(&self, pos: ChunkPos) -> Option<&Ground> {
        self.index.get(&pos).and_then(|&at| self.grounds.get(at as usize))
    }

    fn at_mut(&mut self, pos: ChunkPos) -> Option<&mut Ground> {
        self.index.get(&pos).and_then(|&at| self.grounds.get_mut(at as usize))
    }

    fn reorder(&mut self, chunk_map: &ChunkMap) -> Vec<Ground> {
        let mut old = std::mem::take(&mut self.grounds);
        let index = std::mem::take(&mut self.index);
        self.grounds.reserve(chunk_map.spawn_candidate_count());
        self.index.reserve(chunk_map.spawn_candidate_count());
        chunk_map.each_spawn_candidate(|pos| {
            let kept = index.get(&pos).and_then(|&at| old.get_mut(at as usize));
            let ground = match kept {
                Some(kept) => Ground { inhabited: std::mem::take(&mut kept.inhabited), ..*kept },
                None => {
                    let mut ground = Ground::unread(pos);
                    ground.follow(chunk_map);
                    ground.follow_border(self.edges);
                    ground
                }
            };
            self.index.insert(pos, self.grounds.len() as u32);
            self.grounds.push(ground);
        });
        old.retain(|ground| ground.inhabited > 0);
        old
    }
}

impl Level {
    pub fn follow_spawn_chunks(&mut self) {
        let ([min_x, max_x], [min_z, max_z]) = self.border.edges();
        let edges = [min_x, max_x, min_z, max_z];
        if self.spawn_grid.edges != edges {
            self.spawn_grid.edges = edges;
            self.spawn_grid.grounds.iter_mut().for_each(|ground| ground.follow_border(edges));
        }
        match self.chunk_map.take_spawn_news() {
            SpawnNews::Everything => self.spawn_grid.grounds.iter_mut().for_each(|ground| ground.follow(&self.chunk_map)),
            SpawnNews::Chunks(chunks) => {
                for pos in chunks {
                    if let Some(ground) = self.spawn_grid.at_mut(pos) {
                        ground.follow(&self.chunk_map);
                    }
                }
            }
        }
        let order = self.chunk_map.spawn_order_version();
        if self.spawn_grid.order != Some(order) {
            self.spawn_grid.order = Some(order);
            for left in self.spawn_grid.reorder(&self.chunk_map) {
                self.chunks.inhabit(&left.pos, left.inhabited);
            }
        }
    }

    pub fn spawn_chunks(&self, mut wanted: impl FnMut(ChunkPos) -> bool) -> Vec<u32> {
        (0..).zip(&self.spawn_grid.grounds).filter(|(_, ground)| ground.has(TICKING) && wanted(ground.pos)).map(|(at, _)| at).collect()
    }

    fn ground_holds(&self, ground: &Ground) -> bool {
        self.chunks.quiet_since(ground.pos, ground.writes) && self.light.quiet_since(ground.pos, ground.lights)
    }

    pub fn enter_spawn_chunk(&mut self, at: u32, look: bool) -> Ground {
        let mut ground = self.spawn_grid.grounds[at as usize];
        ground.inhabited += 1;
        if look {
            if !self.ground_holds(&ground) {
                ground.forget_facts();
                ground.writes = self.chunks.writes();
                ground.lights = self.light.version();
            } else if !ground.has(KNOWN) {
                self.read_ground(&mut ground);
            }
        }
        self.spawn_grid.grounds[at as usize] = ground;
        ground
    }

    pub fn ground_at(&self, pos: ChunkPos) -> Ground {
        if let Some(ground) = self.spawn_grid.at(pos) {
            let mut ground = *ground;
            if !self.ground_holds(&ground) {
                ground.forget_facts();
            }
            return ground;
        }
        let mut ground = Ground::unread(pos);
        ground.follow(&self.chunk_map);
        let ([min_x, max_x], [min_z, max_z]) = self.border.edges();
        ground.follow_border([min_x, max_x, min_z, max_z]);
        ground
    }

    #[cfg(test)]
    pub fn fresh_ground(&self, pos: ChunkPos) -> Ground {
        let mut ground = self.ground_at(pos);
        ground.forget_facts();
        ground.writes = self.chunks.writes();
        ground.lights = self.light.version();
        self.read_ground(&mut ground);
        ground
    }

    #[cfg(test)]
    pub fn survey_spawn_chunks(&mut self) {
        let chunks: Vec<ChunkPos> = self.chunks.keys().copied().collect();
        let grounds: Vec<Ground> = chunks.into_iter().map(|pos| self.fresh_ground(pos)).collect();
        let index = (0..).zip(&grounds).map(|(at, ground)| (ground.pos, at)).collect();
        self.spawn_grid = SpawnGrid { grounds, index, ..SpawnGrid::default() };
    }

    fn read_ground(&self, ground: &mut Ground) {
        let inside = |axis: i32| (-WORLD_BOUND >> 4..WORLD_BOUND >> 4).contains(&axis);
        let Some(chunk) = self.loaded_chunk(ground.pos.0, ground.pos.1).filter(|_| inside(ground.pos.0) && inside(ground.pos.1)) else {
            return;
        };
        ground.set(KNOWN, true);
        ground.set(STRUCTURES, !self.structures.lacks_references(ground.pos));
        ground.read_sections(chunk);
        ground.read_surface(chunk);
        let bright = ground.surface().is_some_and(|top| self.is_bright_layer(ground.pos, top));
        ground.set(BRIGHT, bright);
    }

    fn is_bright_layer(&self, (x, z): ChunkPos, y: i32) -> bool {
        self.light.has_sky_light()
            && self.light.column((x, z)).is_none_or(|column| {
                (0..256).all(|at| {
                    let block = [(x << 4) + (at & 15), y, (z << 4) + (at >> 4)];
                    i32::from(column.light_value(LightLayer::Sky, block)) == OPEN_SKY && column.light_value(LightLayer::Block, block) == 0
                })
            })
    }

    pub(super) fn settle_inhabited(&mut self, pos: ChunkPos) {
        if let Some(ground) = self.spawn_grid.at_mut(pos) {
            let inhabited = std::mem::take(&mut ground.inhabited);
            self.chunks.inhabit(&pos, inhabited);
        }
    }

    pub fn inhabited_time(&self, pos: ChunkPos) -> Option<i64> {
        let waiting = self.spawn_grid.at(pos).map_or(0, |ground| ground.inhabited);
        self.chunks.get(&pos).map(|slot| slot.inhabited_time + i64::from(waiting))
    }
}
