mod chest_functions;
mod conditions;
mod context;
mod context_functions;
mod entity_tests;
pub mod decode;
mod model;
mod modifiers;
mod exploration;
mod fill;
mod functions;
mod item_edits;
mod location_tests;
mod numbers;
mod params;
mod players;
mod random;
mod readers;
mod slots;
pub mod slot_writes;
mod sole_tests;
mod table;
mod texts;
pub mod validate;

use calcite_items::ItemStack;

use context::LootContext;
pub use context::{BlockEntityFacts, BlockSource, EffectFacts, Enchanted, EntityFacts, EntityParams, EntityState, Escaped, ExplorationRequest, LootParams};
pub use conditions::tool_matches;
pub use entity_tests::{Place, damage_source_matches, distance_matches, effects_hold, entity_matches};
pub use exploration::FoundMap;
pub use fill::{Filled, fill};
pub use location_tests::{location_matches, state_matches, value_is, value_within};
pub use random::LootRandom;
pub use slots::{reads_container, slot_copies, slot_count};
pub use model::*;
pub use modifiers::{ConfigFlag, GlobalModifier, LootEffect, ModifierKind, set_config_flags};

pub fn conditions_hold<R: LootRandom>(conditions: &[LootCondition], params: &LootParams<'_>, random: &mut R) -> Result<bool, Escaped> {
    let mut context = LootContext::new(params, random);
    let held = conditions.iter().all(|condition| conditions::test(condition, &mut context));
    context.finish(held)
}

pub fn computed_int<R: LootRandom>(provider: &IntProvider, params: &LootParams<'_>, random: &mut R) -> Result<Result<i32, String>, Escaped> {
    let mut context = LootContext::new(params, random);
    let computed = numbers::int_unsafe(provider, &mut context).map_err(|thrown| thrown.0);
    context.finish(computed)
}

pub fn computed_float<R: LootRandom>(provider: &LootFloat, params: &LootParams<'_>, random: &mut R) -> Result<Result<f32, String>, Escaped> {
    let mut context = LootContext::new(params, random);
    let computed = numbers::float_unsafe(provider, &mut context).map_err(|thrown| thrown.0);
    context.finish(computed)
}

pub fn modified_item<R: LootRandom>(function: &LootFunction, stack: ItemStack, params: &LootParams<'_>, random: &mut R) -> Result<ItemStack, Escaped> {
    let mut context = LootContext::new(params, random);
    let modified = functions::apply(function, stack, &mut context);
    context.finish(modified)
}

pub fn roll<R: LootRandom>(table: &LootTable, params: &LootParams<'_>, random: &mut R) -> Result<Vec<ItemStack>, Escaped> {
    let mut context = LootContext::new(params, random);
    let rolled = table::roll(table, &mut context);
    context.finish(rolled)
}
