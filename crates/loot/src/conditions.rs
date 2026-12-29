use std::sync::LazyLock;

use calcite_data::Block;
use calcite_items::item_tag;
use crate::{EntityTarget, IntProvider, LootCondition, RangeTest, ToolTest, loot_predicate};
use calcite_items::ItemStack;
use crate::random::LootRandom;

use crate::context::LootContext;
use crate::entity_tests::{Place, damage_source_matches, entity_matches};
use crate::location_tests::{block_entity_matches, location_matches, state_matches};
use crate::numbers::{float, int};
use calcite_registries::codecs::level_values::calculate;

fn int_range<R: LootRandom>(range: &RangeTest<IntProvider>, input: i32, context: &mut LootContext<'_, R>) -> bool {
    match range {
        RangeTest::Point(point) => int(point, context) == input,
        RangeTest::Line { min, max } => min.as_ref().is_none_or(|min| input >= int(min, context)) && max.as_ref().is_none_or(|max| input <= int(max, context)),
    }
}

fn entity_scores<R: LootRandom>(target: EntityTarget, scores: &[(Box<str>, RangeTest<IntProvider>)], context: &mut LootContext<'_, R>) -> bool {
    let Some(holder) = context.params.entity.and_then(|entity| entity.target(target)).map(|facts| facts.score_name.clone()) else {
        return false;
    };
    scores.iter().all(|(objective, range)| match context.params.level.score(&holder, objective) {
        Some(value) => int_range(range, value, context),
        None => false,
    })
}

fn time_check<R: LootRandom>(clock: u32, period: Option<i64>, range: &RangeTest<IntProvider>, context: &mut LootContext<'_, R>) -> bool {
    let Some(mut time) = context.params.level.clock_ticks(clock) else {
        return false;
    };
    if let Some(period) = period {
        time = time.checked_rem(period).unwrap_or(0);
    }
    int_range(range, time as i32, context)
}

pub fn test<R: LootRandom>(condition: &LootCondition, context: &mut LootContext<'_, R>) -> bool {
    match condition {
        LootCondition::SurvivesExplosion => match context.params.explosion_radius {
            Some(radius) => context.random.next_float() <= 1.0 / radius,
            None => true,
        },
        LootCondition::MatchBlock(block) => {
            let saved = context.params.block_entity.and_then(|block_entity| block_entity.saved.as_ref());
            let components = context.params.block_entity.map(|block_entity| &*block_entity.components);
            context.params.state.is_some_and(|state| state_matches(block, state)) && block_entity_matches(block, saved, components)
        }
        LootCondition::AllOf(terms) => terms.iter().all(|term| test(term, context)),
        LootCondition::AnyOf(terms) => terms.iter().any(|term| test(term, context)),
        LootCondition::Inverted(term) => !test(term, context),
        LootCondition::TableBonus { enchantment, chances } => {
            let level = context.params.tool.map_or(0, |tool| tool.enchantment_level(*enchantment));
            let index = usize::try_from(level).unwrap_or(0).min(chances.len() - 1);
            context.random.next_float() < chances[index]
        }
        LootCondition::RandomChance(chance) => {
            let probability = float(chance, context);
            context.random.next_float() < probability
        }
        LootCondition::Location { offset, test: location } => location.as_ref().is_none_or(|location| {
            let [x, y, z] = context.params.origin;
            let at = [x + f64::from(offset[0]), y + f64::from(offset[1]), z + f64::from(offset[2])];
            location_matches(location, context.params.level, at)
        }),
        LootCondition::EntityPresent => context.params.breaker || context.params.entity.and_then(|entity| entity.target(EntityTarget::This)).is_some(),
        LootCondition::EntityUnchecked(_) => true,
        LootCondition::MatchTool(test) => context.params.tool.is_some_and(|tool| test.as_ref().is_none_or(|test| tool_fits(test, tool))),
        LootCondition::KilledByPlayer => context.params.entity.is_some_and(|entity| entity.attacking_player.is_some()),
        LootCondition::Entity { target, predicate } => context
            .params
            .entity
            .and_then(|entity| entity.target(*target))
            .is_some_and(|facts| entity_matches(predicate, facts, &place(context))),
        LootCondition::DamageSource(predicate) => context.params.entity.is_some_and(|entity| {
            entity.damage_type.is_some_and(|kind| {
                predicate.as_ref().is_none_or(|predicate| damage_source_matches(predicate, (kind as u32, entity.attacker.as_ref(), entity.direct_attacker.as_ref()), &place(context)))
            })
        }),
        LootCondition::RandomChanceWithEnchantedBonus { enchantment, unenchanted, enchanted } => {
            let level = context.attacker_level(*enchantment);
            let chance = if level > 0 { calculate(enchanted, level).unwrap_or(0.0) } else { *unenchanted };
            context.random.next_float() < chance
        }
        LootCondition::Reference(name) => loot_predicate(name).is_some_and(|referenced| test(&referenced, context)),
        LootCondition::Weather { raining, thundering } => {
            let (is_raining, is_thundering) = context.params.level.weather();
            raining.is_none_or(|raining| raining == is_raining) && thundering.is_none_or(|thundering| thundering == is_thundering)
        }
        LootCondition::IntValue { value, range } => match range {
            RangeTest::Line { min: None, max: None } => true,
            _ => {
                let input = int(value, context);
                int_range(range, input, context)
            }
        },
        LootCondition::FloatValue { value, range } => match range {
            RangeTest::Point(point) => {
                let input = float(value, context);
                float(point, context) == input
            }
            RangeTest::Line { min: None, max: None } => true,
            RangeTest::Line { min, max } => {
                let input = float(value, context);
                min.as_ref().is_none_or(|min| input >= float(min, context)) && max.as_ref().is_none_or(|max| input <= float(max, context))
            }
        },
        LootCondition::EnchantmentActive(expected) => context.params.enchantment.and_then(|enchantment| enchantment.active) == Some(*expected),
        LootCondition::ConfigEnabled(path) => crate::modifiers::config_flag(path),
        LootCondition::TableId(id) => context.tables.last().is_some_and(|table| **table == **id),
        LootCondition::EntityScores { target, scores } => entity_scores(*target, scores, context),
        LootCondition::TimeCheck { clock, period, range } => time_check(*clock, *period, range, context),
        LootCondition::EnvironmentAttribute { attribute, value } => value.same(&crate::readers::environment_attribute(*attribute, context)),
    }
}

fn place<'a, R: LootRandom>(context: &LootContext<'a, R>) -> Place<'a> {
    Place { origin: context.params.origin, level: context.params.level }
}

/// `MatchTool.test`. BCLib takes a test for vanilla's shears alone to ask for any shears, whatever else it says.
fn tool_fits(test: &ToolTest, tool: &ItemStack) -> bool {
    static SHEARS: LazyLock<Option<u32>> = LazyLock::new(|| {
        Block::from_name("betterend:infusion_pedestal")?;
        calcite_data::registry("minecraft:item")?.id_of("minecraft:shears").map(|id| id as u32)
    });
    match *SHEARS {
        Some(shears) if test.items.as_deref() == Some(&[shears]) => !tool.is_empty() && item_tag("c:tools/shear").is_some_and(|items| items.contains(&tool.item)),
        _ => tool_matches(test, tool),
    }
}

pub fn tool_matches(test: &ToolTest, tool: &ItemStack) -> bool {
    if tool.is_empty() && (tool.item != 0 || tool.count != 0 || !tool.patch.is_empty()) {
        return tool_matches(test, &ItemStack::empty());
    }
    test.items.as_ref().is_none_or(|items| items.contains(&tool.item))
        && test.count.matches(tool.count)
        && test.components.as_ref().is_none_or(|patch| components_match(patch, tool))
        && test.predicates.iter().all(|predicate| predicate.matches(tool))
}

fn components_match(patch: &[u8], tool: &ItemStack) -> bool {
    let expected = ItemStack::wire_patch(patch).expect("the build encodes exact components on the wire");
    expected.0.iter().all(|(component, value)| value.as_ref().is_some_and(|value| tool.has_exact_component(*component, value)))
}
