//! `AbilityHooks` around a hurt: weapons and armor that aren't the Aether's do worse against its mobs, and some of what
//! a wearer has on keeps a hurt from them.

use calcite_data::attribute_ids::{ARMOR, ATTACK_DAMAGE};
use calcite_data::damage_tags::IS_FIRE;
use calcite_data::damage_type_ids::HOT_FLOOR;
use calcite_data::{entity_is, tagged};
use calcite_items::{EquipmentSlot, ItemStack};

use super::config::config;
use super::player::Accessories;
use crate::game::{Culprit, DamageSource};

const ENTITIES: &str = "minecraft:entity_type";
const ITEMS: &str = "minecraft:item";
const AETHER_ENTITY: &str = "aether:treated_as_aether_entity";
const VANILLA_ENTITY: &str = "aether:treated_as_vanilla_entity";
const AETHER_ITEM: &str = "aether:treated_as_aether_item";
const PROJECTILE: &str = "Projectile";
const ARMOR_SHARE: f64 = 15.0;
const ICE: [&str; 2] = ["aether:ice_pendant", "aether:ice_ring"];
const HOLY_SWORD: &str = "aether:holy_sword";
const PIG_SLAYER: &str = "aether:pig_slayer";
const FLAMING_SWORD: &str = "aether:flaming_sword";
const UNDEAD: &str = "minecraft:undead";
const HEALING_HARMS: &str = "minecraft:inverted_healing_and_harm";
const PIGS: &str = "aether:pigs";
const SMITE: &str = "minecraft:smite";
const FIRE_ASPECT: &str = "minecraft:fire_aspect";
const HOLY_BONUS: f32 = 8.25;
const SMITE_BONUS: f32 = 2.5;
const PIG_SLAYER_BONUS: f32 = 16.0;
const FLAME_SECONDS: i32 = 30;
const ASPECT_SECONDS: i32 = 4;
const TICKS_PER_SECOND: i32 = 20;
const ARMOR_SLOTS: [EquipmentSlot; 4] = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head];

fn named(registry: &str, id: u32) -> bool {
    calcite_data::registry(registry).and_then(|entries| entries.name_of(id as usize)).is_some_and(|name| name.starts_with("aether:"))
}

fn own_kind(kind: usize) -> bool {
    named(ENTITIES, kind as u32)
}

fn treated_as_vanilla(kind: usize) -> bool {
    tagged(ENTITIES, VANILLA_ENTITY, kind as u32)
}

fn treated_as_aether(kind: usize) -> bool {
    tagged(ENTITIES, AETHER_ENTITY, kind as u32)
}

fn own_item(item: u32) -> bool {
    named(ITEMS, item) || tagged(ITEMS, AETHER_ITEM, item)
}

fn added(stack: &ItemStack, attribute: usize, slot: EquipmentSlot) -> f64 {
    stack.modifiers(slot).iter().filter(|modifier| modifier.attribute == attribute).map(|modifier| modifier.amount).sum()
}

fn aether_target(kind: usize) -> bool {
    (own_kind(kind) || treated_as_aether(kind)) && !treated_as_vanilla(kind)
}

/// Whether a hurt of this kind of mob looks at what its attacker punches for.
pub fn weighs_weapon(target: usize, source: &DamageSource) -> bool {
    super::present() && config().tools_debuff && aether_target(target) && source.direct.as_ref().is_some_and(|direct| direct.living && direct.weapon.is_some())
}

fn weak_weapon(target: usize, direct: &Culprit) -> bool {
    if !aether_target(target) {
        return false;
    }
    if direct.living {
        return direct.weapon.as_ref().is_some_and(|weapon| {
            direct.punch.is_some_and(|punch| added(weapon, ATTACK_DAMAGE, EquipmentSlot::MainHand) > punch) && !own_item(weapon.item)
        });
    }
    !direct.phoenix && entity_is(direct.kind, PROJECTILE) && !own_kind(direct.kind) && !treated_as_aether(direct.kind)
}

/// `WeaponAbilityListener.onEntityDamage`: what is left of a hurt once armor and enchantments took their part.
pub fn weighed<'a>(target: usize, worn: impl Fn(EquipmentSlot) -> Option<&'a ItemStack>, source: &DamageSource, damage: f32) -> f32 {
    let Some(direct) = source.direct.as_ref().filter(|_| super::present()) else {
        return damage;
    };
    let mut damage = damage;
    if config().tools_debuff && weak_weapon(target, direct) {
        damage = f64::from(damage).powf(if damage > 1.0 { 0.6 } else { 1.6 }).max(1.0) as f32;
    }
    if own_kind(direct.kind) || treated_as_aether(direct.kind) && !treated_as_vanilla(direct.kind) {
        for slot in ARMOR_SLOTS {
            if let Some(stack) = worn(slot).filter(|stack| stack.equippable().is_some_and(|worn| worn.slot == slot) && !own_item(stack.item)) {
                damage += stack.modifiers(slot).iter().filter(|modifier| modifier.attribute == ARMOR).fold(0.0, |sum, modifier| sum + modifier.amount / ARMOR_SHARE) as f32;
            }
        }
    }
    damage + holy_bonus(target, worn, direct) + if hits_with(direct, PIG_SLAYER) && tagged(ENTITIES, PIGS, target as u32) { PIG_SLAYER_BONUS } else { 0.0 }
}

/// A living attacker's full-strength hit with this in their main hand.
fn hits_with(direct: &Culprit, item: &str) -> bool {
    direct.living && direct.charged && direct.weapon.as_ref().is_some_and(|weapon| calcite_data::entry_id(ITEMS, item) == Some(weapon.item))
}

fn level_of(stack: &ItemStack, enchantment: &str) -> i32 {
    calcite_data::entry_id("minecraft:enchantment", enchantment).map_or(0, |enchantment| stack.enchantment_level(enchantment))
}

/// Whom a holy sword harms more: the undead, and those whom healing harms.
pub fn unholy(kind: usize) -> bool {
    tagged(ENTITIES, UNDEAD, kind as u32) || tagged(ENTITIES, HEALING_HARMS, kind as u32)
}

/// `HolySwordItem.onLivingDamage`, which looks for Smite on what the one struck holds.
fn holy_bonus<'a>(target: usize, worn: impl Fn(EquipmentSlot) -> Option<&'a ItemStack>, direct: &Culprit) -> f32 {
    if !hits_with(direct, HOLY_SWORD) || !unholy(target) {
        return 0.0;
    }
    HOLY_BONUS + worn(EquipmentSlot::MainHand).map_or(0, |held| level_of(held, SMITE)).max(0) as f32 * SMITE_BONUS
}

/// `FlamingSwordItem.onLivingDamage`: for how many ticks whoever was hurt and lives burns.
pub fn sets_alight(source: &DamageSource) -> Option<i32> {
    let direct = source.direct.as_ref().filter(|direct| super::present() && hits_with(direct, FLAMING_SWORD))?;
    let aspect = direct.weapon.as_ref().map_or(0, |weapon| level_of(weapon, FIRE_ASPECT)).max(0);
    Some((FLAME_SECONDS + aspect * ASPECT_SECONDS) * TICKS_PER_SECOND)
}

/// `hasFullPhoenixSet` and its like: every piece of the set, with its gloves if the server asks for them.
pub fn full_set<'a>(set: &str, worn: impl Fn(EquipmentSlot) -> Option<&'a ItemStack>, accessories: Option<&Accessories>) -> bool {
    const PIECES: [(EquipmentSlot, &str); 4] =
        [(EquipmentSlot::Head, "helmet"), (EquipmentSlot::Chest, "chestplate"), (EquipmentSlot::Legs, "leggings"), (EquipmentSlot::Feet, "boots")];
    let is = |stack: &ItemStack, piece: &str| calcite_data::entry_id(ITEMS, &format!("aether:{set}_{piece}")) == Some(stack.item);
    PIECES.iter().all(|&(slot, piece)| worn(slot).is_some_and(|stack| is(stack, piece)))
        && (!config().require_gloves || accessories.is_some_and(|accessories| accessories.wears(&format!("aether:{set}_gloves"))))
}

/// `ALLOW_DAMAGE`'s listeners: ice on a magma block, and a Phoenix set in fire.
pub fn spares<'a>(worn: impl Fn(EquipmentSlot) -> Option<&'a ItemStack>, accessories: Option<&Accessories>, source: &DamageSource) -> bool {
    if !super::present() {
        return false;
    }
    source.kind == HOT_FLOOR.get() && accessories.is_some_and(|accessories| ICE.iter().any(|ice| accessories.wears(ice)))
        || source.is(IS_FIRE) && full_set("phoenix", worn, accessories)
}
