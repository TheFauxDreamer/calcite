//! What Better End's armour, tools and effects do for whoever has them: its own `LivingEntityMixin` and `EnderManMixin`,
//! and BCLib's for elytra.

use std::sync::LazyLock;

use calcite_data::attribute_ids::ATTACK_KNOCKBACK;
use calcite_data::effect_ids::{BLINDNESS, HASTE, REGENERATION, SPEED};
use calcite_data::{attribute_id, entry_id, tagged};
use calcite_items::{EquipmentSlot, ItemStack};

use super::play::attributes::Attributes;
use super::play::{EffectInstance, effect_id};
use crate::modded::betterend::present;

const ITEMS: &str = "minecraft:item";
const CRYSTALITE_SET: &str = "betterend:armor_set/crystalite";
const SET_SLOTS: [EquipmentSlot; 4] = [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet];
/// Boots and the full set renew what they give when none of these bits of the age are set.
const RENEWAL: i32 = 63;
const SET_DURATION: i32 = 167;
const PIECE_DURATION: i32 = 80;
const END_VEIL: &str = "betterend:end_veil";
const BLINDNESS_RESISTANCE: &str = "betterend:generic.blindness_resistance";
const ARMORED_ELYTRA_FACTOR: f64 = 0.97;

struct Gear {
    boots: u32,
    chestplate: u32,
    crystalite_elytra: u32,
    armored_elytra: u32,
    end_veil: usize,
    blindness_resistance: usize,
}

static GEAR: LazyLock<Option<Gear>> = LazyLock::new(|| {
    present().then(|| {
        let item = |name: &str| entry_id(ITEMS, name).unwrap_or_else(|| panic!("Better End has {name}"));
        Gear {
            boots: item("betterend:crystalite_boots"),
            chestplate: item("betterend:crystalite_chestplate"),
            crystalite_elytra: item("betterend:elytra_crystalite"),
            armored_elytra: item("betterend:elytra_armored"),
            end_veil: effect_id(END_VEIL).expect("Better End has its veil"),
            blindness_resistance: attribute_id(BLINDNESS_RESISTANCE).expect("Better End has its attribute"),
        }
    })
});

fn hidden(effect: usize, duration: i32) -> EffectInstance {
    let mut instance = EffectInstance::new(effect, duration, 0, true, false);
    instance.show_icon = true;
    instance
}

/// `LivingEntityMixin.be_applyEffects`: what crystalite armour gives its wearer this tick, in that order.
pub fn worn_effects<'a>(worn: impl Fn(EquipmentSlot) -> Option<&'a ItemStack>, age: i32) -> Vec<EffectInstance> {
    let Some(gear) = &*GEAR else {
        return Vec::new();
    };
    let mut given = Vec::new();
    let renews = age & RENEWAL == 0;
    let in_set = |slot| worn(slot).is_some_and(|stack| tagged(ITEMS, CRYSTALITE_SET, stack.item));
    if renews && SET_SLOTS.into_iter().all(in_set) {
        given.push(hidden(REGENERATION, SET_DURATION));
    }
    for slot in [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head] {
        match worn(slot).map(|stack| stack.item) {
            Some(item) if item == gear.boots && renews => given.push(hidden(SPEED, PIECE_DURATION)),
            Some(item) if item == gear.chestplate || item == gear.crystalite_elytra => given.push(hidden(HASTE, PIECE_DURATION)),
            _ => {}
        }
    }
    given
}

/// `LivingEntityMixin.be_canBeAffected`.
pub fn resists(attributes: &Attributes, effect: usize) -> bool {
    effect == BLINDNESS && GEAR.as_ref().is_some_and(|gear| attributes.value(gear.blindness_resistance) > 0.0)
}

/// `LivingEntityMixin.be_increaseKnockback`: a weapon's knockback also counts for the push every hit gives.
pub fn added_knockback(weapon: Option<&ItemStack>) -> f64 {
    if !present() {
        return 0.0;
    }
    let modifiers = weapon.map(|weapon| weapon.modifiers(EquipmentSlot::MainHand)).unwrap_or_default();
    modifiers.iter().rev().find(|modifier| modifier.attribute == ATTACK_KNOCKBACK).map_or(0.0, |modifier| modifier.amount)
}

/// `EnderManMixin`: whether an enderman doesn't mind the look of someone with this on their head.
pub fn veiled(helmet: Option<&ItemStack>, has_effect: impl Fn(usize) -> bool) -> bool {
    GEAR.as_ref().is_some_and(|gear| has_effect(gear.end_veil) || helmet.is_some_and(|helmet| helmet.has_enchantment_effect(END_VEIL)))
}

/// BCLib's `LivingEntityMixin.be_travel`: how much of its speed a glider keeps, beyond what every elytra does.
pub fn glide_factor(chest: Option<&ItemStack>) -> Option<f64> {
    let gear = GEAR.as_ref()?;
    (chest?.item == gear.armored_elytra).then_some(ARMORED_ELYTRA_FACTOR)
}
