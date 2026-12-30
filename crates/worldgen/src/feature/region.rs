use std::sync::OnceLock;

use calcite_data::{Block, BlockState, poi_type_of_state};

use crate::biome::Biome;
use crate::biome_manager::BiomeMask;
use crate::block_entity::BlockEntity;
use crate::chunk::{ChunkEntity, HeightmapKind, ProtoChunk};
use crate::feature::traits::{Fluid, FluidKind, fluid};
use crate::ticks::Tick;
use crate::providers::{Generation, GeneratorShape};
use crate::seeding::AnyRandom;
use calcite_random::{LegacyRandom, PositionalRandomFactory, RandomSource, XoroshiroRandom};

pub const UPDATE_KNOWN_SHAPE: u32 = 16;
const UNLIT_SKY: i32 = 15;
const BLOCK_ENTITY_TYPES: &str = "minecraft:block_entity_type";
const REGION_RANDOM: &str = "minecraft:worldgen_region_random";

struct Known {
    void_air: BlockState,
    brown_mushroom: Block,
    red_mushroom: Block,
    soul_sand: Block,
    magma_block: Block,
}

fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let block = |name: &str| Block::from_name(name).unwrap_or_else(|| panic!("the block {name} exists"));
        Known {
            void_air: block("minecraft:void_air").default_state(),
            brown_mushroom: block("minecraft:brown_mushroom"),
            red_mushroom: block("minecraft:red_mushroom"),
            soul_sand: block("minecraft:soul_sand"),
            magma_block: block("minecraft:magma_block"),
        }
    })
}

pub trait RegionLight {
    fn block_light(&self, position: [i32; 3]) -> i32;
    fn raw_brightness(&self, position: [i32; 3]) -> i32;
    fn sky_light(&self, position: [i32; 3]) -> i32;
}

pub struct Region<'a> {
    chunks: &'a mut [ProtoChunk],
    light: Option<&'a dyn RegionLight>,
    center: [i32; 2],
    min_y: i32,
    height: i32,
    sea_level: i32,
    seed: i64,
    possible_biomes: BiomeMask,
    uncached_biome: Option<&'a dyn Fn([i32; 3]) -> Biome>,
    generation: Generation,
    legacy: bool,
    level_random: Option<AnyRandom>,
    blacklisted: Vec<[[i32; 3]; 2]>,
    has_structures: [bool; 9],
    aether_terrain: bool,
    highest_floors: [i32; 9],
    gen_depth: i32,
    errors: Vec<String>,
    warnings: Vec<String>,
}

impl<'a> Region<'a> {
    pub fn new(seed: i64, shape: GeneratorShape, chunks: &'a mut [ProtoChunk]) -> Region<'a> {
        assert_eq!(chunks.len(), 9, "a region holds the 3x3 chunks around its center");
        let center = [chunks[4].x(), chunks[4].z()];
        let generation = shape.generation(chunks[4].min_y(), chunks[4].height());
        let sea_level = shape.sea_level;
        let mut possible_biomes = BiomeMask::empty();
        for chunk in chunks.iter() {
            chunk.add_possible_biomes(&mut possible_biomes);
        }
        let (min_y, height) = (chunks[4].min_y(), chunks[4].height());
        let highest_floors = std::array::from_fn(|index| chunks[index].highest_settled_floor());
        Region {
            chunks,
            light: None,
            center,
            min_y,
            height,
            sea_level,
            seed,
            possible_biomes,
            uncached_biome: None,
            generation,
            legacy: shape.legacy_random_source,
            level_random: None,
            blacklisted: Vec::new(),
            has_structures: [false; 9],
            aether_terrain: false,
            highest_floors,
            gen_depth: shape.height,
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn level_random(&mut self) -> &mut AnyRandom {
        let [x, z] = self.center;
        let (seed, legacy) = (self.seed, self.legacy);
        self.level_random.get_or_insert_with(|| {
            let mut world = if legacy {
                AnyRandom::Legacy(LegacyRandom::new(seed))
            } else {
                AnyRandom::Xoroshiro(XoroshiroRandom::new(seed))
            };
            world.fork_positional().from_hash_of(REGION_RANDOM).fork_positional().at(x << 4, 0, z << 4)
        })
    }

    pub fn gen_depth(&self) -> i32 {
        self.gen_depth
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn center(&self) -> [i32; 2] {
        self.center
    }

    pub fn sea_level(&self) -> i32 {
        self.sea_level
    }

    pub fn generation(&self) -> &Generation {
        &self.generation
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + self.height - 1
    }

    #[inline(always)]
    pub fn is_outside_build_height(&self, y: i32) -> bool {
        ((y - self.min_y) as u32) >= (self.height as u32)
    }

    pub fn chunks(&self) -> &[ProtoChunk] {
        self.chunks
    }

    #[inline(always)]
    fn index(&self, [x, _, z]: [i32; 3]) -> Option<usize> {
        let dx = (x >> 4) - self.center[0] + 1;
        let dz = (z >> 4) - self.center[1] + 1;
        ((dx as u32) < 3 && (dz as u32) < 3).then_some((dz * 3 + dx) as usize)
    }

    #[inline]
    pub fn block(&self, position: [i32; 3]) -> BlockState {
        let [x, y, z] = position;
        if self.is_outside_build_height(y) {
            return known().void_air;
        }
        match self.index(position) {
            Some(index) => self.chunks[index].block_state_in_bounds(x, y, z),
            None => BlockState::AIR,
        }
    }

    #[inline]
    pub fn section_block(&self, position: [i32; 3]) -> BlockState {
        let [x, y, z] = position;
        if self.is_outside_build_height(y) {
            return BlockState::AIR;
        }
        match self.index(position) {
            Some(index) => self.chunks[index].block_state_in_bounds(x, y, z),
            None => BlockState::AIR,
        }
    }

    pub fn blocks_around(&self, center: [i32; 3]) -> [BlockState; 27] {
        let [x, y, z] = center;
        if [x, y, z].into_iter().all(|value| (1..15).contains(&(value & 15)))
            && !self.is_outside_build_height(y)
            && let Some(index) = self.index(center)
        {
            let chunk = &self.chunks[index];
            return chunk.section(chunk.section_index(y)).blocks_around(x & 15, y & 15, z & 15);
        }
        std::array::from_fn(|cell| {
            let cell = cell as i32;
            self.block([x + cell % 3 - 1, y + cell / 3 % 3 - 1, z + cell / 9 - 1])
        })
    }

    pub fn fluid(&self, position: [i32; 3]) -> Fluid {
        fluid(self.block(position))
    }

    pub fn with_light(mut self, light: &'a dyn RegionLight) -> Region<'a> {
        self.light = Some(light);
        self
    }

    pub fn raw_brightness(&self, position: [i32; 3]) -> i32 {
        self.light.map_or(UNLIT_SKY, |light| light.raw_brightness(position))
    }

    pub fn sky_light(&self, position: [i32; 3]) -> i32 {
        self.light.map_or(UNLIT_SKY, |light| light.sky_light(position))
    }

    /// The boxes of the center chunk's structures that The Aether's features keep out of.
    pub fn with_blacklisted(mut self, boxes: Vec<[[i32; 3]; 2]>) -> Region<'a> {
        self.blacklisted = boxes;
        self
    }

    /// Which of the chunks have structures in them.
    pub fn with_structures(mut self, has_structures: [bool; 9]) -> Region<'a> {
        self.has_structures = has_structures;
        self
    }

    pub(super) fn has_structures(&self, position: [i32; 3]) -> bool {
        self.index(position).is_some_and(|index| self.has_structures[index])
    }

    /// Whether the terrain is made with The Aether's own noise settings.
    pub fn with_aether_terrain(mut self, aether_terrain: bool) -> Region<'a> {
        self.aether_terrain = aether_terrain;
        self
    }

    pub fn aether_terrain(&self) -> bool {
        self.aether_terrain
    }

    pub fn block_light(&self, position: [i32; 3]) -> i32 {
        self.light.map_or(0, |light| light.block_light(position))
    }

    pub fn is_empty_block(&self, position: [i32; 3]) -> bool {
        self.block(position).is_air()
    }

    #[inline]
    pub fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        match self.index([x, 0, z]) {
            Some(index) => self.chunks[index].first_available(kind, x & 15, z & 15),
            None => self.min_y,
        }
    }

    pub fn any_height_at_least(&self, kind: HeightmapKind, [min_x, min_z]: [i32; 2], [max_x, max_z]: [i32; 2], min_y: i32) -> bool {
        if min_x > max_x || min_z > max_z {
            return false;
        }
        if self.height(kind, (min_x + max_x) >> 1, (min_z + max_z) >> 1) >= min_y {
            return true;
        }
        for chunk_z in min_z >> 4..=max_z >> 4 {
            let dz = chunk_z - self.center[1] + 1;
            let z_from = (min_z.max(chunk_z << 4)) & 15;
            let z_to = (max_z.min((chunk_z << 4) + 15)) & 15;
            for chunk_x in min_x >> 4..=max_x >> 4 {
                let dx = chunk_x - self.center[0] + 1;
                if (dx as u32) >= 3 || (dz as u32) >= 3 {
                    if self.min_y >= min_y {
                        return true;
                    }
                    continue;
                }
                let index = (dz * 3 + dx) as usize;
                if kind == HeightmapKind::OceanFloorWg && self.highest_floors[index] < min_y {
                    continue;
                }
                let chunk = &self.chunks[index];
                let x_from = (min_x.max(chunk_x << 4)) & 15;
                let x_to = (max_x.min((chunk_x << 4) + 15)) & 15;
                for z in z_from..=z_to {
                    for x in x_from..=x_to {
                        if chunk.first_available(kind, x, z) >= min_y {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    pub fn with_uncached_biome(mut self, uncached_biome: &'a dyn Fn([i32; 3]) -> Biome) -> Region<'a> {
        self.uncached_biome = Some(uncached_biome);
        self
    }

    pub fn possible_biomes(&self) -> &BiomeMask {
        &self.possible_biomes
    }

    pub fn biome(&self, position: [i32; 3]) -> Biome {
        let [x, y, z] = position;
        match self.index(position) {
            Some(index) => self.chunks[index].biome(x, y, z),
            None => (self.uncached_biome.expect("biomes outside a region come from the level"))(position),
        }
    }

    #[inline]
    pub fn ensure_can_write(&self, position: [i32; 3]) -> bool {
        self.writable(position).is_some()
    }

    #[inline]
    fn writable(&self, position: [i32; 3]) -> Option<usize> {
        let index = self.index(position)?;
        let center = &self.chunks[4];
        let y = position[1];
        let outside = center.is_upgrading() && (y < center.generation_min_y() || y > center.generation_max_y());
        (!outside).then_some(index)
    }

    pub fn set_block(&mut self, position: [i32; 3], state: BlockState, flags: u32) -> bool {
        let Some(index) = self.writable(position) else {
            return false;
        };
        let [x, y, z] = position;
        let chunk = &mut self.chunks[index];
        let previous = chunk.set_block(x, y, z, state);
        if poi_type_of_state(u32::from(previous.id())) != poi_type_of_state(u32::from(state.id())) {
            chunk.note_poi_change((position, previous, state));
        }
        if state.has_block_entity() {
            if chunk.block_entities().get(&position).is_none_or(|entity| *entity == BlockEntity::Pending) {
                chunk.set_block_entity(position, BlockEntity::Pending);
            }
        } else if previous.has_block_entity() {
            chunk.remove_block_entity(position);
        }
        if flags & UPDATE_KNOWN_SHAPE == 0
            && let Some(marked) = post_process_position(state, position)
        {
            self.mark_for_post_processing(marked);
        }
        true
    }

    /// `ChunkAccess.setBlockState` straight on the chunk: no region bounds, block entities or post-processing marks.
    pub fn set_chunk_block(&mut self, position: [i32; 3], state: BlockState) {
        if let Some(index) = self.index(position) {
            let [x, y, z] = position;
            self.chunks[index].set_block(x, y, z, state);
        }
    }

    pub fn replace_chunk_block(&mut self, position: [i32; 3], state: BlockState) {
        if let Some(index) = self.index(position) {
            let [x, y, z] = position;
            let old = self.chunks[index].set_block(x, y, z, state);
            if old.has_block_entity() && old.block() != state.block() {
                self.chunks[index].remove_block_entity(position);
            }
        }
    }

    pub fn forget_block_entity(&mut self, position: [i32; 3]) {
        if let Some(index) = self.index(position) {
            self.chunks[index].remove_block_entity(position);
        }
    }

    pub fn primed_surface(&self, x: i32, z: i32) -> Option<i32> {
        let chunk = &self.chunks[self.index([x, 0, z])?];
        chunk.has_heightmap(HeightmapKind::WorldSurfaceWg).then(|| chunk.first_available(HeightmapKind::WorldSurfaceWg, x & 15, z & 15))
    }

    pub fn prime_worldgen_heights(&mut self, [x, z]: [i32; 2]) {
        if let Some(index) = self.index([x << 4, 0, z << 4]) {
            self.chunks[index].prime_heightmaps(&HeightmapKind::WORLDGEN);
        }
    }

    #[inline]
    pub fn set_section_block(&mut self, position: [i32; 3], state: BlockState) {
        if let Some(index) = self.index(position) {
            let [x, y, z] = position;
            self.chunks[index].set_block_state(x, y, z, state);
        }
    }

    pub(crate) fn place_ore_column_fast(
        &mut self,
        def: &crate::feature::defs::OreDef,
        random: &mut crate::feature::random::WorldgenRandom,
        x: i32,
        z: i32,
        y_min: i32,
        y_max: i32,
        skip_air: bool,
        last_hit: &mut (BlockState, usize),
        last_miss: &mut Option<BlockState>,
    ) -> Option<u32> {
        if self.chunks[4].is_upgrading() {
            return None;
        }
        let chunk_idx = self.index([x, y_min, z])?;
        let min_y = self.min_y;
        let max_y = self.max_y();
        let y_lo = y_min.max(min_y);
        let y_hi = y_max.min(max_y);
        if y_lo > y_hi {
            return Some(0);
        }
        let min_sec = min_y >> 4;
        let lx = x & 15;
        let lz = z & 15;
        let mut placed = 0u32;
        if def.discard_chance <= 0.0 {
            let chunk = &mut self.chunks[chunk_idx];
            let mut y = y_lo;
            while y <= y_hi {
                let sec_y = y >> 4;
                let ly_lo = y & 15;
                let end_y = y_hi.min((sec_y << 4) + 15);
                let ly_hi = end_y & 15;
                let sec = chunk.section_mut((sec_y - min_sec) as usize);
                placed += sec.place_ore_span(lx, lz, ly_lo, ly_hi, skip_air, |state| {
                    if *last_miss == Some(state) {
                        return None;
                    }
                    if last_hit.1 != usize::MAX && state == last_hit.0 {
                        return Some(def.targets[last_hit.1].state.get());
                    }
                    let found = def.targets.iter().position(|target| target.target.test(state, [x, y, z], random));
                    match found {
                        Some(idx) => {
                            *last_hit = (state, idx);
                            Some(def.targets[idx].state.get())
                        }
                        None => {
                            *last_miss = Some(state);
                            None
                        }
                    }
                });
                y = end_y + 1;
            }
            return Some(placed);
        }
        let mut y = y_lo;
        while y <= y_hi {
            let sec_y = y >> 4;
            let ly_lo = y & 15;
            let end_y = y_hi.min((sec_y << 4) + 15);
            let ly_hi = end_y & 15;
            let sec_idx = (sec_y - min_sec) as usize;
            if skip_air && self.chunks[chunk_idx].section(sec_idx).has_only_air() {
                y = end_y + 1;
                continue;
            }
            let base_y = sec_y << 4;
            for ly in ly_lo..=ly_hi {
                let state = self.chunks[chunk_idx].section(sec_idx).block_state(lx, ly, lz);
                if *last_miss == Some(state) {
                    continue;
                }
                let cy = base_y + ly;
                let position = [x, cy, z];
                let matched = if last_hit.1 != usize::MAX && state == last_hit.0 {
                    Some(last_hit.1)
                } else {
                    let found = def.targets.iter().position(|target| target.target.test(state, position, random));
                    match found {
                        Some(idx) => *last_hit = (state, idx),
                        None => *last_miss = Some(state),
                    }
                    found
                };
                if let Some(idx) = matched {
                    let keep = (def.discard_chance < 1.0 && random.next_float() >= def.discard_chance)
                        || !calcite_data::Direction::ALL
                            .iter()
                            .any(|dir| self.section_block(dir.relative(position)).is_air());
                    if keep {
                        self.chunks[chunk_idx].set_block_state(x, cy, z, def.targets[idx].state.get());
                        placed += 1;
                    }
                }
            }
            y = end_y + 1;
        }
        Some(placed)
    }

    pub fn safe_set_block(&mut self, position: [i32; 3], state: BlockState, can_replace: impl Fn(BlockState) -> bool) {
        if can_replace(self.block(position)) {
            self.set_block(position, state, 2);
        }
    }

    pub fn mark_above_for_post_processing(&mut self, [x, y, z]: [i32; 3]) {
        for above in y + 1..=y + 2 {
            if self.block([x, above, z]).is_air() {
                return;
            }
            self.mark_for_post_processing([x, above, z]);
        }
    }

    pub fn schedule_block_tick(&mut self, position: [i32; 3], block: Block) {
        if let Some(index) = self.index(position) {
            let tick = Tick { kind: block.id(), position, priority: 0, delay: 0 };
            self.chunks[index].block_ticks_mut().schedule(tick);
        }
    }

    pub fn has_block_tick(&self, position: [i32; 3], block: Block) -> bool {
        self.index(position).is_some_and(|index| self.chunks[index].block_ticks().has(block.id(), position))
    }

    pub fn schedule_fluid_tick(&mut self, position: [i32; 3], fluid: FluidKind) {
        if let Some(index) = self.index(position) {
            let tick = Tick { kind: fluid as u16, position, priority: 0, delay: 0 };
            self.chunks[index].fluid_ticks_mut().schedule(tick);
        }
    }

    pub fn block_entity_ref(&self, position: [i32; 3]) -> Option<&BlockEntity> {
        let index = self.index(position)?;
        self.chunks[index].block_entity(position)
    }

    pub fn block_entity(&mut self, position: [i32; 3]) -> Option<&mut BlockEntity> {
        let index = self.index(position)?;
        let state = self.block(position);
        let chunk = &mut self.chunks[index];
        let entity = chunk.block_entity_mut(position)?;
        if *entity == BlockEntity::Pending {
            *entity = loaded(state)?;
        }
        chunk.note_created_block_entity(position);
        chunk.block_entity_mut(position)
    }

    pub fn add_entity(&mut self, entity: ChunkEntity) {
        let [x, y, z] = entity.position.map(|value| value.floor() as i32);
        if let Some(index) = self.index([x, y, z]) {
            self.chunks[index].add_entity(entity);
        }
    }

    pub fn log_error(&mut self, message: String) {
        self.errors.push(message);
    }

    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }

    pub fn log_warning(&mut self, message: String) {
        self.warnings.push(message);
    }

    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    pub(super) fn in_blacklisted(&self, position: [i32; 3]) -> bool {
        self.blacklisted.iter().any(|[min, max]| (0..3).all(|axis| (min[axis]..=max[axis]).contains(&position[axis])))
    }

    pub fn mark_for_post_processing(&mut self, position: [i32; 3]) {
        if let Some(index) = self.index(position) {
            let [x, y, z] = position;
            self.chunks[index].mark_for_post_processing(x, y, z);
        }
    }
}

fn loaded(state: BlockState) -> Option<BlockEntity> {
    static KINDS: OnceLock<[u16; 4]> = OnceLock::new();
    let [chest, spawner, beehive, gateway] = *KINDS.get_or_init(|| {
        let registry = calcite_data::registry(BLOCK_ENTITY_TYPES).expect("block entity types are a registry");
        let id = |name: &str| registry.id_of(name).unwrap_or_else(|| panic!("{name} is a block entity type")) as u16;
        [id("minecraft:chest"), id("minecraft:mob_spawner"), id("minecraft:beehive"), id("minecraft:end_gateway")]
    });
    let kind = state.block_entity_type()?;
    Some(if kind == chest {
        BlockEntity::Container { kind, loot_table: None }
    } else if kind == spawner {
        BlockEntity::Spawner { entity: None }
    } else if kind == beehive {
        BlockEntity::Beehive { bees: Vec::new() }
    } else if kind == gateway {
        BlockEntity::Gateway { exit: None, exact: false }
    } else {
        BlockEntity::Other(kind)
    })
}

fn post_process_position(state: BlockState, [x, y, z]: [i32; 3]) -> Option<[i32; 3]> {
    let known = known();
    let block = state.block();
    if block == known.brown_mushroom || block == known.red_mushroom {
        Some([x, y, z])
    } else if block == known.soul_sand || block == known.magma_block {
        Some([x, y + 1, z])
    } else {
        None
    }
}
