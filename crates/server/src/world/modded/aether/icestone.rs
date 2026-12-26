//! `FreezingBlock`, `FreezingBehavior` and `IcestoneBlockEntity`: icestone freezes what is near it when a block event
//! happens close by, and leaves a frozen block that was broken alone for a while.

use calcite_data::block_recipes::{BlockConversion, ConversionKind};
use calcite_data::{BlockState, GameEvent, recipes};
use calcite_random::RandomSource;

use super::super::super::Level;
use super::super::super::block_entities::Data;
use super::super::super::blocks::{Pos, UPDATE_LIMIT};
use super::super::super::game_events::{BLOCK_DESTROY, BLOCK_PLACE, Context, containing};
use super::AetherEvent;

pub const FREEZABLE_UPDATE: &str = "aether:icestone_freezable_update";
const FLUID_PLACE: &str = "minecraft:fluid_place";
const ENTITY_PLACE: &str = "minecraft:entity_place";
const WATERLOGGED: &str = "waterlogged";
const SHELL: u32 = 1 | 2;
const VOLUME: u32 = SHELL | 16;
/// The whole part of the radius, the square root of 8.
const REACH: i32 = 2;
const RADIUS_SQUARED: i32 = 8;
const REFREEZE_TICKS_PER_HARDNESS: f32 = 200.0;
const THAW_DELAY: (i32, i32) = (60, 120);

/// The conversion an icestone would make of a state. The Java caches them without their biomes, and the last one wins.
fn frozen(state: BlockState) -> Option<(BlockState, Option<Box<str>>)> {
    let data = recipes();
    let matching = |recipe: &&BlockConversion| recipe.kind == ConversionKind::Icestone && recipe.ingredient.iter().any(|pair| pair.matches(state));
    let recipe = data.mods.conversions.iter().rev().find(matching)?;
    Some((recipe.result.result(state), recipe.function.clone()))
}

pub(super) fn is_freezable(state: BlockState) -> bool {
    frozen(state).is_some()
}

fn is_freezing_result(state: BlockState) -> bool {
    recipes().mods.conversions.iter().any(|recipe| recipe.kind == ConversionKind::Icestone && recipe.result.block == state.block())
}

impl Level {
    fn icestone_broken(&mut self, pos: Pos) -> Option<&mut Vec<(Pos, i32)>> {
        match &mut self.block_entity_mut(pos)?.data {
            Data::Icestone(icestone) => Some(&mut icestone.broken),
            _ => None,
        }
    }

    pub(in crate::world) fn tick_icestone(&mut self, pos: Pos) {
        let empty = matches!(self.block_entity(pos).map(|entity| &entity.data), Some(Data::Icestone(icestone)) if icestone.broken.is_empty());
        if empty {
            return;
        }
        let mut at = 0;
        while let Some(entry) = self.icestone_broken(pos).and_then(|broken| broken.get_mut(at)) {
            let left = entry.1;
            entry.1 -= 1;
            if left != 0 {
                at += 1;
                continue;
            }
            self.freeze_around(pos);
            if let Some(broken) = self.icestone_broken(pos).filter(|broken| at < broken.len()) {
                broken.remove(at);
            }
        }
    }

    /// `FreezingListener.handleGameEvent`.
    pub(in crate::world) fn icestone_heard(&mut self, pos: Pos, event: GameEvent, position: [f64; 3], context: &Context) {
        if [FREEZABLE_UPDATE, BLOCK_PLACE, FLUID_PLACE, ENTITY_PLACE].iter().any(|name| event == GameEvent::named(name)) {
            self.freeze_around(pos);
        } else if event == GameEvent::named(BLOCK_DESTROY)
            && let Some(state) = context.affected
            && is_freezing_result(state)
        {
            let (at, ticks) = (containing(position), (state.block().destroy_time() * REFREEZE_TICKS_PER_HARDNESS) as i32);
            if let Some(broken) = self.icestone_broken(pos) {
                broken.retain(|(known, _)| *known != at);
                broken.push((at, ticks));
            }
        }
    }

    /// `FreezingBehavior.freezeBlocks`, over a sphere of radius √8.
    fn freeze_around(&mut self, origin: Pos) {
        for x in (0..=REACH).rev() {
            let mut flags = SHELL;
            for z in (0..=REACH).rev() {
                if x * x + z * z > RADIUS_SQUARED {
                    continue;
                }
                self.freeze_quarters(origin, [x, 0, z], flags);
                flags = VOLUME;
                let mut flags = SHELL;
                for y in (0..=REACH).rev() {
                    if x * x + z * z + y * y > RADIUS_SQUARED {
                        continue;
                    }
                    self.freeze_quarters(origin, [x, y, z], flags);
                    self.freeze_quarters(origin, [x, -y, z], flags);
                    flags = VOLUME;
                }
            }
        }
        self.freeze_from(origin, origin, SHELL);
    }

    fn freeze_quarters(&mut self, origin: Pos, [x, y, z]: Pos, flags: u32) {
        for [dx, dy, dz] in [[x, y, z], [-z, y, x], [-x, y, -z], [z, y, -x]] {
            self.freeze_from([origin[0] + dx, origin[1] + dy, origin[2] + dz], origin, flags);
        }
    }

    /// `FreezingBlock.freezeFromRecipe`: a plant that holds water breaks first, and a waterlogged block is left alone.
    fn freeze_from(&mut self, pos: Pos, origin: Pos, flags: u32) {
        let state = self.block(pos);
        let fluid = state.fluid_block();
        let breaks = !fluid.is_air() && fluid.block() != state.block();
        if breaks && state.block().property(WATERLOGGED).is_some() {
            return;
        }
        let Some((result, function)) = frozen(if breaks { fluid } else { state }) else {
            return;
        };
        if breaks {
            self.destroy_block(pos, true, UPDATE_LIMIT);
        }
        if self.icestone_broken(origin).is_some_and(|broken| broken.iter().any(|&(at, ticks)| at == pos && ticks > 0)) {
            return;
        }
        self.set_block(pos, result, flags);
        if result.is_randomly_ticking() {
            let delay = self.random.next_int_in_range(THAW_DELAY.0, THAW_DELAY.1);
            self.schedule_tick(pos, result.block(), delay);
        }
        self.run_recipe_function(pos, function);
    }

    /// `BlockStateRecipeUtil.executeFunction`.
    pub(in crate::world) fn run_recipe_function(&mut self, pos: Pos, function: Option<Box<str>>) {
        if let Some(name) = function {
            self.queue_aether_event(AetherEvent::Function { pos, name });
        }
    }
}
