use calcite_items::EquipmentSlot;
use calcite_random::RandomSource;

use super::super::enchant_with_provider;
use super::super::{MobKind, mob_mut, state};
use super::gear::{gear, is_ominous_banner, ominous_banner, weapon};
use super::view::has_active_raid;
use super::{Raider, RaiderClass, raider};
use crate::game::entities::Entities;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::raids::RaidEvent;
use crate::world::Level;
use crate::world::raids::{easy_groups, normal_groups};
use calcite_ai::PlayerGlimpse;

const JOIN_INTERVAL: i64 = 20;
const MAX_NO_ACTION_TIME: i32 = 2400;

pub struct RaidBuffs {
    pub wave: i32,
    pub enchant_odds: f32,
    pub special: f32,
}

pub fn raider_of(entity: &Entity) -> Option<&Raider> {
    state(entity).and_then(raider)
}

pub fn raider_of_mut(entity: &mut Entity) -> Option<&mut Raider> {
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return None;
    };
    match &mut mob.kind {
        MobKind::Raider(raider) => Some(raider),
        _ => None,
    }
}

pub fn join_raid(entity: &mut Entity, raid: i32, wave: i32) {
    if let Some(raider) = raider_of_mut(entity) {
        raider.raid = Some(raid);
        raider.wave = wave;
        raider.can_join_raid = true;
        raider.ticks_outside_raid = 0;
        raider.raid_ended = false;
    }
}

pub fn make_raid_leader(entity: &mut Entity) {
    if let Some(raider) = raider_of_mut(entity) {
        raider.patrol.leader = true;
    }
    wear_raid_banner(entity);
}

pub fn wear_raid_banner(entity: &mut Entity) {
    let mob = mob_mut(&mut entity.behavior);
    mob.equipment.set(EquipmentSlot::Head, ominous_banner());
    mob.equipment.set_drop_chance(EquipmentSlot::Head, gear().captain_drop_chance);
}

pub fn apply_raid_buffs(entity: &mut Entity, buffs: &RaidBuffs) {
    let Some(raider) = raider_of(entity) else {
        return;
    };
    let table = &gear().raid_buffs;
    let held = match raider.class {
        RaiderClass::Pillager(_) => {
            if entity.random.next_float() > buffs.enchant_odds {
                return;
            }
            let provider = if buffs.wave > normal_groups() {
                &table.pillager_after_normal
            } else if buffs.wave > easy_groups() {
                &table.pillager_after_easy
            } else {
                return;
            };
            enchanted(&gear().weapons.pillager, Some(provider), entity, buffs.special)
        }
        RaiderClass::Vindicator(_) => {
            let roll = entity.random.next_float() <= buffs.enchant_odds;
            let provider = if buffs.wave > normal_groups() { &table.vindicator_after_normal } else { &table.vindicator };
            enchanted(&gear().weapons.vindicator, roll.then_some(provider), entity, buffs.special)
        }
        _ => return,
    };
    mob_mut(&mut entity.behavior).equipment.set(EquipmentSlot::MainHand, held);
}

fn enchanted(item: &str, provider: Option<&String>, entity: &mut Entity, special: f32) -> Option<calcite_items::ItemStack> {
    let mut stack = weapon(item)?;
    if let Some(provider) = provider {
        enchant_with_provider(&mut stack, provider, &mut entity.random, special);
    }
    Some(stack)
}

pub fn take_raid_banner(entity: &mut Entity, item: i32, stack: &calcite_items::ItemStack, level: &Level, effects: &mut Vec<Effect>) -> bool {
    let Some(raider) = raider_of(entity) else {
        return false;
    };
    let wave = raider.wave;
    let Some(raid) = raider.raid.filter(|_| has_active_raid(raider, level)) else {
        return false;
    };
    if level.raids.get(raid).is_some_and(|found| found.leader(wave).is_some()) || !is_ominous_banner(Some(stack)) {
        return false;
    }
    let Entity { random, behavior, .. } = &mut *entity;
    let mob = mob_mut(behavior);
    if let Some(current) = mob.equipment.get(EquipmentSlot::Head).cloned()
        && mob.equipment.drop_roll(EquipmentSlot::Head, random)
    {
        effects.push(Effect::Drop(current));
    }
    effects.push(Effect::ThrownPickup(item));
    super::super::wearing::set_item_slot(entity, EquipmentSlot::Head, Some(stack.clone()), effects);
    effects.push(Effect::PickedUp(item, stack.count));
    make_raid_leader(entity);
    effects.push(Effect::RaidEvent(RaidEvent::TookBanner { raid, wave }));
    true
}

pub fn hurt(entity: &Entity, level: &Level) -> Option<Effect> {
    let raider = raider_of(entity)?;
    let raid = raider.raid.filter(|_| !raider.raid_ended)?;
    if !level.raids.get(raid).is_some_and(|found| found.active) {
        return None;
    }
    Some(Effect::RaidEvent(RaidEvent::Hurt { raid, health: super::super::health(&entity.data) }))
}

pub fn died(entity: &mut Entity, killer: Option<u128>) -> Option<Effect> {
    let raider = raider_of_mut(entity)?;
    let raid = raider.raid.take()?;
    Some(Effect::RaidEvent(RaidEvent::Died { raid, wave: raider.wave, leader: raider.patrol.leader, killer }))
}

pub fn ai_step(entity: &mut Entity, (store, players): (&Entities, &[PlayerGlimpse]), level: &Level, effects: &mut Vec<Effect>) {
    if !super::super::tick::alive(entity) {
        return;
    }
    let Some(mob) = state(entity) else {
        return;
    };
    let Some(raider) = raider(mob) else {
        return;
    };
    if !raider.can_join_raid {
        return;
    }
    if raider.raid.is_some() {
        let opposed = mob.target.is_some_and(|target| {
            players.iter().any(|player| player.glimpse.id == target) || store.get(target).is_some_and(super::super::golem::is_iron_golem)
        });
        if opposed {
            mob_mut(&mut entity.behavior).living.no_action_time = 0;
        }
        return;
    }
    if level.game_time() % JOIN_INTERVAL != 0 || mob.living.no_action_time > MAX_NO_ACTION_TIME {
        return;
    }
    let Some(raid) = level.raids.raid_at(entity.body.block_position()) else {
        return;
    };
    let Some(wave) = level.raids.get(raid).map(|found| found.groups_spawned) else {
        return;
    };
    if super::super::friendsandfoes::kept_out_of_raids(entity.kind) {
        return;
    }
    join_raid(entity, raid, wave);
    effects.push(Effect::RaidEvent(RaidEvent::Join { raid, wave }));
}
