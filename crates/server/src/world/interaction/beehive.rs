use std::sync::LazyLock;

use crate::world::modded::betterend::shears_like_vanilla;
use super::super::fluids::FLUID_PICKUP;
use super::super::game_events::Context;
use calcite_data::{BlockState, Direction};
use calcite_items::{ItemStack, Patch};
use calcite_physics::{BooleanOp, VoxelShape, block_collision_shape, box_shape, join_is_not_empty};

use super::super::Level;
use super::super::block_entities::{Data, ReleaseStatus, set_block_state_property};
use super::super::blocks::{Pos, UPDATE_ALL, item_named, sound_event};
use super::campfire::is_lit_campfire;
use super::two_part::Breaker;
use super::using::{BlockUse, Fill, FillRule, Hand, Outcome};
use super::{Effect, NotPorted, value, with};

const HONEY_LEVEL: &str = "honey_level";
const FULL: i32 = 5;
const SMOKE_DEPTH: i32 = 5;
const HARVEST: &str = "minecraft:harvest/beehive";

const SHEAR: &str = "minecraft:shear";
static SHEARS: LazyLock<u32> = LazyLock::new(|| item_named("minecraft:shears"));
static GLASS_BOTTLE: LazyLock<u32> = LazyLock::new(|| item_named("minecraft:glass_bottle"));
static HONEY_BOTTLE: LazyLock<u32> = LazyLock::new(|| item_named("minecraft:honey_bottle"));
static SHEAR_SOUND: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.beehive.shear"));
static BOTTLE_FILL: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:item.bottle.fill"));
static VIRTUAL_POST: LazyLock<VoxelShape> = LazyLock::new(|| box_shape([0.375, 0.0, 0.375], [0.625, 1.0, 0.625]));

fn honey(state: BlockState) -> i32 {
    value(state, HONEY_LEVEL).and_then(|level| level.parse().ok()).unwrap_or(0)
}

pub struct HiveInfo {
    pub block: u16,
    pub occupants: usize,
    pub honey: i32,
    pub sedated: bool,
}

impl Level {
    pub fn hives_in(&self, chunk: (i32, i32)) -> Vec<Pos> {
        let entities = self.chunk_block_entities(chunk).into_iter();
        entities.filter(|entity| matches!(entity.data, Data::Beehive(_))).map(|entity| entity.pos).collect()
    }

    pub fn hive_at(&self, pos: Pos) -> Option<HiveInfo> {
        let Some(Data::Beehive(hive)) = self.block_entity(pos).map(|entity| &entity.data) else {
            return None;
        };
        let state = self.block(pos);
        Some(HiveInfo { block: state.block().id(), occupants: hive.bees.len(), honey: honey(state), sedated: self.is_smokey(pos) })
    }

    pub fn is_smokey(&self, pos: Pos) -> bool {
        for depth in 1..=SMOKE_DEPTH {
            let below = [pos[0], pos[1] - depth, pos[2]];
            let state = self.block(below);
            if is_lit_campfire(state) {
                return true;
            }
            if join_is_not_empty(&VIRTUAL_POST, &block_collision_shape(state, self, pos), BooleanOp::AND) {
                return is_lit_campfire(self.block(Direction::Down.relative(below)));
            }
        }
        false
    }

    pub(in crate::world) fn beehive_will_destroy(&mut self, pos: Pos, state: BlockState, breaker: &Breaker) -> Result<(), NotPorted> {
        let has_bees = self.beehive_has_bees(pos);
        if !breaker.prevents_drops || !breaker.block_drops || !self.is_beehive(pos) || !has_bees && honey(state) == 0 {
            return Ok(());
        }
        let stack = ItemStack::new(state.block().item(), 1, Patch::default());
        let mut stack = match self.block_entity(pos) {
            Some(entity) => entity.with_components(stack),
            None => stack,
        };
        set_block_state_property(&mut stack, state, HONEY_LEVEL);
        self.drop_item(pos.map(f64::from), stack);
        Ok(())
    }

    pub fn beehive_destroyed(&mut self, pos: Pos, state: BlockState) {
        self.update_neighbour_for_output_signal(pos, state.block());
    }

    /// Friends & Foes' `BeekeeperWorkTask.harvestHoney`, its block part: a full hive (any `BeehiveBlock`) is emptied,
    /// with no bees let out and no game event. Gives the hive as it was, if it was full.
    pub fn empty_hive_for_beekeeper(&mut self, pos: Pos) -> Option<BlockState> {
        let state = self.block(pos);
        if value(state, HONEY_LEVEL).is_none() || honey(state) != FULL {
            return None;
        }
        self.reset_honey(state, pos);
        Some(state)
    }

    /// `BeehiveBlock.dropHoneycomb` with a new pair of shears and no entity, as the beekeeper's task calls it.
    pub fn drop_honeycomb_for_beekeeper(&mut self, state: BlockState, pos: Pos) {
        let tool = ItemStack::new(*SHEARS, 1, Patch::default());
        for drop in self.interact_loot(HARVEST, state, pos, &tool) {
            self.pop_resource(pos, drop);
        }
    }

    pub(in crate::world) fn reset_honey(&mut self, state: BlockState, pos: Pos) {
        self.set_block(pos, with(state, HONEY_LEVEL, "0"), UPDATE_ALL);
    }
}

pub fn harvest_hive(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> Result<BlockUse, NotPorted> {
    let Some(stack) = hand.held.filter(|stack| honey(state) >= FULL && (shears_like_vanilla(stack) || stack.item == *GLASS_BOTTLE)) else {
        return Ok(BlockUse::TryEmptyHand);
    };
    let smokey = level.is_smokey(pos);
    let outcome = if shears_like_vanilla(stack) {
        let tool = stack.clone();
        for drop in level.interact_loot(HARVEST, state, pos, &tool) {
            level.pop_resource(pos, drop);
        }
        level.play_sound_at(*SHEAR_SOUND, hand.position, 1.0, 1.0, false);
        level.block_game_event(SHEAR, pos, Context::of(hand.source, None));
        Outcome {
            item_used: Some(stack.item),
            wears: 1,
            ..Outcome::default()
        }
    } else {
        level.play_sound_at(*BOTTLE_FILL, hand.position, 1.0, 1.0, true);
        level.block_game_event(FLUID_PICKUP, pos, Context::of(hand.source, None));
        Outcome {
            item_used: Some(stack.item),
            fills: Some(Fill {
                filled: ItemStack::new(*HONEY_BOTTLE, 1, Patch::default()),
                rule: FillRule::Shrinking,
            }),
            ..Outcome::default()
        }
    };
    if smokey {
        level.reset_honey(state, pos);
    } else {
        if level.beehive_has_bees(pos) {
            level.queue_effect(Effect::AngerBees(pos));
        }
        level.reset_honey(state, pos);
        level.release_hive(pos, state, ReleaseStatus::Emergency, hand.source.map(|source| source.uuid));
    }
    level.drain_events(effects);
    Ok(BlockUse::Used(outcome))
}
