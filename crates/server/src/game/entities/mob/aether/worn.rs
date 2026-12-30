//! The accessories that armor stands and some mobs wear: `AccessoryInventory` on anything but a player, and
//! `MobAccessoryAttachment`, how likely a mob is to drop them.

use std::cell::Cell;

use calcite_data::attribute_ids::{ATTACK_DAMAGE, GRAVITY, STEP_HEIGHT};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{self, SimpleParticles};
use calcite_random::{LegacyRandom, RandomSource};

use super::super::afflictions::heal;
use super::super::equipment::{GUARANTEED_DROP_CHANCE, can_replace_equal};
use super::super::hurt::Place;
use super::super::interact::{Held, Interacted, Interactor};
use super::super::provided::enchant_from_tag;
use super::super::spawn_gear::Hazard;
use super::super::{MobKind, MobState, mob_mut, state};
use super::AetherEffect;
use crate::game::entities::default_stack;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::aether_gear::{RESTING, depth_strider, flame_position, lava_lift, water_lift};
use crate::game::play::aether_player::{ADD_VALUE, BUBBLE_AIR, CAPE_STEP, CAPE_STEP_HEIGHT, FALL_FORGOTTEN_ABOVE, LEAST_GRAVITY, PUNCH_DAMAGE, REGENERATION_INTERVAL, SLOW_FALL, SLOW_FALL_FROM, accessory_name};
use crate::game::play::body::Footstep;
use crate::modded::aether::damage::full_set;
use crate::modded::aether::player::{ATTACHMENTS, Accessories, CAPE, GLOVES, PENDANT, RINGS, SHIELD, SLOTS, can_wear, equip_sound, punch_damage, slot_accepts};
use crate::world::Level;

const ACCESSORIES: &str = "aether:accessories";
const MOB_ACCESSORY: &str = "aether:mob_accessory";
const DROP_CHANCES: &str = "drop_chances";
const PREVENT_EQUIPMENT_DROP: &str = "minecraft:prevent_equipment_drop";
const SPAWN_ENCHANTMENTS: &str = "minecraft:on_mob_spawn_equipment";
const HELD_ACCESSORIES: &str = "aether:accessories";
const ITEMS: &str = "minecraft:item";
const FLAME: &str = "minecraft:flame";
const DEFAULT_DROP_CHANCE: f32 = 0.085;
const ALWAYS_DROPPED_ABOVE: f32 = 1.0;
const PIGLIN_CHANCE: f32 = 0.1;
const GLOVES_ODDS: i32 = 4;
const ENCHANT_CHANCE: f32 = 0.5;
const SWIM_SPEED: f32 = 0.04;
const LAVA_SWIM_BOOST: f32 = 1.75;
const HUMANOID_ARMOR: [EquipmentSlot; 4] = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head];
/// The mobs that spawn with accessories (`EntityHooks.canMobSpawnWithAccessories`).
const SPAWN_WEARERS: [&str; 6] = ["minecraft:zombie", "minecraft:zombie_villager", "minecraft:husk", "minecraft:skeleton", "minecraft:stray", "minecraft:piglin"];
const PIGLIN: &str = "minecraft:piglin";
const PENDANT_PICKERS: [&str; 2] = [PIGLIN, "minecraft:zombified_piglin"];
/// The slots a mob drops from by chance, and what `MobAccessoryAttachment` calls them.
const CHANCED: [(usize, &str); 2] = [(GLOVES, "gloves_slot"), (PENDANT, "pendant_slot")];

/// What an armor stand or a mob wears.
#[derive(Clone, Default)]
pub struct Worn {
    pub accessories: Accessories,
    /// Whether anything asked for the attachment yet, which makes it and has it saved.
    attached: Cell<bool>,
}

/// The chance that each of `CHANCED` drops, once anything asked.
pub type Chances = [Option<f32>; 2];

const FRESH_CHANCES: Chances = [Some(DEFAULT_DROP_CHANCE); 2];

fn kind_name(kind: usize) -> &'static str {
    calcite_data::entity_types()[kind].name
}

/// What a new entity of a kind wears, if it can wear anything.
pub fn bare(kind: usize) -> Option<Box<Worn>> {
    (crate::modded::aether::present() && can_wear(kind_name(kind))).then(Box::default)
}

pub fn accessories(mob: &MobState) -> Option<&Accessories> {
    mob.worn.as_deref().map(|worn| &worn.accessories)
}

/// Whether an entity of a kind has a slot (`AccessoryInventory.hasSlot`), and it takes a stack.
fn may_wear(kind: usize, slot: usize, stack: &ItemStack) -> bool {
    let has = match kind_name(kind) {
        super::super::armor_stand::ARMOR_STAND => !RINGS.contains(&slot),
        name => can_wear(name) && matches!(slot, GLOVES | PENDANT),
    };
    has && slot_accepts(slot, stack)
}

/// The whole of what an entity wears, for a player who starts seeing it.
pub fn full_packet(entity: &Entity) -> Option<Vec<u8>> {
    let worn = state(entity)?.worn.as_deref()?;
    worn.attached.set(true);
    Some(worn.accessories.full_packet(entity.id))
}

pub fn save(mob: &MobState, put: &mut impl FnMut(&str, Tag)) {
    let mut attachments = Compound::new();
    if let Some(worn) = mob.worn.as_deref().filter(|worn| worn.attached.get()) {
        attachments.insert(ACCESSORIES.to_owned(), worn.accessories.save());
    }
    if let Some(chances) = &mob.accessory_chances {
        let mut kept = Compound::new();
        for ((_, name), chance) in CHANCED.iter().zip(chances.iter()) {
            if let Some(chance) = chance {
                kept.insert((*name).to_owned(), Tag::Float(*chance));
            }
        }
        let mut tag = Compound::new();
        tag.insert(DROP_CHANCES.to_owned(), Tag::Compound(kept));
        attachments.insert(MOB_ACCESSORY.to_owned(), Tag::Compound(tag));
    }
    if !attachments.is_empty() {
        put(ATTACHMENTS, Tag::Compound(attachments.into_java_order()));
    }
}

pub fn load(mob: &mut MobState, tag: &Compound) {
    if !crate::modded::aether::present() {
        return;
    }
    let attachments = tag.compound(ATTACHMENTS);
    if let Some(worn) = &mut mob.worn {
        let saved = attachments.and_then(|tag| tag.get(ACCESSORIES)).and_then(Accessories::parse);
        worn.attached.set(saved.is_some());
        let last = std::mem::take(&mut worn.accessories.last);
        worn.accessories = Accessories { last, ..saved.unwrap_or_default() };
    }
    let chances = attachments.and_then(|tag| tag.compound(MOB_ACCESSORY)).and_then(|tag| tag.compound(DROP_CHANCES));
    mob.accessory_chances = chances.map(|chances| Box::new(CHANCED.map(|(_, name)| chances.float(name))));
}

/// What a mob that turns into another takes along.
pub fn converted(old: &MobState, new: &mut MobState) {
    if let (Some(old), Some(new)) = (&old.worn, &mut new.worn) {
        new.clone_from(old);
    }
    new.accessory_chances.clone_from(&old.accessory_chances);
}

/// Whether a mod's gear or accessories may do something to their wearer each tick, which only a mob's whole tick sees to.
pub fn acts_on(mob: &MobState) -> bool {
    let decked = mob.worn.as_deref().is_some_and(|worn| {
        let Accessories { items, last, .. } = &worn.accessories;
        !worn.attached.get() || items.iter().chain(last).any(Option::is_some)
    });
    decked || !mob.equipment.is_bare() && has_mod_gear() && EquipmentSlot::VALUES.into_iter().filter_map(|slot| mob.equipment.get(slot)).any(is_from_mod)
}

fn has_mod_gear() -> bool {
    crate::modded::aether::present() || crate::modded::betterend::present()
}

fn is_from_mod(stack: &ItemStack) -> bool {
    calcite_data::registry(ITEMS).and_then(|items| items.name_of(stack.item as usize)).is_some_and(|name| !name.starts_with("minecraft:"))
}

/// `AccessoryInventory.tick`, at the end of a living entity's own.
pub fn tick(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let Some(worn) = state(entity).and_then(|mob| mob.worn.as_deref()) else {
        return;
    };
    worn.attached.set(true);
    let Accessories { items, last, .. } = &worn.accessories;
    if items.iter().chain(last).all(Option::is_none) {
        return;
    }
    let changed: Vec<usize> = (0..SLOTS).filter(|&slot| items[slot] != last[slot]).collect();
    for &slot in &changed {
        changed_slot(entity, slot);
    }
    if let Some(accessories) = state(entity).and_then(accessories).filter(|_| !changed.is_empty()) {
        effects.push(Effect::ToTrackers(accessories.packet(entity.id, changed.into_iter())));
    }
    for slot in 0..SLOTS {
        let item = state(entity).and_then(accessories).and_then(|worn| worn.items[slot].as_ref()).map(|stack| stack.item);
        if let Some(name) = item.and_then(accessory_name) {
            act(entity, slot, name, effects);
        }
    }
}

fn changed_slot(entity: &mut Entity, slot: usize) {
    let Entity { data, behavior, .. } = entity;
    let MobState { worn: Some(worn), living, kind, .. } = mob_mut(behavior) else {
        return;
    };
    let now = worn.accessories.items[slot].clone();
    let before = std::mem::replace(&mut worn.accessories.last[slot], now.clone());
    let swapped = before.as_ref().map(|stack| stack.item) != now.as_ref().map(|stack| stack.item);
    if slot == GLOVES {
        living.attributes.remove_modifier(ATTACK_DAMAGE, PUNCH_DAMAGE);
    }
    match before.filter(|_| swapped).and_then(|stack| accessory_name(stack.item)) {
        Some("agility_cape") => {
            living.attributes.remove_modifier(STEP_HEIGHT, CAPE_STEP_HEIGHT);
        }
        Some("invisibility_cloak") => {
            if let MobKind::ArmorStand(stand) = kind {
                stand.set_invisible(data, false);
            }
        }
        _ => {}
    }
    if let Some(damage) = now.as_ref().filter(|_| slot == GLOVES).and_then(punch_damage) {
        living.attributes.add_or_update_transient_modifier(ATTACK_DAMAGE, PUNCH_DAMAGE, damage, ADD_VALUE);
    }
}

fn act(entity: &mut Entity, slot: usize, name: &str, effects: &mut Vec<Effect>) {
    match name {
        "agility_cape" => {
            let attributes = &mut mob_mut(&mut entity.behavior).living.attributes;
            if attributes.modifier(STEP_HEIGHT, CAPE_STEP_HEIGHT).is_none() {
                attributes.add_or_update_transient_modifier(STEP_HEIGHT, CAPE_STEP_HEIGHT, CAPE_STEP, ADD_VALUE);
            }
        }
        "invisibility_cloak" => {
            let Entity { data, behavior, .. } = entity;
            if let MobKind::ArmorStand(stand) = &mut mob_mut(behavior).kind
                && !stand.invisible()
            {
                stand.set_invisible(data, true);
            }
        }
        "valkyrie_cape" | "golden_feather" => fall_slowly(entity),
        "iron_bubble" if entity.under_water() => entity.data.set_air(BUBBLE_AIR),
        "regeneration_stone" if entity.tick_count % REGENERATION_INTERVAL == 0 => heal(entity, 1.0),
        "ice_pendant" | "ice_ring" if !entity.wetness.contact.is_in_any() => {
            effects.push(Effect::Aether(Box::new(AetherEffect::WornFreezes { slot, block: entity.body.block_position() })));
        }
        _ => {}
    }
}

/// `SlowFallAccessory.handleSlowFall`.
fn fall_slowly(entity: &mut Entity) {
    let still = super::super::gliding::fall_flying(entity) || entity.wetness.contact.is_in_any();
    let attributes = &mut mob_mut(&mut entity.behavior).living.attributes;
    attributes.ensure(GRAVITY);
    let gravity = attributes.value(GRAVITY);
    let body = &mut entity.body;
    if body.delta[1] <= SLOW_FALL_FROM && !body.on_ground && !still && gravity > LEAST_GRAVITY {
        body.delta[1] *= SLOW_FALL;
    }
    if body.delta[1] > FALL_FORGOTTEN_ABOVE && body.fall_distance > 1.0 {
        body.fall_distance = 1.0;
    }
}

/// Whether a mob or an armor stand wears a whole set of the Aether's armor.
pub fn wears_set(mob: &MobState, set: &str) -> bool {
    !mob.equipment.is_bare() && full_set(set, |slot| mob.equipment.get(slot), accessories(mob))
}

/// `ArmorAbilityListener.onEntityUpdate` for anything but a player, once its tick is over.
pub fn armor_tick(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    let Some(mob) = state(entity).filter(|mob| !mob.equipment.is_bare()) else {
        return;
    };
    let input = [mob.living.xxa, mob.living.yya, mob.living.zza];
    if entity.in_water() && wears_set(mob, "neptune") {
        let rise = entity.body.delta[1];
        let boost = water_lift(mob.equipment.get(EquipmentSlot::MainHand), entity.data.swimming() && rise < 0.0);
        entity.body.move_relative(SWIM_SPEED * boost, input);
        let rise = entity.body.delta[1];
        if entity.data.swimming() || rise > 0.0 || entity.data.crouching() {
            let physique = super::super::physique::physique(entity);
            let around = crate::game::play::body::Place { world: place.world, level: place.level, size: entity.size() };
            entity.body.move_by(&around, &physique, [0.0, rise * f64::from(boost), 0.0]);
        }
    }
    if state(entity).is_some_and(|mob| wears_set(mob, "phoenix")) {
        entity.fire_ticks = entity.fire_ticks.min(0);
        if entity.in_lava() {
            entity.body.reset_fall();
            let boots = state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::Feet));
            let boost = LAVA_SWIM_BOOST + depth_strider(boots) as f32;
            entity.body.move_relative(SWIM_SPEED * boost, input);
        }
        let at = entity.body.position;
        let position = place.world.levels[place.level].random.draw_shared(|random| flame_position(at, random));
        let particles = SimpleParticles { particle: calcite_data::particle_id(FLAME), position, spread: [0.0; 3], speed: [0.0; 3], count: 1 };
        effects.push(Effect::Nearby(play::simple_particles(&particles), position));
    }
}

/// `PhoenixArmor.boostVerticalLavaSwimming`: how much faster its wearer rises in lava, as it moves through it.
pub fn lava_rise(entity: &mut Entity) -> Option<f32> {
    if !entity.in_lava() || entity.in_water() {
        return None;
    }
    let mob = state(entity).filter(|mob| wears_set(mob, "phoenix"))?;
    let lift = lava_lift(mob.equipment.get(EquipmentSlot::Feet));
    entity.fire_ticks = entity.fire_ticks.min(0);
    entity.body.reset_fall();
    Some(lift)
}

/// `GravititeArmor.boostedJump`.
pub fn jumped(entity: &mut Entity) {
    if state(entity).is_some_and(|mob| wears_set(mob, "gravitite")) {
        entity.body.delta[1] += 1.0;
        entity.body.needs_sync = true;
    }
}

fn gloves_of(chestplate: &ItemStack) -> Option<&'static str> {
    let name = calcite_data::registry(ITEMS)?.name_of(chestplate.item as usize)?;
    Some(match name.strip_prefix("minecraft:")?.strip_suffix("_chestplate")? {
        "leather" => "aether:leather_gloves",
        "golden" => "aether:golden_gloves",
        "chainmail" => "aether:chainmail_gloves",
        "iron" => "aether:iron_gloves",
        "diamond" => "aether:diamond_gloves",
        _ => return None,
    })
}

/// `EntityHooks.spawnWithAccessories`, once a mob has the armor it spawns with.
pub fn populate(mob: &mut MobState, kind: usize, random: &mut LegacyRandom, hazard: &Hazard) {
    let name = kind_name(kind);
    if mob.worn.is_none() || !SPAWN_WEARERS.contains(&name) {
        return;
    }
    let mut given: [Option<&str>; 2] = [None; 2];
    if name == PIGLIN {
        if !mob.baby() {
            for (given, item) in given.iter_mut().zip(["aether:golden_gloves", "aether:golden_pendant"]) {
                *given = (random.next_float() < PIGLIN_CHANCE).then_some(item);
            }
        }
    } else if HUMANOID_ARMOR.iter().all(|&slot| mob.equipment.get(slot).is_some()) && random.next_int_bounded(GLOVES_ODDS) == 1 {
        given[0] = mob.equipment.get(EquipmentSlot::Chest).and_then(gloves_of);
    }
    let Some(worn) = &mut mob.worn else {
        return;
    };
    worn.attached.set(true);
    let special = hazard.special();
    for ((slot, _), given) in CHANCED.iter().zip(given) {
        let item = &mut worn.accessories.items[*slot];
        if item.is_none() {
            *item = given.and_then(default_stack);
        }
    }
    for (slot, _) in CHANCED {
        if let Some(stack) = &mut worn.accessories.items[slot]
            && random.next_float() < ENCHANT_CHANCE * special
        {
            let cost = (5.0 + special * random.next_int_bounded(18) as f32) as i32;
            enchant_from_tag(stack, random, cost, SPAWN_ENCHANTMENTS);
        }
    }
}

/// Which of `CHANCED` a mob picks an item up for (`AetherMixinHooks.getIdentifierForItem`).
fn picked_for(kind: usize, stack: &ItemStack) -> Option<usize> {
    let name = accessory_name(stack.item)?;
    if name.ends_with("_gloves") {
        return Some(0);
    }
    (name.ends_with("_pendant") && PENDANT_PICKERS.contains(&kind_name(kind))).then_some(1)
}

/// What gloves add to a punch when new.
fn base_punch(gloves: &ItemStack) -> f64 {
    match accessory_name(gloves.item) {
        Some("zanite_gloves") => 0.5,
        _ => punch_damage(gloves).unwrap_or(0.0),
    }
}

fn replaces(slot: usize, new: &ItemStack, current: Option<&ItemStack>) -> bool {
    let Some(current) = current else {
        return true;
    };
    if current.is_enchanted() {
        return false;
    }
    let (new_damage, current_damage) = (base_punch(new), base_punch(current));
    if slot == GLOVES && new_damage != current_damage {
        return new_damage > current_damage;
    }
    can_replace_equal(new, current)
}

/// `MobMixin.equipItemIfPossible`: a mob wears gloves or a pendant it comes upon, whatever else it did with them.
pub fn pick_up(entity: &mut Entity, stack: &ItemStack, effects: &mut Vec<Effect>) -> bool {
    if !crate::modded::aether::present() {
        return false;
    }
    let kind = entity.kind;
    let Entity { random, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    let chances = mob.accessory_chances.get_or_insert_with(|| Box::new(FRESH_CHANCES));
    let Some(which) = picked_for(kind, stack) else {
        return false;
    };
    let slot = CHANCED[which].0;
    let current = mob.worn.as_deref().and_then(|worn| worn.accessories.items[slot].clone());
    if !replaces(slot, stack, current.as_ref()) {
        return false;
    }
    if let Some(current) = current
        && (random.next_float() - 0.1).max(0.0) < chances[which].unwrap_or(0.0)
    {
        effects.push(Effect::Drop(current));
    }
    if chances[which].is_some() {
        chances[which] = Some(GUARANTEED_DROP_CHANCE);
    }
    if let Some(worn) = &mut mob.worn {
        worn.accessories.items[slot] = Some(stack.clone());
        worn.attached.set(true);
    }
    mob.persistence_required = true;
    true
}

/// `EntityHooks.modifyExperience`: a mob is worth more for what it wears.
pub fn experience(entity: &mut Entity, reward: i32) -> i32 {
    let Entity { random, behavior, .. } = entity;
    let MobState { worn: Some(worn), accessory_chances: Some(chances), .. } = mob_mut(behavior) else {
        return reward;
    };
    if reward <= 0 {
        return reward;
    }
    let mut reward = reward;
    for ((slot, _), chance) in CHANCED.iter().zip(chances.iter()) {
        if worn.accessories.items[*slot].is_some() && chance.unwrap_or(0.0) <= ALWAYS_DROPPED_ABOVE {
            reward += 1 + random.next_int_bounded(3);
        }
    }
    reward
}

/// `AccessoryInventory.dropOnDeath`.
pub fn drop_on_death(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let Entity { random, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    let is_mob = mob.kind.is_mob();
    let recently_hit = mob.combat.killed_by_player();
    let Some(worn) = &mut mob.worn else {
        return;
    };
    worn.attached.set(true);
    let mut drops: Vec<ItemStack> = worn.accessories.items.iter_mut().filter_map(Option::take).filter(|stack| !stack.has_enchantment_effect(PREVENT_EQUIPMENT_DROP)).collect();
    if is_mob {
        let level_of = |name, stack: Option<&ItemStack>| calcite_data::entry_id("minecraft:enchantment", name).and_then(|enchantment| Some(stack?.enchantment_level(enchantment))).unwrap_or(0);
        let looting = level_of("minecraft:looting", mob.equipment.get(EquipmentSlot::MainHand));
        let chances = mob.accessory_chances.get_or_insert_with(|| Box::new(FRESH_CHANCES));
        for chance in chances.iter() {
            let Some(first) = drops.first().cloned() else {
                break;
            };
            let chance = chance.unwrap_or(0.0);
            drops.retain(|stack| !stack.same_item_same_components(&first));
            let mut dropped = first;
            let kept = level_of("minecraft:vanishing_curse", Some(&dropped)) == 0 && recently_hit && (random.next_float() - looting as f32 * 0.01).max(0.0) < chance;
            if !kept {
                continue;
            }
            if chance <= ALWAYS_DROPPED_ABOVE && dropped.is_damageable() {
                let max = dropped.max_damage();
                let spread = random.next_int_bounded((max - 3).max(1));
                dropped.set_damage_value(max - random.next_int_bounded(1 + spread));
            }
            drops.push(dropped);
        }
    }
    effects.extend(drops.into_iter().map(Effect::Drop));
}

/// `EntityHooks.interactWithArmorStand`: a player puts an accessory on an armor stand, or takes one off with an empty
/// hand.
pub fn interact(entity: &mut Entity, interactor: &Interactor) -> Option<Interacted> {
    let at = entity.body.block_position().map(|axis| f64::from(axis) + 0.5);
    let turned = (f64::from(entity.body.rotation[0]) / 90.0 + 0.5).floor() as i64 & 1 == 1;
    let Entity { data, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    let source = mob.sound_source();
    let MobState { worn: Some(worn), kind: MobKind::ArmorStand(stand), .. } = mob else {
        return None;
    };
    let items = &mut worn.accessories.items;
    if interactor.held.is_empty() {
        let slot = slot_at(items, interactor.location, stand.small(), turned)?;
        let taken = items[slot].take();
        return taken.map(|taken| Interacted { swing: None, held: Held::Swapped(Some(taken)), effects: Vec::new() });
    }
    let held = interactor.held;
    if !calcite_data::tagged(ITEMS, HELD_ACCESSORIES, held.item) {
        return None;
    }
    let name = accessory_name(held.item)?;
    let slot = [GLOVES, PENDANT, CAPE, SHIELD].into_iter().find(|&slot| slot_accepts(slot, held)).filter(|_| name != "invisibility_cloak")?;
    let old = items[slot].replace(held.clone());
    worn.attached.set(true);
    let own_sound = matches!(slot, GLOVES | PENDANT).then(|| equip_sound(held)).flatten();
    let sound = own_sound.unwrap_or_else(|| super::super::voice::sound_id("minecraft:item.armor.equip_generic"));
    let effects = vec![Effect::Sound(Footstep { sound: sound.into(), volume: 1.0, pitch: 1.0, position: at }, source)];
    if slot == GLOVES {
        stand.set_show_arms(data, true);
    }
    let held = if interactor.creative && old.is_none() { Held::Kept } else { Held::Swapped(old) };
    Some(Interacted { swing: None, held, effects })
}

/// `EntityHooks.slotToUnequip`: what of an armor stand a hand is on.
fn slot_at(items: &[Option<ItemStack>; SLOTS], location: [f64; 3], small: bool, turned: bool) -> Option<usize> {
    let [x, y, z] = location.map(|axis| if small { axis * 2.0 } else { axis });
    let front = if turned { z } else { x };
    let within = |(small_from, small_to): (f64, f64), (from, to): (f64, f64)| if small { y >= small_from && y < small_to } else { y >= from && y < to };
    if items[GLOVES].is_some() && front.abs() >= if small { 0.15 } else { 0.2 } && within((0.65, 1.15), (0.75, 1.15)) {
        Some(GLOVES)
    } else if items[PENDANT].is_some() && within((1.2, 0.9 + 0.8), (1.3, 0.9 + 0.6)) {
        Some(PENDANT)
    } else if items[CAPE].is_some() && within((1.0, 1.7), (1.1, 1.4)) {
        Some(CAPE)
    } else if items[SHIELD].is_some() && within((0.9, 1.5), (1.0, 1.2)) {
        Some(SHIELD)
    } else {
        None
    }
}

/// `EquipAccessoryDispenseBehavior` on anything but a player. `None` if the entity can't wear accessories at all, or
/// whether it took the accessory.
pub fn equip_from_dispenser(entity: &mut Entity, stack: &mut ItemStack, effects: &mut Vec<Effect>) -> Option<bool> {
    let kind = entity.kind;
    let position = entity.body.position;
    let Entity { data, behavior, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        return None;
    };
    let source = mob.sound_source();
    let worn = mob.worn.as_deref_mut()?;
    worn.attached.set(true);
    let Some(slot) = (0..SLOTS).find(|&slot| worn.accessories.items[slot].is_none() && may_wear(kind, slot, stack)) else {
        return Some(false);
    };
    let equipped = stack.split(1);
    if let Some(sound) = equip_sound(&equipped) {
        effects.push(Effect::Sound(Footstep { sound: sound.into(), volume: 1.0, pitch: 1.0, position }, source));
    }
    worn.accessories.items[slot] = Some(equipped);
    if let MobKind::ArmorStand(stand) = &mut mob.kind {
        if slot == GLOVES {
            stand.set_show_arms(data, true);
        }
    } else if SPAWN_WEARERS.contains(&kind_name(kind)) {
        let chances = mob.accessory_chances.get_or_insert_with(|| Box::new(FRESH_CHANCES));
        if let Some(chance) = CHANCED.iter().position(|(chanced, _)| *chanced == slot).and_then(|which| chances[which].as_mut()) {
            *chance = GUARANTEED_DROP_CHANCE;
        }
        mob.persistence_required = true;
    }
    Some(true)
}

/// `ItemStack.hurtAndBreak` on a worn accessory. Whether it broke.
pub fn wear(mob: &mut MobState, slot: usize, amount: i32, place: &Level) -> bool {
    let Some(worn) = mob.worn.as_deref_mut().filter(|_| amount > 0) else {
        return false;
    };
    let Some(mut stack) = worn.accessories.items[slot].take() else {
        return false;
    };
    let tool = stack.clone();
    let broke = stack.hurt_and_break_unowned(amount, &mut crate::game::enchanted_conditions::tool_checks(place, &tool));
    worn.accessories.items[slot] = Some(stack).filter(|stack| !stack.is_empty());
    broke
}

/// `ShieldOfRepulsionAccessory.deflectProjectile`: whether something that isn't a player turns projectiles away.
pub fn repels(entity: &Entity) -> bool {
    repulsion_slot(entity).is_some() && matches!(entity.body.delta, [0.0, y, 0.0] if y == 0.0 || y == RESTING)
}

/// Which slot holds the shield that does so.
pub fn repulsion_slot(entity: &Entity) -> Option<usize> {
    state(entity).and_then(accessories)?.slot_with("aether:shield_of_repulsion")
}

/// Whether what it wears holds it up on powder snow (`AllowWalkingOnSnow`).
pub fn walks_on_powder_snow(mob: &MobState) -> bool {
    accessories(mob).is_some_and(holds_on_powder_snow)
}

pub fn holds_on_powder_snow(worn: &Accessories) -> bool {
    worn.wears("aether:valkyrie_cape") || worn.wears("aether:golden_feather")
}

/// `EquipmentUtil.hasSwetCape`.
pub fn in_swet_cape(mob: &MobState) -> bool {
    accessories(mob).is_some_and(|worn| worn.wears("aether:swet_cape"))
}

/// Whether swets leave it be.
pub fn pacifies_swets(mob: &MobState) -> bool {
    accessories(mob).is_some_and(|worn| worn.wears_tagged("aether:pacifies_swets"))
}
