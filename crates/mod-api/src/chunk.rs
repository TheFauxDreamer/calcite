//! Chunks and block states as a mod reads them: frozen copies a mod's own threads can keep, and the facts about each
//! block state that Fabric mods ask `BlockState` for.

use std::sync::Arc;

/// A full chunk's blocks and biomes as they were when the event fired. Any thread may read it; the server keeps
/// changing its own copy.
pub trait ChunkData: Send + Sync {
    /// The chunk's x, in chunks.
    fn x(&self) -> i32;

    /// The chunk's z, in chunks.
    fn z(&self) -> i32;

    /// `getMinY`: the lowest block y of the level.
    fn min_y(&self) -> i32;

    /// `getSections().length`: sections of 16 blocks from `min_y` up.
    fn section_count(&self) -> usize;

    /// `LevelChunkSection.hasOnlyAir` for the section at `index`, counted from the bottom.
    fn section_has_only_air(&self, index: usize) -> bool;

    /// The id of the block state at chunk-relative `x` and `z` (0 to 15) and level `y`, as an index into
    /// [`Server::block_states`](crate::Server::block_states): `ChunkAccess.getBlockState`, so air outside the sections.
    fn block(&self, x: usize, y: i32, z: usize) -> u32;

    /// `ChunkAccess.getBiome(x, y, z)` with `y` clamped into the level: an index into
    /// [`Server::biome_names`](crate::Server::biome_names).
    fn biome(&self, x: i32, y: i32, z: i32) -> u32;

    /// `ChunkAccess.findBlockLightSources`: the level positions of blocks that emit light, sections from the bottom,
    /// then y, z and x.
    fn light_sources(&self) -> Vec<[i32; 3]>;
}

/// A shared [`ChunkData`].
pub type ChunkSnapshot = Arc<dyn ChunkData>;

/// A chunk as stored on disk, read whatever its status, for mods that build from saved chunks the way they would
/// from loaded ones.
pub struct SavedChunk {
    /// The blocks and biomes of its sections; air and plains where it has none.
    pub chunk: ChunkSnapshot,
    /// `xPos` and `zPos` as stored.
    pub stored_pos: (i32, i32),
    /// Whether any section has `block_states`.
    pub has_block_states: bool,
    /// Each entry of `sections` in stored order: its `BlockLight` and `SkyLight` arrays where present.
    pub light: Vec<(Option<Vec<u8>>, Option<Vec<u8>>)>,
}

/// A level's saved chunks, readable from any thread: `IOWorker.load`, so a save not yet written counts.
pub trait SavedChunks: Send + Sync {
    /// The chunk at `x` and `z`; `None` when none was saved, an error when the region file cannot be read.
    fn read(&self, x: i32, z: i32) -> Result<Option<SavedChunk>, String>;

    /// A chunk that was never generated, as far as the generator's biome steps take it: all air, with the biomes the
    /// level's generator gives each block (`ChunkStatus.BIOMES` on an empty proto chunk). Nothing is saved.
    fn biomes_only(&self, x: i32, z: i32) -> Option<ChunkSnapshot>;
}

/// What `BlockState` answers about one state, at the default `BlockGetter` (`EmptyBlockGetter`, `BlockPos.ZERO`) where
/// the answer takes one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockStateInfo {
    /// The block, such as `minecraft:oak_stairs`.
    pub block: String,
    /// Each property's name and its value's `getSerializedName`, in the block's property order.
    pub properties: Vec<(String, String)>,
    /// Whether it is its block's `defaultBlockState`.
    pub default_state: bool,
    /// `isAir`.
    pub air: bool,
    /// `getLightEmission`.
    pub light_emission: u8,
    /// `canOcclude`.
    pub can_occlude: bool,
    /// `propagatesSkylightDown`.
    pub propagates_skylight_down: bool,
    /// `!getFluidState().isEmpty()`.
    pub has_fluid: bool,
    /// `!getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).isEmpty()`.
    pub has_collision: bool,
    /// `Block.isShapeFullBlock(getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO))`.
    pub full_block_shape: bool,
    /// The block tags it is in, such as `minecraft:beacon_base_blocks`.
    pub tags: Vec<String>,
}
