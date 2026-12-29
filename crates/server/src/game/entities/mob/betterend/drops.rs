//! What Better End's mobs drop, which their classes choose in place of a loot table (`dropFromLootTable`).

use calcite_data::damage_tags::IS_FIRE;
use calcite_items::{ItemStack, Patch};
use calcite_random::RandomSource;

use super::super::aquatic::{Aquatic, FishKind};
use super::super::hostile::Hostile;
use super::super::{MobKind, state};
use super::BetterEnd;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::{Culprit, DamageSource};

const ENCHANTMENTS: &str = "minecraft:enchantment";
const LOOTING: &str = "minecraft:looting";
const FIRE_ASPECT: &str = "minecraft:fire_aspect";
const SLIME_BALL: &str = "minecraft:slime_ball";
const SILK_FIBER: &str = "betterend:silk_fiber";
const RAW_FISH: &str = "betterend:end_fish_raw";
const COOKED_FISH: &str = "betterend:end_fish_cooked";
const GELATINE: &str = "betterend:gelatine";
const GELATINE_SPREAD: i32 = 3;
const MOST_FIBERS: i32 = 2;

/// A mob whose drops depend on how a player who isn't the one to kill it is armed.
#[derive(Clone, Copy, Debug)]
pub struct Slain {
    pub item: &'static str,
    pub min: i32,
    pub max: i32,
    pub player: u128,
}

fn level_of(culprit: &Culprit, enchantment: &str) -> i32 {
    let enchantment = calcite_data::entry_id(ENCHANTMENTS, enchantment);
    enchantment.zip(culprit.weapon.as_ref()).map_or(0, |(enchantment, weapon)| weapon.enchantment_level(enchantment))
}

fn stack(item: &str, count: i32) -> ItemStack {
    ItemStack::new(crate::world::blocks::item_named(item), count, Patch::default())
}

/// The fewest and the most of an item that looting leaves.
fn looted(item: &str, [min, max]: [i32; 2], looting: i32) -> [i32; 2] {
    if item == SILK_FIBER && looting > 0 { [min + looting, (max + looting).min(MOST_FIBERS)] } else { [min + looting, max] }
}

fn count(random: &mut impl RandomSource, [min, max]: [i32; 2]) -> i32 {
    if min < max { min + random.next_int_bounded(max - min + 1) } else { max }
}

impl Slain {
    pub fn drop(&self, random: &mut impl RandomSource, player: Option<&Culprit>) -> ItemStack {
        let looting = player.map_or(0, |player| level_of(player, LOOTING));
        stack(self.item, count(random, looted(self.item, [self.min, self.max], looting)))
    }
}

/// Drops what the mob's class chooses. Whether it does.
pub fn drop_loot(entity: &mut Entity, source: &DamageSource, killed_by_player: bool, effects: &mut Vec<Effect>) -> bool {
    let at = entity.body.position;
    let Some(mob) = state(entity) else {
        return false;
    };
    let player = mob.combat.hurt_by_player.filter(|_| killed_by_player).map(|player| player.uuid);
    let killer = source.causing.as_ref();
    let (item, [min, max]) = match &mob.kind {
        MobKind::Hostile(Hostile::Cube(cube)) if cube.end() => (SLIME_BALL, [(cube.size() >> 1).max(1), cube.size()]),
        MobKind::BetterEnd(BetterEnd::SilkMoth(_)) => (SILK_FIBER, [0, 1]),
        MobKind::Aquatic(Aquatic::Fish(fish)) if fish.kind == FishKind::EndFish => {
            let cooked = source.is(IS_FIRE) || killed_by_player && killer.is_some_and(|killer| killer.player && level_of(killer, FIRE_ASPECT) > 0);
            effects.push(Effect::NewItem(stack(if cooked { COOKED_FISH } else { RAW_FISH }, 1), at));
            return true;
        }
        MobKind::Aquatic(Aquatic::Fish(fish)) if fish.kind == FishKind::Cubozoa => {
            let count = entity.random.next_int_bounded(GELATINE_SPREAD);
            if count > 0 {
                effects.push(Effect::NewItem(stack(GELATINE, count), at));
            }
            return true;
        }
        _ => return false,
    };
    let slain = |player| Slain { item, min, max, player };
    match player {
        Some(player) => match killer.filter(|killer| killer.uuid == player) {
            Some(killer) => {
                let dropped = slain(player).drop(&mut entity.random, Some(killer));
                effects.push(Effect::NewItem(dropped, at));
            }
            None => effects.push(Effect::EndSlain(slain(player), at)),
        },
        None => {
            let dropped = slain(0).drop(&mut entity.random, None);
            effects.push(Effect::NewItem(dropped, at));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looting_raises_what_there_is_least_of() {
        assert_eq!(looted(SLIME_BALL, [2, 4], 3), [5, 4]);
        assert_eq!(looted(SILK_FIBER, [0, 1], 0), [0, 1]);
        assert_eq!(looted(SILK_FIBER, [0, 1], 1), [1, 2]);
        assert_eq!(looted(SILK_FIBER, [0, 1], 3), [3, 2]);
        let mut random = calcite_random::LegacyRandom::new(1);
        assert_eq!(count(&mut random, [5, 4]), 4);
    }
}
