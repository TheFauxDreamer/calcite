//! What The Aether's armor sets, tools and Zanite accessories do for a player: `ArmorAbilityListener`,
//! `ToolAbilityListener` and the mining half of `AccessoryAbilityListener`.

use calcite_data::{BlockState, entry_id};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{self, SimpleParticles};
use calcite_random::RandomSource;

use super::PlayListener;
use super::combat::Arena;
use super::mining::Tool;
use super::sight::Signal;
use crate::game::play::advancements::{Broadcast, InventoryContents};
use crate::game::send;
use crate::modded::aether::damage::full_set;
use crate::modded::aether::player::{Accessories, GLOVES};
use crate::world::drops::{ItemDrop, Motion};

const ITEMS: &str = "minecraft:item";
const AETHER_BLOCK: &str = "aether:treated_as_aether_block";
const VANILLA_BLOCK: &str = "aether:treated_as_vanilla_block";
const AETHER_ITEM: &str = "aether:treated_as_aether_item";
const AMBROSIUM: &str = "aether:ambrosium_shard";
const SENTRY_BOOTS: &str = "aether:sentry_boots";
const ZANITE_RING: &str = "aether:zanite_ring";
const ZANITE_PENDANT: &str = "aether:zanite_pendant";
/// `ConstantsUtil.DEFAULT_DELTA_MOVEMENT_Y`.
pub(in crate::game) const RESTING: f64 = -0.0784000015258789;
const SHIELD_OF_REPULSION: &str = "aether:shield_of_repulsion";
const PHOENIX_BOW: &str = "aether:phoenix_bow";
const BOW_SECONDS: i32 = 20;
const FLAMING_BOW_SECONDS: i32 = 40;
const FLAME: &str = "minecraft:flame";
const HANDLED: [&str; 4] = ["pickaxe", "axe", "shovel", "hoe"];
const AMBROSIUM_CHANCE: i32 = 50;
const ZANITE_WEAR_CHANCE: i32 = 6;
const GRAVITITE_JUMP: [f64; 3] = [0.0, 1.0, 0.0];
const FLIGHT_FROM: i32 = 2;
const FLIGHT_TICKS: i32 = 52;
const FLIGHT_MOST: f32 = 15.0;
const FLIGHT_STEP: f32 = 0.25;
const FLIGHT_LIFT: f32 = 0.025;
const SUBMERGE_STEP: f64 = 0.1;
const WATER_BOOST: f32 = 0.4;
const WATER_BOOST_STEP: f32 = 0.4;
const LAVA_BOOST: f32 = 1.5;
const LAVA_BOOST_STEP: f32 = 0.05;
const MOST_LEVELS: i32 = 3;
const OBSIDIAN_INTERVAL: i64 = 15;
const OBSIDIAN_TIME: i32 = 20;
const FIZZ_EVENT: i32 = 1501;
const PHOENIX: [(EquipmentSlot, &str); 4] =
    [(EquipmentSlot::Feet, "boots"), (EquipmentSlot::Legs, "leggings"), (EquipmentSlot::Chest, "chestplate"), (EquipmentSlot::Head, "helmet")];

/// Whether a stack is one of the tools of this material.
fn tool_of(stack: &ItemStack, material: &str) -> bool {
    HANDLED.iter().any(|kind| is(stack, &format!("aether:{material}_{kind}")))
}

fn is(stack: &ItemStack, name: &str) -> bool {
    entry_id(ITEMS, name) == Some(stack.item)
}

fn enchanted(stack: Option<&ItemStack>, name: &str) -> i32 {
    entry_id("minecraft:enchantment", name).and_then(|enchantment| Some(stack?.enchantment_level(enchantment))).unwrap_or(0).min(MOST_LEVELS)
}

pub(in crate::game) fn depth_strider(boots: Option<&ItemStack>) -> i32 {
    enchanted(boots, "minecraft:depth_strider")
}

/// `ZaniteAccessory.handleMiningSpeed`.
fn zanite_speed(speed: f32, stack: &ItemStack) -> f32 {
    speed * (1.4 + stack.damage_value() as f32 / (stack.max_damage() as f32 * 3.0))
}

/// `PhoenixArmor.boostWithDepthStrider` for rising and sinking in lava.
pub(in crate::game) fn lava_lift(boots: Option<&ItemStack>) -> f32 {
    LAVA_BOOST + depth_strider(boots) as f32 * LAVA_BOOST_STEP
}

/// `NeptuneArmor.boostWithDepthStrider`, which looks for Infinity in the main hand.
pub(in crate::game) fn water_lift(main_hand: Option<&ItemStack>, dives: bool) -> f32 {
    let boost = WATER_BOOST + enchanted(main_hand, "minecraft:infinity") as f32 * WATER_BOOST_STEP;
    if dives { boost * 0.5 } else { boost }
}

/// `ArmorHooks.fallCancellation`.
pub(in crate::game) fn breaks_falls<'a>(worn: impl Fn(EquipmentSlot) -> Option<&'a ItemStack> + Copy, accessories: Option<&Accessories>) -> bool {
    crate::modded::aether::present() && (worn(EquipmentSlot::Feet).is_some_and(|boots| is(boots, SENTRY_BOOTS)) || ["gravitite", "valkyrie"].iter().any(|set| full_set(set, worn, accessories)))
}

impl PlayListener {
    pub(in crate::game) fn wears_set(&self, set: &str) -> bool {
        self.aether().is_some_and(|aether| full_set(set, |slot| self.inventory.item_by_slot(slot), Some(&aether.accessories)))
    }

    /// `ShieldOfRepulsionAccessory.deflectProjectile`: whether the player stands still with one on.
    pub(in crate::game) fn repels_projectiles(&self) -> bool {
        self.aether().is_some_and(|aether| {
            let still = || matches!(self.movement.body.delta, [0.0, y, 0.0] if y == 0.0 || y == RESTING);
            aether.accessories.wears(SHIELD_OF_REPULSION) && (!aether.moving || still())
        })
    }

    /// `PhoenixBowItem.createProjectile`: for how many seconds what the bow's arrows hit burns.
    pub(super) fn phoenix_time(&self, bow: &ItemStack) -> Option<i32> {
        is(bow, PHOENIX_BOW).then(|| if enchanted(self.main_hand(), "minecraft:flame") > 0 { FLAMING_BOW_SECONDS } else { BOW_SECONDS })
    }

    /// `AccessoryHooks.damageGloves`.
    pub(in crate::game) fn wear_gloves(&mut self) {
        if self.aether().is_some_and(|aether| aether.accessories.items[GLOVES].is_some()) {
            self.signal(Signal::AetherWear(GLOVES, 1));
        }
    }

    pub(super) fn gear_breaks_fall(&self) -> bool {
        breaks_falls(|slot| self.inventory.item_by_slot(slot), self.aether().map(|aether| &aether.accessories))
    }

    /// `GravititeArmor.boostedJump`.
    pub(super) fn boost_jump(&mut self, arena: &Arena) {
        let asked = self.aether().is_some_and(|aether| aether.gravitite_jump);
        if asked && self.movement.body.on_ground && self.wears_set("gravitite") {
            self.movement.body.push(GRAVITITE_JUMP);
            send(arena.commands, play::set_entity_motion(self.entity_id, self.movement.body.delta));
        }
    }

    /// `ArmorAbilityListener.onEntityUpdate`.
    pub(super) fn tick_aether_armor(&mut self, arena: &mut Arena) {
        if self.aether.is_none() {
            return;
        }
        self.fly_with_valkyrie_armor();
        self.swim_with_neptune_armor(arena);
        self.burn_with_phoenix_armor(arena);
        self.cool_phoenix_armor(arena);
    }

    /// `ValkyrieArmor.handleFlight`.
    fn fly_with_valkyrie_armor(&mut self) {
        if self.abilities.flying() || !self.wears_set("valkyrie") {
            return;
        }
        let grounded = self.movement.body.on_ground || self.movement.wetness.contact.is_in_any();
        let Some(aether) = &mut self.aether else {
            return;
        };
        if aether.jumping && !grounded {
            aether.flight_modifier = aether.flight_modifier.min(FLIGHT_MOST);
            if aether.flight_timer <= FLIGHT_FROM {
                aether.flight_timer += 1;
            } else if aether.flight_timer < FLIGHT_TICKS {
                aether.flight_modifier += FLIGHT_STEP;
                aether.flight_timer += 1;
            }
        } else if !aether.jumping {
            aether.flight_modifier = 1.0;
        }
        if grounded {
            aether.flight_timer = 0;
            aether.flight_modifier = 1.0;
        }
        if aether.jumping && !grounded && aether.flight_timer > FLIGHT_FROM && aether.flight_timer < FLIGHT_TICKS && aether.flight_modifier > 1.0 {
            self.movement.body.delta[1] = f64::from(FLIGHT_LIFT * aether.flight_modifier);
        }
        self.movement.reset_flying_ticks();
    }

    /// `NeptuneArmor.boostWaterSwimming`. The keys the player holds, which would push it along, are the client's.
    fn swim_with_neptune_armor(&mut self, arena: &Arena) {
        let boosted = self.in_water() && self.wears_set("neptune");
        let Some(aether) = &mut self.aether else {
            return;
        };
        if !boosted {
            aether.neptune_submerge = 0.0;
            return;
        }
        aether.neptune_submerge = (aether.neptune_submerge + SUBMERGE_STEP).min(1.0);
        let submerged = aether.neptune_submerge as f32;
        let rise = self.movement.body.delta[1];
        let boost = water_lift(self.inventory.item_by_slot(EquipmentSlot::MainHand), self.is_swimming() && rise < 0.0) * submerged;
        if self.is_swimming() || rise > 0.0 || self.is_crouched() {
            let movement = [0.0, rise * f64::from(boost), 0.0];
            self.situated(arena.shared, arena.commands, |mover, situation| mover.body.move_by(&situation.place, &situation.physique, movement));
        }
    }

    /// How a Phoenix set's wearer rises and sinks in lava, as it moves through it (`boostVerticalLavaSwimming`).
    pub(super) fn swim_in_lava_with_phoenix_armor(&mut self) -> Option<f32> {
        if !self.in_lava() || self.in_water() || !self.wears_set("phoenix") {
            return None;
        }
        self.clear_fire();
        self.movement.body.reset_fall();
        let aether = self.aether.as_mut()?;
        aether.phoenix_submerge = (aether.phoenix_submerge + SUBMERGE_STEP).min(1.0);
        let submerged = aether.phoenix_submerge as f32;
        Some(lava_lift(self.inventory.item_by_slot(EquipmentSlot::Feet)) * submerged)
    }

    fn clear_fire(&mut self) {
        self.set_remaining_fire_ticks(self.remaining_fire_ticks().min(0));
    }

    /// `PhoenixArmor.boostLavaSwimming`.
    fn burn_with_phoenix_armor(&mut self, arena: &Arena) {
        let (wears, in_lava) = (self.wears_set("phoenix"), self.in_lava());
        if wears {
            self.clear_fire();
            if in_lava {
                self.movement.body.reset_fall();
            }
            let at = self.movement.body.position;
            let position = arena.shared.world.levels[self.level].random.draw_shared(|random| flame_position(at, random));
            let particles = SimpleParticles { particle: calcite_data::particle_id(FLAME), position, spread: [0.0; 3], speed: [0.0; 3], count: 1 };
            self.send_particles_about(position, play::simple_particles(&particles), arena.commands);
        }
        if let Some(aether) = &mut self.aether {
            aether.phoenix_submerge = if wears && in_lava { (aether.phoenix_submerge + SUBMERGE_STEP).min(1.0) } else { 0.0 };
        }
    }

    /// `PhoenixArmor.damageArmor`: water slowly turns it to obsidian.
    fn cool_phoenix_armor(&mut self, arena: &mut Arena) {
        let worn = PHOENIX.iter().any(|(slot, piece)| self.inventory.item_by_slot(*slot).is_some_and(|stack| is(stack, &format!("aether:phoenix_{piece}"))));
        let cools = (worn || self.aether_wears("aether:phoenix_gloves")) && self.in_water_or_rain(arena.shared);
        let sizzles = cools && arena.shared.world.levels[self.level].game_time() % OBSIDIAN_INTERVAL == 0;
        let Some(aether) = &mut self.aether else {
            return;
        };
        if !cools {
            aether.obsidian_time = 0;
        } else if sizzles {
            aether.obsidian_time += 1;
        }
        let turns = aether.obsidian_time >= OBSIDIAN_TIME;
        if sizzles {
            self.level_event_from(FIZZ_EVENT, arena);
        }
        if turns {
            self.turn_to_obsidian(arena);
        }
    }

    fn level_event_from(&mut self, event: i32, arena: &Arena) {
        let pos = self.movement.body.block_position();
        let packet = play::level_event(event, play::pack_position(pos), 0, false);
        send(arena.commands, packet.clone());
        self.signal(Signal::Nearby { position: pos.map(f64::from), range: 64.0, packet });
    }

    fn turn_to_obsidian(&mut self, arena: &mut Arena) {
        for (slot, piece) in PHOENIX {
            let Some(stack) = self.inventory.item_by_slot(slot).filter(|stack| is(stack, &format!("aether:phoenix_{piece}"))).cloned() else {
                continue;
            };
            let Some(turned) = obsidian(&stack, piece) else {
                continue;
            };
            self.inventory.set_item_by_slot(slot, Some(turned.clone()));
            if let Some(sound) = self.equip_changed_sound(slot, Some(&stack), Some(&turned)) {
                send(arena.commands, sound.packet.clone());
                self.signal(Signal::Announce(Broadcast::Sound(sound)));
            }
            self.trigger_inventory_changed(&turned, arena);
        }
        let Some(aether) = &mut self.aether else {
            return;
        };
        if let Some(slot) = aether.accessories.slot_with("aether:phoenix_gloves")
            && let Some(turned) = aether.accessories.items[slot].as_ref().and_then(|stack| obsidian(stack, "gloves"))
        {
            aether.accessories.items[slot] = Some(turned.clone());
            self.trigger_inventory_changed(&turned, arena);
        }
    }

    fn trigger_inventory_changed(&mut self, changed: &ItemStack, arena: &mut Arena) {
        let stacks = self.inventory.container_stacks();
        let inventory = InventoryContents { stacks: &stacks, size: self.inventory.container_size() };
        self.trigger(arena, |advancements, rewards| advancements.inventory_changed(&inventory, changed, rewards));
    }

    /// `ON_BLOCK_DESTROY`'s listeners: Zanite, on a finger, around the neck and in the hand, then tools that The Aether
    /// thinks less of.
    pub(super) fn aether_mining_speed(&self, state: BlockState, speed: f32) -> f32 {
        let Some(aether) = &self.aether else {
            return speed;
        };
        let worn = |name: &'static str| aether.accessories.items.iter().flatten().filter(move |stack| is(stack, name));
        let mut speed = worn(ZANITE_RING).chain(worn(ZANITE_PENDANT).take(1)).fold(speed, zanite_speed);
        let Some(tool) = self.main_hand() else {
            return speed;
        };
        if tool_of(tool, "zanite") {
            speed = (f64::from(speed) * (2.0 * f64::from(tool.damage_value()) / f64::from(tool.max_damage()) + 0.5)) as f32;
        }
        if crate::game::aether_players::tools_debuffed() && of_the_aether(state) && Tool::of(tool).is_some_and(|rules| rules.correct_for_drops(state)) && !of_the_aethers(tool) {
            speed = calcite_math::pow(f64::from(speed), if speed > 1.0 { -0.5 } else { 1.5 }).max(1.0) as f32;
        }
        speed
    }

    /// `PlayerBlockBreakEvents.AFTER`'s listeners.
    pub(super) fn broke_with_aether_gear(&mut self, state: BlockState, pos: crate::world::blocks::Pos) {
        let Some(aether) = &self.aether else {
            return;
        };
        let holds = |slot: usize, name: &str| aether.accessories.items[slot].as_ref().is_some_and(|stack| is(stack, name));
        let slots = 0..aether.accessories.items.len();
        let worn: Vec<usize> = slots.clone().filter(|&slot| holds(slot, ZANITE_RING)).chain(slots.filter(|&slot| holds(slot, ZANITE_PENDANT)).take(1)).collect();
        if state.block().destroy_time() <= 0.0 {
            return;
        }
        for slot in worn {
            if self.random.next_int_bounded(ZANITE_WEAR_CHANCE) == 0 {
                self.signal(Signal::AetherWear(slot, 1));
            }
        }
        let holystone = self.main_hand().is_some_and(|tool| tool_of(tool, "holystone") && Tool::of(tool).is_some_and(|rules| rules.correct_for_drops(state)));
        if holystone && self.random.next_int_bounded(AMBROSIUM_CHANCE) == 0
            && let Some(item) = entry_id(ITEMS, AMBROSIUM)
        {
            let stack = ItemStack::new(item, 1, calcite_items::Patch::default());
            self.signal(Signal::Drop(ItemDrop { position: pos.map(|axis| f64::from(axis) + 0.5), stack, motion: Motion::Loose }));
        }
    }
}

/// Where a Phoenix set's flame shows, around its wearer.
pub(in crate::game) fn flame_position([x, y, z]: [f64; 3], random: &mut impl RandomSource) -> [f64; 3] {
    [x + random.next_gaussian() / 5.0, y + random.next_gaussian() / 3.0, z + random.next_gaussian() / 5.0]
}

fn obsidian(stack: &ItemStack, piece: &str) -> Option<ItemStack> {
    Some(ItemStack::new(entry_id(ITEMS, &format!("aether:obsidian_{piece}"))?, 1, stack.patch.clone()))
}

fn of_the_aether(state: BlockState) -> bool {
    (state.block().name().starts_with("aether:") || state.is_in_tag(AETHER_BLOCK)) && !state.is_in_tag(VANILLA_BLOCK)
}

fn of_the_aethers(stack: &ItemStack) -> bool {
    calcite_data::registry(ITEMS).and_then(|items| items.name_of(stack.item as usize)).is_some_and(|name| name.starts_with("aether:")) || calcite_data::tagged(ITEMS, AETHER_ITEM, stack.item)
}
