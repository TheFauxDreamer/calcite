use calcite_items::enchanting::select_enchantments;
use calcite_items::{ItemStack, registry_tag};
use calcite_random::RandomSource;
use calcite_registries::{EnchantmentProvider, EnchantmentSet, enchantment_provider};

const ENCHANTMENTS: &str = "minecraft:enchantment";
const MIN_LEVEL: i32 = 1;

fn entries(set: &EnchantmentSet) -> Vec<u32> {
    match set {
        EnchantmentSet::Tag(tag) => registry_tag(ENCHANTMENTS, tag).unwrap_or_default(),
        EnchantmentSet::Direct(ids) => ids.clone(),
    }
}

fn enchant_by_cost(stack: &mut ItemStack, random: &mut impl RandomSource, cost: i32, set: &EnchantmentSet) {
    for (enchantment, level) in select_enchantments(random, stack, cost, &entries(set)) {
        stack.enchant(enchantment, level);
    }
}

/// `EnchantmentHelper.enchantItem` with what a tag allows.
pub fn enchant_from_tag(stack: &mut ItemStack, random: &mut impl RandomSource, cost: i32, tag: &str) {
    enchant_by_cost(stack, random, cost, &EnchantmentSet::Tag(tag.into()));
}

pub fn enchant_from_provider(stack: &mut ItemStack, provider: &str, random: &mut impl RandomSource, special: f32) {
    match enchantment_provider(provider) {
        Some(EnchantmentProvider::Single { enchantment: Some(enchantment), level }) => {
            let max = calcite_data::enchantment_rules(*enchantment).max_level;
            stack.enchant(*enchantment, level.sample(random).clamp(MIN_LEVEL, max.max(MIN_LEVEL)));
        }
        Some(EnchantmentProvider::ByCost { enchantments, cost }) => {
            let cost = cost.sample(random);
            enchant_by_cost(stack, random, cost, enchantments);
        }
        Some(EnchantmentProvider::ByCostWithDifficulty { enchantments, min_cost, max_cost_span }) => {
            let span = (special * *max_cost_span as f32) as i32;
            let cost = min_cost + random.next_int_bounded(span + 1);
            enchant_by_cost(stack, random, cost, enchantments);
        }
        Some(EnchantmentProvider::Single { enchantment: None, .. }) | None => {}
    }
}
