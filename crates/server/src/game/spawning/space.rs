use calcite_data::{BlockState, Direction};
use calcite_lighting::LightLayer;
use calcite_physics::SupportType;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_world::HeightmapKind;
use calcite_worldgen::feature::LevelReader;

use super::rules::is_thundering;
use crate::physics::{Aabb, Fluids, contains_any_liquid_in, no_collision_in};
use crate::world::interaction::within_bounds;
use crate::world::{Level, LightReader};

pub trait SpawnView: LightReader {
    fn block(&self, pos: [i32; 3]) -> BlockState;
    fn face_sturdy_up(&self, pos: [i32; 3]) -> bool;
    fn redstone_conductor(&self, pos: [i32; 3]) -> bool;
    fn collision_shape_full_block(&self, state: BlockState, pos: [i32; 3]) -> bool;
    fn brightness(&self, layer: LightLayer, pos: [i32; 3]) -> i32;
    fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32;
    fn biome_id(&self, pos: [i32; 3]) -> Option<u32>;
    fn sea_level(&self) -> i32;
    fn min_y(&self) -> i32;
    fn thundering(&self) -> bool;
    fn surface_slime_chance(&self, pos: [i32; 3]) -> f32;
    fn seed(&self) -> i64;
    fn inside_border(&self, x: f64, z: f64) -> bool;
    fn no_collision(&self, area: Aabb) -> bool;
    fn contains_any_liquid(&self, area: &Aabb) -> bool;
    /// `Level.isDarkOutside`.
    fn dark_outside(&self) -> bool;
    /// `StructureManager.getStructureWithPieceAt` for any of the listed structures or `#` tags.
    fn has_structure_piece_of(&self, pos: [i32; 3], entries: &[&str]) -> bool;
    /// Where the loaded chunks have block entities within this many blocks.
    fn block_entities_near(&self, pos: [i32; 3], radius: i32) -> Vec<[i32; 3]>;
    /// The item picking the block at a position gives, with its block entity's data.
    fn picked_item(&self, pos: [i32; 3]) -> calcite_items::ItemStack;
}

pub trait SpawnSpace: SpawnView {
    type Random: RandomSource;

    fn random(&mut self) -> &mut Self::Random;
}

impl SpawnView for Level {
    fn block(&self, pos: [i32; 3]) -> BlockState {
        Level::block(self, pos)
    }

    fn face_sturdy_up(&self, pos: [i32; 3]) -> bool {
        LevelReader::face_sturdy(self, Level::block(self, pos), pos, Direction::Up, SupportType::Full)
    }

    fn redstone_conductor(&self, pos: [i32; 3]) -> bool {
        LevelReader::redstone_conductor(self, Level::block(self, pos), pos)
    }

    fn collision_shape_full_block(&self, state: BlockState, pos: [i32; 3]) -> bool {
        LevelReader::collision_shape_full_block(self, state, pos)
    }

    fn brightness(&self, layer: LightLayer, pos: [i32; 3]) -> i32 {
        Level::brightness(self, layer, pos)
    }

    fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        Level::height(self, kind, x, z)
    }

    fn biome_id(&self, pos: [i32; 3]) -> Option<u32> {
        Level::biome_id(self, pos)
    }

    fn sea_level(&self) -> i32 {
        self.sea_level
    }

    fn min_y(&self) -> i32 {
        Level::min_y(self)
    }

    fn thundering(&self) -> bool {
        is_thundering(self)
    }

    fn surface_slime_chance(&self, pos: [i32; 3]) -> f32 {
        self.block_attribute(calcite_data::env_ids::SURFACE_SLIME_SPAWN_CHANCE, pos).float()
    }

    fn seed(&self) -> i64 {
        self.world_seed
    }

    fn inside_border(&self, x: f64, z: f64) -> bool {
        within_bounds(&self.border, x, z)
    }

    fn no_collision(&self, area: Aabb) -> bool {
        no_collision_in(self, area, Fluids::Pass)
    }

    fn contains_any_liquid(&self, area: &Aabb) -> bool {
        contains_any_liquid_in(self, area)
    }

    fn dark_outside(&self) -> bool {
        self.is_dark_outside()
    }

    fn has_structure_piece_of(&self, pos: [i32; 3], entries: &[&str]) -> bool {
        Level::has_structure_piece_of(self, pos, entries)
    }

    fn block_entities_near(&self, pos: [i32; 3], radius: i32) -> Vec<[i32; 3]> {
        let near = |block: &[i32; 3]| (0..3).map(|axis| (block[axis] - pos[axis]).pow(2)).sum::<i32>() <= radius * radius;
        ((pos[0] - radius) >> 4..=(pos[0] + radius) >> 4)
            .flat_map(|x| ((pos[2] - radius) >> 4..=(pos[2] + radius) >> 4).map(move |z| (x, z)))
            .flat_map(|chunk| self.chunk_block_entities(chunk))
            .map(|entity| entity.pos)
            .filter(near)
            .collect()
    }

    fn picked_item(&self, pos: [i32; 3]) -> calcite_items::ItemStack {
        self.clone_item_stack(pos, Level::block(self, pos), true)
    }
}

impl SpawnSpace for Level {
    type Random = LegacyRandom;

    fn random(&mut self) -> &mut LegacyRandom {
        &mut self.random
    }
}
