//! What mods read of chunks and block states: frozen chunk copies for `on_chunk_load` and `on_chunk_save`, and the
//! table of block-state facts behind `Server::block_states`.

use std::sync::Arc;

use calcite_data::{BlockState, Property};
use calcite_mod_api::host::{Kind, Notice};
use calcite_mod_api::{BlockStateInfo, ChunkData, ChunkEvent, LevelId};
use calcite_physics::{BlockGetter, BooleanOp, CollisionContext, VoxelShape, collision_shape, join_is_not_empty, outline_shape};
use calcite_world::Chunk;

const BLOCK_REGISTRY: &str = "minecraft:block";
use crate::world::{ChunkNote, ChunkNoteKind};

use super::super::Game;
use crate::mods as host;

/// A chunk as it was when the event fired. The level's own copy changes on, copying the sections it writes to.
struct Snapshot(Arc<Chunk>);

impl ChunkData for Snapshot {
    fn x(&self) -> i32 {
        self.0.x
    }

    fn z(&self) -> i32 {
        self.0.z
    }

    fn min_y(&self) -> i32 {
        self.0.min_y
    }

    fn section_count(&self) -> usize {
        self.0.sections.len()
    }

    fn section_has_only_air(&self, index: usize) -> bool {
        self.0.sections.get(index).is_none_or(calcite_world::Section::has_only_air)
    }

    fn block(&self, x: usize, y: i32, z: usize) -> u32 {
        u32::from(self.0.block(x, y, z).id())
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.biome([x, y, z])
    }

    fn light_sources(&self) -> Vec<[i32; 3]> {
        let chunk = &self.0;
        let mut found = Vec::new();
        for (index, section) in chunk.sections.iter().enumerate() {
            if section.has_only_air() {
                continue;
            }
            let base_y = chunk.min_y + index as i32 * 16;
            for y in 0..16usize {
                for z in 0..16usize {
                    for x in 0..16usize {
                        let id = section.blocks.get((y << 8) | (z << 4) | x);
                        let emits = u16::try_from(id).ok().and_then(BlockState::from_id).is_some_and(|state| state.light().emission() != 0);
                        if emits {
                            found.push([chunk.x * 16 + x as i32, base_y + y as i32, chunk.z * 16 + z as i32]);
                        }
                    }
                }
            }
        }
        found
    }
}

/// `EmptyBlockGetter.INSTANCE`: air everywhere.
struct Nothing;

impl BlockGetter for Nothing {
    fn block_state(&self, _pos: [i32; 3]) -> BlockState {
        BlockState::from_id(0).expect("state 0 is air")
    }
}

/// `Block.isShapeFullBlock`: the shape fills exactly the unit cube.
fn is_full_block(shape: &VoxelShape) -> bool {
    !join_is_not_empty(&VoxelShape::block(), shape, BooleanOp::NOT_SAME)
}

fn property_value(state: BlockState, property: Property) -> String {
    state.value(property).and_then(|index| property.values().get(index)).map_or_else(String::new, |value| (*value).to_owned())
}

/// Every block state's facts, by state id.
pub(super) fn block_states() -> Vec<BlockStateInfo> {
    let tags = calcite_data::tags();
    let mut tags_by_block: Vec<Vec<String>> = vec![Vec::new(); calcite_data::Block::count()];
    for name in tags.names(BLOCK_REGISTRY) {
        for &block in tags.get(BLOCK_REGISTRY, name).unwrap_or_default() {
            if let Some(list) = tags_by_block.get_mut(block as usize) {
                list.push(name.to_owned());
            }
        }
    }
    let context = CollisionContext::empty();
    (0..BlockState::count())
        .filter_map(|id| BlockState::from_id(id as u16))
        .map(|state| {
            let block = state.block();
            let light = state.light();
            BlockStateInfo {
                block: block.name().to_owned(),
                properties: block.properties().map(|property| (property.name().to_owned(), property_value(state, property))).collect(),
                default_state: block.default_state() == state,
                air: state.is_air(),
                light_emission: light.emission(),
                can_occlude: light.can_occlude(),
                propagates_skylight_down: light.propagates_skylight_down(),
                has_fluid: state.has_fluid(),
                has_collision: !collision_shape(state, &Nothing, [0, 0, 0], &context).is_empty(),
                full_block_shape: is_full_block(&outline_shape(state, &Nothing, [0, 0, 0], &context)),
                tags: tags_by_block.get(usize::from(block.id())).cloned().unwrap_or_default(),
            }
        })
        .collect()
}

impl Game {
    /// Hands the mods the chunks that joined a level or were saved since the last call, in the order they did.
    pub(in crate::game) fn mods_chunk_events(&mut self) {
        let mut notes: Vec<(usize, ChunkNote)> = Vec::new();
        for (index, level) in self.shared.world.levels.iter_mut().enumerate() {
            if let Some(pending) = level.chunk_notes.as_mut() {
                notes.extend(pending.drain(..).map(|note| (index, note)));
            }
        }
        for (index, note) in notes {
            let event = ChunkEvent { level: LevelId(self.shared.world.levels[index].name.clone()), chunk: Arc::new(Snapshot(note.chunk)), generated: note.kind == ChunkNoteKind::Generated };
            let (kind, doing) = match note.kind {
                ChunkNoteKind::Saved => (Kind::ChunkSave, "seeing a chunk save"),
                _ => (Kind::ChunkLoad, "seeing a chunk load"),
            };
            let mut view = self.mods_view();
            host::each::<()>(kind, doing, |loaded| {
                let notice = if kind == Kind::ChunkSave { Notice::ChunkSave(&event) } else { Notice::ChunkLoad(&event) };
                loaded.notify(&mut view, &notice);
                None
            });
        }
    }
}
