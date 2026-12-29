use calcite_items::{ItemStack, Value};

use super::Level;
use super::blocks::Pos;
use super::drops::{LootSite, center};
use super::loot_thrown::LootThrown;

pub struct Resolvable<'a> {
    pub component: &'a str,
    pub index: usize,
}

enum Amount<'a> {
    Int(i32),
    Float(f32),
    Provider(&'a str),
    Absent,
}

fn amount<'a>(stack: &'a ItemStack, resolvable: &Resolvable<'_>) -> Amount<'a> {
    let Some(Value::Record(fields)) = stack.component(resolvable.component) else {
        return Amount::Absent;
    };
    let Some(Value::Choice(_, value)) = fields.get(resolvable.index) else {
        return Amount::Absent;
    };
    match value.as_ref() {
        Value::Int(amount) => Amount::Int(*amount),
        Value::Float(amount) => Amount::Float(*amount),
        Value::String(key) => Amount::Provider(key),
        _ => Amount::Absent,
    }
}

const COOKING_FUEL: &str = "minecraft:cooking_fuel";

/// How long a stack says it burns, or 1 for one whose time depends on where it burns.
pub fn set_burn_time(stack: &ItemStack) -> i32 {
    match amount(stack, &Resolvable { component: COOKING_FUEL, index: 0 }) {
        Amount::Int(time) => time,
        Amount::Provider(_) => 1,
        Amount::Float(_) | Amount::Absent => 0,
    }
}

/// The provider a fuel's burn time refers to, `None` for a time of its own or for what doesn't burn.
pub fn burn_time_provider(stack: &ItemStack) -> Option<&str> {
    match amount(stack, &Resolvable { component: COOKING_FUEL, index: 0 }) {
        Amount::Provider(key) => Some(key),
        Amount::Int(_) | Amount::Float(_) | Amount::Absent => None,
    }
}

impl Level {
    /// How long a stack burns with no block or place to ask about, as mods ask it of the overworld.
    pub fn burn_time(&mut self, stack: &ItemStack) -> i32 {
        let nowhere = LootSite { origin: [0.0; 3], entity: None, block: None };
        self.resolved_int(stack, Resolvable { component: COOKING_FUEL, index: 0 }, |_| nowhere, 0).unwrap_or(0)
    }

    pub(in crate::world) fn container_site(&self, pos: Pos) -> LootSite {
        let block = self.block_entity(pos).map(|entity| (entity.state, Some(entity.loot())));
        LootSite { origin: center(pos), entity: None, block }
    }

    pub(in crate::world) fn resolved_int(&mut self, stack: &ItemStack, resolvable: Resolvable<'_>, site: impl FnOnce(&Level) -> LootSite, default: i32) -> Result<i32, LootThrown> {
        Ok(match amount(stack, &resolvable) {
            Amount::Int(amount) => amount,
            Amount::Provider(key) => match calcite_loot::context_int_provider(key) {
                Some(provider) => {
                    let site = site(self);
                    self.compute(&site, |params, random| calcite_loot::computed_int(&provider, params, random))?.unwrap_or(0)
                }
                None => default,
            },
            Amount::Float(_) | Amount::Absent => default,
        })
    }

    pub(in crate::world) fn resolved_float(&mut self, stack: &ItemStack, resolvable: Resolvable<'_>, site: impl FnOnce(&Level) -> LootSite, default: f32) -> Result<f32, LootThrown> {
        Ok(match amount(stack, &resolvable) {
            Amount::Float(amount) => amount,
            Amount::Provider(key) => match calcite_loot::context_float_provider(key) {
                Some(provider) => {
                    let site = site(self);
                    let computed = self.compute(&site, |params, random| calcite_loot::computed_float(&provider, params, random))?;
                    computed.ok().filter(|value| value.is_finite()).unwrap_or(0.0)
                }
                None => default,
            },
            Amount::Int(_) | Amount::Absent => default,
        })
    }
}
