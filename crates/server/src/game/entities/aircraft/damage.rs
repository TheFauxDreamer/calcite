//! Damage, what it leaves of an aircraft, and repairs.

use calcite_data::damage_tags::IS_FIRE;
use calcite_data::damage_type_ids::IN_FIRE;
use calcite_items::ItemStack;
use calcite_math::JavaFloat;
use calcite_protocol::play::EntityValue;

use super::{Properties, as_item, health, own, own_mut, pilot, set_health, vehicle};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::vehicle::{DAMAGE, HURT_DIR, HURT_TIME, VehicleHurt, damage};
use crate::game::entities::{ENTITY_DAMAGE, attributed_event};
use crate::game::explosion::{Explosion, Interaction, Source};
use crate::game::play::DamageSource;
use crate::modded::aircraft::Model;
use crate::modded::aircraft::config::config;
use crate::modded::aircraft::data::{SlotKind, Stat};
use crate::world::explosion::Calculator;

const HURT_TICKS: i32 = 10;
const FIRE_COOLDOWN: i32 = 10;
const EMPTY_HIT: f32 = 5.0;
const CRASHES: &str = "immersive_aircraft:crashes";
const DAMAGE_RECEIVED: &str = "immersive_aircraft:damage_received";

/// `hurtServer`.
pub fn hurt(entity: &mut Entity, source: &DamageSource, amount: f32, rules: &VehicleHurt, effects: &mut Vec<Effect>) -> bool {
    if own(entity).destroyed || entity.invulnerable_to_base(source) {
        return false;
    }
    let mut amount = amount;
    if source.is(IS_FIRE) {
        amount *= 1.0 - Properties::of(entity).additive(Stat::FireResistance).java_clamp(0.0, 1.0);
        if amount <= 0.0 {
            return false;
        }
    }
    if source.kind == IN_FIRE.get() {
        if own(entity).fire_cooldown > 0 {
            return false;
        }
        own_mut(entity).fire_cooldown = FIRE_COOLDOWN;
    }
    if source.is_creative_player() {
        drop_inventory(entity, effects);
        own_mut(entity).destroyed = true;
        effects.push(Effect::Discard);
        return true;
    }
    let by_player = source.causing.as_ref().is_some_and(|causing| causing.player);
    if amount > 0.0 && by_player && entity.passengers.is_empty() && source.is_direct() {
        amount = EMPTY_HIT.java_max(amount);
    }
    let direction = entity.data.int(HURT_DIR);
    entity.data.set(HURT_DIR, EntityValue::Int(-direction));
    entity.data.set(HURT_TIME, EntityValue::Int(HURT_TICKS));
    let wobble = damage(&entity.data);
    let wobble = f64::from(wobble) + f64::from(amount).sqrt() * 5.0 / f64::from(1.0 + wobble * 0.05);
    entity.data.set(DAMAGE, EntityValue::Float(wobble as f32));
    effects.push(attributed_event(entity, ENTITY_DAMAGE, source));
    let force = !source.direct.as_ref().is_some_and(|direct| direct.player);
    let lost = amount / Properties::of(entity).get(Stat::Durability) / config().damage_per_health_point as f32;
    lose_health(entity, lost, force, rules.entity_drops, effects);
    true
}

/// `applyDamage`.
fn lose_health(entity: &mut Entity, amount: f32, force: bool, drops: bool, effects: &mut Vec<Effect>) {
    if health(&entity.data) <= 0.0 {
        return;
    }
    let left = health(&entity.data) - amount;
    let pilot = pilot(entity).filter(|pilot| pilot.player).map(|pilot| pilot.uuid);
    if left > 0.0 {
        set_health(&mut entity.data, left);
        effects.extend(pilot.map(|pilot| Effect::Award(pilot, DAMAGE_RECEIVED, (amount * 20.0 + 0.5).floor() as i32)));
        return;
    }
    set_health(&mut entity.data, 0.0);
    effects.extend(pilot.map(|pilot| Effect::Award(pilot, CRASHES, 1)));
    own_mut(entity).destroyed = true;
    effects.push(Effect::Discard);
    if force && own(entity).model != Model::Gyrodyne && config().crash_explosion {
        effects.push(Effect::Explode(Box::new(crash(entity))));
    }
    if drops && config().drops_for_non_player {
        drop_inventory(entity, effects);
        if config().drop_aircraft {
            effects.extend(as_item(entity).map(Effect::Drop));
        }
    }
}

fn crash(entity: &Entity) -> Explosion {
    Explosion {
        center: entity.body.position,
        radius: config().crash_explosion_radius,
        fire: config().crash_fire,
        interaction: if config().crash_block_destruction { Interaction::Mob } else { Interaction::Inert },
        calculator: Calculator::Default,
        source: Some(Source::of(entity)),
        owner: None,
        silent: false,
        damage: None,
        wind: None,
        shaped: None,
    }
}

/// `dropInventory`: cargo and upgrades each drop, or stay in the item, as the config says.
fn drop_inventory(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let vehicle = vehicle(entity);
    let items = &mut own_mut(entity).cargo.items;
    for (slot, held) in vehicle.slots.iter().zip(items.iter_mut()) {
        let drops = if slot.kind == SlotKind::Inventory { config().drop_inventory } else { config().drop_upgrades };
        if drops && let Some(stack) = held.take().filter(|stack: &ItemStack| !stack.is_empty()) {
            effects.push(Effect::Drop(stack));
        }
    }
}

/// `repair`: by a share of full health.
pub fn repair(entity: &mut Entity, amount: f32) {
    let healthier = 1.0_f32.java_min(health(&entity.data) + amount);
    set_health(&mut entity.data, healthier);
}
