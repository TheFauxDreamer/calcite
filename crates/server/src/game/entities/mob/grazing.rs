use calcite_ai::{GrazerView, Grazed, adjusted_tick_delay};
use calcite_data::tags;
use calcite_protocol::play;

use super::view::MobCtx;
use crate::game::entities::tick::Effect;

const BLOCK_REGISTRY: &str = "minecraft:block";
const EDIBLE_FOR_SHEEP: &str = "minecraft:edible_for_sheep";
const GRASS_BLOCK: &str = "minecraft:grass_block";
const SHORT_GRASS: &str = "minecraft:short_grass";
const EAT_EVENT: u8 = 10;

impl MobCtx<'_> {
    fn sheepuff(&self) -> bool {
        calcite_data::entity_types()[self.kind].name == super::aether::sheepuff::SHEEPUFF
    }
}

impl GrazerView for MobCtx<'_> {
    fn grazing_chance(&self, chance: i32) -> i32 {
        if self.sheepuff() { chance } else { adjusted_tick_delay(false, chance) }
    }

    fn edible(&self, block: [i32; 3]) -> bool {
        let state = self.me.world.block_state(self.me.level, block);
        if self.sheepuff() {
            return state.block().name() == SHORT_GRASS;
        }
        tags()
            .get(BLOCK_REGISTRY, EDIBLE_FOR_SHEEP)
            .is_some_and(|blocks| blocks.contains(&u32::from(state.block().id())))
    }

    fn grass(&self, block: [i32; 3]) -> bool {
        self.me.world.block_state(self.me.level, block).block().name() == if self.sheepuff() { super::aether::GRASS } else { GRASS_BLOCK }
    }

    fn start_eating(&mut self) {
        self.effects.push(Effect::ToTrackers(play::entity_event(self.id, EAT_EVENT)));
    }

    fn graze(&mut self, block: [i32; 3], grazed: Grazed) {
        self.effects.push(Effect::Graze(block, grazed));
    }
}
