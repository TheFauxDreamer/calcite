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

/// How far something freezes: the whole part of the radius, and its square rounded down.
struct Cold {
    kind: ConversionKind,
    reach: i32,
    radius_squared: i32,
}

/// An icestone's radius is the square root of 8.
const ICESTONE: Cold = Cold { kind: ConversionKind::Icestone, reach: 2, radius_squared: 8 };
/// An ice accessory's is 1.9.
const ACCESSORY: Cold = Cold { kind: ConversionKind::Accessory, reach: 1, radius_squared: 3 };
const REFREEZE_TICKS_PER_HARDNESS: f32 = 200.0;
const THAW_DELAY: (i32, i32) = (60, 120);

/// The conversion an icestone would make of a state. The Java caches them without their biomes, and the last one wins.
fn frozen(state: BlockState, kind: ConversionKind) -> Option<(BlockState, Option<Box<str>>)> {
    let data = recipes();
    let matching = |recipe: &&BlockConversion| recipe.kind == kind && recipe.ingredient.iter().any(|pair| pair.matches(state));
    let recipe = data.mods.conversions.iter().rev().find(matching)?;
    Some((recipe.result.result(state), recipe.function.clone()))
}

pub(super) fn is_freezable(state: BlockState) -> bool {
    frozen(state, ConversionKind::Icestone).is_some()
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

    fn freeze_around(&mut self, origin: Pos) {
        self.freeze_sphere(origin, &ICESTONE);
    }

    /// `FreezingAccessory.freezeTick`'s blocks: how many froze.
    pub fn freeze_around_wearer(&mut self, origin: Pos) -> i32 {
        self.freeze_sphere(origin, &ACCESSORY)
    }

    /// `FreezingBehavior.freezeBlocks`.
    fn freeze_sphere(&mut self, origin: Pos, cold: &Cold) -> i32 {
        let mut count = 0;
        for x in (0..=cold.reach).rev() {
            let mut flags = SHELL;
            for z in (0..=cold.reach).rev() {
                if x * x + z * z > cold.radius_squared {
                    continue;
                }
                count += self.freeze_quarters(origin, [x, 0, z], flags, cold);
                flags = VOLUME;
                let mut flags = SHELL;
                for y in (0..=cold.reach).rev() {
                    if x * x + z * z + y * y > cold.radius_squared {
                        continue;
                    }
                    count += self.freeze_quarters(origin, [x, y, z], flags, cold);
                    count += self.freeze_quarters(origin, [x, -y, z], flags, cold);
                    flags = VOLUME;
                }
            }
        }
        count + self.freeze_from(origin, origin, SHELL, cold)
    }

    fn freeze_quarters(&mut self, origin: Pos, [x, y, z]: Pos, flags: u32, cold: &Cold) -> i32 {
        [[x, y, z], [-z, y, x], [-x, y, -z], [z, y, -x]]
            .into_iter()
            .map(|[dx, dy, dz]| self.freeze_from([origin[0] + dx, origin[1] + dy, origin[2] + dz], origin, flags, cold))
            .sum()
    }

    /// `FreezingBlock.freezeFromRecipe`: a plant that holds water breaks first, and a waterlogged block is left alone.
    fn freeze_from(&mut self, pos: Pos, origin: Pos, flags: u32, cold: &Cold) -> i32 {
        let state = self.block(pos);
        let fluid = state.fluid_block();
        let breaks = !fluid.is_air() && fluid.block() != state.block();
        if breaks && state.block().property(WATERLOGGED).is_some() {
            return 0;
        }
        let Some((result, function)) = frozen(if breaks { fluid } else { state }, cold.kind) else {
            return 0;
        };
        if breaks {
            self.destroy_block(pos, true, UPDATE_LIMIT);
        }
        let icestone = cold.kind == ConversionKind::Icestone;
        if icestone && self.icestone_broken(origin).is_some_and(|broken| broken.iter().any(|&(at, ticks)| at == pos && ticks > 0)) {
            return 0;
        }
        self.set_block(pos, result, flags);
        if result.is_randomly_ticking() {
            let delay = self.random.next_int_in_range(THAW_DELAY.0, THAW_DELAY.1);
            self.schedule_tick(pos, result.block(), delay);
        }
        self.run_recipe_function(pos, function);
        1
    }

    /// `BlockStateRecipeUtil.executeFunction`.
    pub(in crate::world) fn run_recipe_function(&mut self, pos: Pos, function: Option<Box<str>>) {
        if let Some(name) = function {
            self.queue_aether_event(AetherEvent::Function { pos, name });
        }
    }
}
