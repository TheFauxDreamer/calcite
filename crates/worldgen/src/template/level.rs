use calcite_data::{Block, BlockState};
use calcite_nbt::{Compound, Tag};

use crate::block_entity::BlockEntity;
use crate::chunk::ChunkEntity;
use crate::feature::traits::{Fluid, FluidKind};
use crate::feature::{FeatureLevel, Region, WorldgenRandom};
use crate::seeding::AnyRandom;
use crate::template::classes::{LiquidContainer, is_randomizable_container, liquid_container};
use crate::template::entities::{Bystanders, Nobody, SpawnedEntity};
use crate::template::states::{value, with};

const UPDATE_ALL: u32 = 3;
const GENERATING_INHABITED_TIME: i64 = 0;
const LOOT_TABLE_SEED: &str = "LootTableSeed";

pub trait TemplateLevel: FeatureLevel {
    fn set_barrier(&mut self, random: &mut Self::Random, position: [i32; 3]);

    fn load_block_entity(&mut self, position: [i32; 3], state: BlockState, tag: Compound, loot_seed: &mut dyn FnMut() -> i64);

    fn place_liquid(&mut self, random: &mut Self::Random, position: [i32; 3], state: BlockState, fluid: Fluid) -> bool;

    fn update_neighbors_at(&mut self, random: &mut Self::Random, position: [i32; 3], block: Block);

    fn set_changed(&mut self, position: [i32; 3]);

    /// Sets one saved value of the block entity at the position, if there is one.
    fn set_block_entity_value(&mut self, position: [i32; 3], key: &str, value: Tag);

    fn add_template_entity(&mut self, entity: SpawnedEntity);

    fn skip_entity(&mut self, id: &str);

    fn join(&mut self, entity: SpawnedEntity) -> Option<SpawnedEntity> {
        Some(entity)
    }

    fn bound_queens(&mut self, _area: [[f64; 3]; 2], _dungeon: [[f64; 3]; 2]) {}

    fn with_level_random<T>(&mut self, random: &mut Self::Random, draw: impl FnOnce(&mut AnyRandom) -> T) -> T;

    fn inhabited_time(&self, position: [i32; 3]) -> i64;

    fn with_bystanders<T>(&mut self, random: &mut Self::Random, draw: impl FnOnce(&mut AnyRandom, &dyn Bystanders) -> T) -> T {
        self.with_level_random(random, |level_random| draw(level_random, &Nobody))
    }

    fn structures_standing_at(&self, _position: [i32; 3]) -> Vec<usize> {
        Vec::new()
    }
}

impl TemplateLevel for Region<'_> {
    fn skip_entity(&mut self, id: &str) {
        self.log_warning(format!("Skipping Entity with id {id}"));
    }

    fn set_barrier(&mut self, _random: &mut WorldgenRandom, _position: [i32; 3]) {}

    fn load_block_entity(&mut self, position: [i32; 3], state: BlockState, mut tag: Compound, loot_seed: &mut dyn FnMut() -> i64) {
        let Some(kind) = state.block_entity_type() else {
            return;
        };
        if self.block_entity(position).is_none() {
            return;
        }
        if is_randomizable_container(kind) {
            tag.insert(LOOT_TABLE_SEED.to_owned(), Tag::Long(loot_seed()));
        }
        if let Some(entity) = self.block_entity(position) {
            *entity = BlockEntity::Loaded { kind, data: Box::new(tag) };
        }
    }

    fn place_liquid(&mut self, _random: &mut WorldgenRandom, position: [i32; 3], state: BlockState, fluid: Fluid) -> bool {
        match liquid_container(state.block()) {
            LiquidContainer::None | LiquidContainer::Inert => false,
            LiquidContainer::Waterlogged => waterlog(self, position, state, fluid, false),
            LiquidContainer::Slab => value(state, "type") != Some("double") && waterlog(self, position, state, fluid, false),
            LiquidContainer::Unlit => waterlog(self, position, state, fluid, true),
            LiquidContainer::Swallows => value(state, "waterlogged") != Some("true"),
        }
    }

    fn update_neighbors_at(&mut self, _random: &mut WorldgenRandom, _position: [i32; 3], _block: Block) {}

    fn set_changed(&mut self, _position: [i32; 3]) {}

    fn set_block_entity_value(&mut self, position: [i32; 3], key: &str, value: Tag) {
        if let Some(BlockEntity::Loaded { data, .. }) = self.block_entity(position) {
            data.insert(key.to_owned(), value);
        }
    }

    /// The crystals on Better End's pillars.
    fn add_template_entity(&mut self, entity: SpawnedEntity) {
        let SpawnedEntity { kind, position, tag: mut data, .. } = entity;
        let rotation = match data.get("Rotation") {
            Some(Tag::List(turns)) => std::array::from_fn(|index| turns.get(index).and_then(Tag::float_value).unwrap_or(0.0)),
            _ => [0.0; 2],
        };
        for held in ["id", "Pos", "Rotation"] {
            data.remove(held);
        }
        self.add_entity(ChunkEntity { kind, position, rotation, data });
    }

    fn with_level_random<T>(&mut self, _random: &mut WorldgenRandom, draw: impl FnOnce(&mut AnyRandom) -> T) -> T {
        draw(self.level_random())
    }

    fn inhabited_time(&self, _position: [i32; 3]) -> i64 {
        GENERATING_INHABITED_TIME
    }
}

fn waterlog(region: &mut Region, pos: [i32; 3], state: BlockState, fluid: Fluid, unlit: bool) -> bool {
    if value(state, "waterlogged") == Some("true") || !fluid.is_source_of(FluidKind::Water) {
        return false;
    }
    let mut placed = with(state, "waterlogged", "true");
    if unlit {
        placed = with(placed, "lit", "false");
    }
    region.set_block(pos, placed, UPDATE_ALL);
    region.schedule_fluid_tick(pos, FluidKind::Water);
    true
}
