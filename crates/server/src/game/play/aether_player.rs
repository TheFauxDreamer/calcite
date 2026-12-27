//! The Aether's half of a player: `AetherPlayerAttachment.onUpdate`, the accessories' tick, and what each accessory does
//! to its wearer. The data is in `modded/aether/player.rs`.

use calcite_data::attribute_ids::{ATTACK_DAMAGE, GRAVITY, MAX_HEALTH, STEP_HEIGHT};
use calcite_data::entry_id;
use calcite_items::ItemStack;
use calcite_nbt::Compound;
use calcite_protocol::PacketWriter;

use super::{CREATIVE, PlayListener, SPECTATOR};
use super::combat::Arena;
use super::sight::Signal;
use super::vitals;
use crate::game::send;
use crate::modded::aether::config::config;
use crate::modded::aether::player::{ATTACHMENTS, AetherPlayer, DART_KEYS, ENCHANTED, GLOVES, GOLDEN, POISON, SLOTS, Synced, payload, punch_damage, slot_accepts, sync_packet};

const LIFE_SHARD_HEALTH: &str = "aether:life_shard_max_health";
pub(in crate::game) const PUNCH_DAMAGE: &str = "aether:base_punch_damage";
pub(in crate::game) const CAPE_STEP_HEIGHT: &str = "aether:agility_cape_step_height";
pub(in crate::game) const CAPE_STEP: f64 = 0.5;
pub(in crate::game) const ADD_VALUE: u8 = 0;
const INVISIBILITY_CHANNEL: &str = "aether:set_invisibility_status";
pub(in crate::game) const BUBBLE_AIR: i32 = 30;
pub(in crate::game) const REGENERATION_INTERVAL: i32 = 50;
pub(in crate::game) const SLOW_FALL_FROM: f64 = -0.06;
pub(in crate::game) const SLOW_FALL: f64 = 0.6;
pub(in crate::game) const LEAST_GRAVITY: f64 = 0.0075;
pub(in crate::game) const FALL_FORGOTTEN_ABOVE: f64 = -0.5;
const AERBUNNY_LIFTS_ABOVE: f64 = 0.02;
const AERBUNNY_LIFT: f64 = 0.05;
const DART_TICKS: i32 = 20;
const DART_LIMIT: i32 = 30;

impl PlayListener {
    /// The Aether's data for a player, taken out of what was saved with them.
    pub(super) fn load_aether(kept: &mut Compound) -> Option<Box<AetherPlayer>> {
        let attachments = kept.remove(ATTACHMENTS);
        crate::modded::aether::present().then(|| Box::new(AetherPlayer::load(attachments)))
    }

    /// The player's kept tags with the Aether's attachments among them, to save.
    pub(super) fn kept_with_aether(&self) -> std::borrow::Cow<'_, Compound> {
        let kept = self.carried.kept();
        let Some(aether) = &self.aether else {
            return std::borrow::Cow::Borrowed(kept);
        };
        let mut kept = kept.clone();
        kept.insert(ATTACHMENTS.to_owned(), aether.save());
        std::borrow::Cow::Owned(kept)
    }

    pub(in crate::game) fn aether(&self) -> Option<&AetherPlayer> {
        self.aether.as_deref()
    }

    /// `EquipmentUtil.hasSwetPacifyingAccessory`.
    pub(in crate::game) fn pacifies_swets(&self) -> bool {
        self.aether().is_some_and(|aether| aether.accessories.wears_tagged("aether:pacifies_swets"))
    }

    pub(in crate::game) fn aether_mut(&mut self) -> Option<&mut AetherPlayer> {
        self.aether.as_deref_mut()
    }

    pub(in crate::game) fn aether_wears(&self, item: &str) -> bool {
        self.aether.as_ref().is_some_and(|aether| aether.accessories.wears(item))
    }

    /// A packet for every player in the game.
    fn to_everyone(&mut self, packet: Vec<u8>, arena: &Arena) {
        send(arena.commands, packet.clone());
        self.signal(Signal::ToOthers(vec![packet]));
    }

    /// `INBTSynchable.setSynched` to the clients.
    pub(in crate::game) fn set_aether_synced(&mut self, key: &str, value: Synced, arena: &Arena) {
        if let Some(aether) = &mut self.aether {
            aether.set(key, value);
        }
        self.to_everyone(sync_packet(self.entity_id, key, value), arena);
    }

    /// `INBTSynchable.forceSync`.
    pub(in crate::game) fn force_aether_sync(&mut self, arena: &Arena) {
        let Some(aether) = &self.aether else {
            return;
        };
        for (key, value) in aether.synced() {
            self.to_everyone(sync_packet(self.entity_id, key, value), arena);
        }
    }

    /// `AetherPlayerAttachment.onUpdate`, after the player ticked as an entity.
    pub(in crate::game) fn tick_aether(&mut self, others: usize, arena: &mut Arena) {
        self.tick_aether_armor(arena);
        self.forgive_aether_fall();
        let Some(aether) = &mut self.aether else {
            return;
        };
        if std::mem::take(&mut aether.sync_after_join) {
            self.force_aether_sync(arena);
        }
        if self.aether.as_ref().is_some_and(|aether| aether.sync_between_clients) {
            for _ in 0..others {
                self.force_aether_sync(arena);
            }
            if let Some(aether) = &mut self.aether {
                aether.sync_between_clients = false;
            }
        }
        self.deploy_parachute(arena);
        self.drop_darts(arena);
        self.end_remedy();
        self.cool_invisibility(arena);
        if self.aether.as_mut().is_some_and(|aether| std::mem::take(&mut aether.vampire_healing)) {
            self.heal_by(1.0);
        }
        self.restore_saved_health();
        self.apply_life_shards();
    }

    fn heal_by(&mut self, amount: f32) {
        let most = self.max_health();
        vitals::heal(&mut self.entity_data, amount, most);
    }

    /// `stickDart`: a dart that hurt a player stays in them for a while.
    pub(super) fn dart_sticks(&mut self, kind: usize) {
        if self.aether.is_none() {
            return;
        }
        let dart = match calcite_data::registry("minecraft:entity_type").and_then(|kinds| kinds.name_of(kind)) {
            Some("aether:golden_dart") => GOLDEN,
            Some("aether:poison_dart" | "aether:poison_needle") => POISON,
            Some("aether:enchanted_dart") => ENCHANTED,
            _ => return,
        };
        self.signal(Signal::AetherDart(dart));
    }

    pub(in crate::game) fn stick_dart(&mut self, dart: usize, arena: &Arena) {
        let Some(aether) = &self.aether else {
            return;
        };
        let count = aether.darts[dart] + 1;
        self.set_aether_synced(DART_KEYS[dart], Synced::Int(count), arena);
    }

    /// `handleRemoveDarts`: the darts stuck in a player fall out one at a time, sooner the more there are.
    fn drop_darts(&mut self, arena: &Arena) {
        for (kind, key) in DART_KEYS.into_iter().enumerate() {
            let Some(aether) = self.aether.as_mut().filter(|aether| aether.darts[kind] > 0) else {
                continue;
            };
            let count = aether.darts[kind];
            let time = &mut aether.dart_times[kind];
            if *time <= 0 {
                *time = DART_TICKS * (DART_LIMIT - count);
            }
            *time -= 1;
            if *time <= 0 {
                self.set_aether_synced(key, Synced::Int(count - 1), arena);
            }
        }
    }

    fn end_remedy(&mut self) {
        let remedied = entry_id("minecraft:mob_effect", "aether:remedy").is_some_and(|effect| self.effects.has(effect as usize));
        if let Some(aether) = self.aether.as_mut().filter(|aether| aether.remedy_start_duration > 0 && !remedied) {
            aether.remedy_start_duration = 0;
        }
    }

    fn cool_invisibility(&mut self, arena: &Arena) {
        let Some(aether) = &mut self.aether else {
            return;
        };
        if !aether.attacked_with_invisibility {
            aether.invisibility_cooldown = config().invisibility_visibility_time;
            return;
        }
        aether.invisibility_cooldown -= 1;
        if aether.invisibility_cooldown <= 0 {
            self.set_aether_synced("setAttackedWithInvisibility", Synced::Bool(false), arena);
        }
    }

    /// `handleSavedHealth`: the health above twenty a player logged out with, once the life shards count again.
    fn restore_saved_health(&mut self) {
        let Some(saved) = self.aether.as_ref().map(|aether| aether.saved_health).filter(|saved| *saved > 0.0) else {
            return;
        };
        if self.attributes.modifier(MAX_HEALTH, LIFE_SHARD_HEALTH).is_some() {
            self.entity_data.set_health(saved.min(self.max_health()));
            if let Some(aether) = &mut self.aether {
                aether.saved_health = 0.0;
            }
        }
    }

    /// `handleLifeShardModifier`: a heart for each life shard.
    fn apply_life_shards(&mut self) {
        let Some(health) = self.aether.as_ref().map(|aether| f64::from(aether.life_shards as f32 * 2.0)) else {
            return;
        };
        if self.attributes.modifier(MAX_HEALTH, LIFE_SHARD_HEALTH) != Some(health) {
            self.attributes.add_or_update_transient_modifier(MAX_HEALTH, LIFE_SHARD_HEALTH, health, ADD_VALUE);
        }
    }

    /// `/aether player life_shards set` for this player. The health for the new count comes with the next tick.
    pub(in crate::game) fn reset_life_shards(&mut self, count: i32, arena: &Arena) {
        self.set_aether_synced("setLifeShardCount", Synced::Int(count), arena);
        self.attributes.remove_modifier(MAX_HEALTH, LIFE_SHARD_HEALTH);
        self.set_health(self.max_health());
    }

    /// `AetherPlayerAttachment.onLogout`.
    pub(in crate::game) fn aether_logged_out(&mut self) {
        let health = self.entity_data.health();
        let shards = self.attributes.modifier(MAX_HEALTH, LIFE_SHARD_HEALTH).is_some();
        if let Some(aether) = self.aether.as_mut().filter(|_| shards) {
            aether.saved_health = health;
        }
    }

    /// `AetherPlayerAttachment.handleRespawn`, as the new player takes over the old one's attachments.
    pub(super) fn aether_respawned(&mut self, died: bool) {
        if let Some(aether) = &mut self.aether {
            if died {
                aether.remedy_start_duration = 0;
            }
            aether.sync_after_join = true;
        }
    }

    /// `AccessoryInventory.tick`: swaps the modifiers of the slots that changed and tells everyone who sees the player,
    /// then lets each accessory act.
    pub(super) fn tick_accessories(&mut self, arena: &mut Arena) {
        let Some(aether) = &self.aether else {
            return;
        };
        let worn = &aether.accessories;
        let changed: Vec<usize> = (0..SLOTS).filter(|&slot| worn.items[slot] != worn.last[slot]).collect();
        if !changed.is_empty() {
            for &slot in &changed {
                self.accessory_changed(slot, arena);
            }
            if let Some(aether) = &self.aether {
                let packet = aether.accessories.packet(self.entity_id, changed.into_iter());
                self.signal(Signal::ToTrackers(packet.clone()));
                send(arena.commands, packet);
            }
        }
        for slot in 0..SLOTS {
            let item = self.aether.as_ref().and_then(|aether| aether.accessories.items[slot].as_ref()).map(|stack| stack.item);
            if let Some(name) = item.and_then(accessory_name) {
                self.tick_accessory(slot, name, arena);
            }
        }
    }

    fn accessory_changed(&mut self, slot: usize, arena: &mut Arena) {
        let Some(aether) = &mut self.aether else {
            return;
        };
        let now = aether.accessories.items[slot].clone();
        let before = std::mem::replace(&mut aether.accessories.last[slot], now.clone());
        let swapped = before.as_ref().map(|stack| stack.item) != now.as_ref().map(|stack| stack.item);
        if slot == GLOVES {
            self.attributes.remove_modifier(ATTACK_DAMAGE, PUNCH_DAMAGE);
        }
        if let Some(name) = before.filter(|_| swapped).and_then(|stack| accessory_name(stack.item)) {
            self.accessory_taken_off(name, arena);
        }
        if let Some(damage) = now.as_ref().filter(|_| slot == GLOVES).and_then(punch_damage) {
            self.attributes.add_or_update_transient_modifier(ATTACK_DAMAGE, PUNCH_DAMAGE, damage, ADD_VALUE);
        }
    }

    fn accessory_taken_off(&mut self, name: &str, arena: &mut Arena) {
        match name {
            "agility_cape" => {
                self.attributes.remove_modifier(STEP_HEIGHT, CAPE_STEP_HEIGHT);
            }
            "invisibility_cloak" => {
                self.set_aether_synced("setWearingInvisibilityCloak", Synced::Bool(false), arena);
                self.entity_data.set_invisible(false);
                self.entity_data.mark_effects_dirty();
            }
            _ => {}
        }
    }

    fn tick_accessory(&mut self, slot: usize, name: &str, arena: &mut Arena) {
        match name {
            "agility_cape" => self.tick_agility_cape(),
            "invisibility_cloak" => self.tick_invisibility_cloak(arena),
            "valkyrie_cape" | "golden_feather" => self.fall_slowly(),
            "iron_bubble" if self.movement.wetness.under_water() => self.entity_data.set_air(BUBBLE_AIR),
            "regeneration_stone" if self.timers.age as i32 % REGENERATION_INTERVAL == 0 && self.entity_data.health() < self.max_health() => self.heal_by(1.0),
            "ice_ring" | "ice_pendant" => self.freeze_nearby(slot),
            _ => {}
        }
    }

    fn tick_agility_cape(&mut self) {
        if self.entity_data.shift_key_down() {
            self.attributes.remove_modifier(STEP_HEIGHT, CAPE_STEP_HEIGHT);
        } else if self.attributes.modifier(STEP_HEIGHT, CAPE_STEP_HEIGHT).is_none() {
            self.attributes.add_or_update_transient_modifier(STEP_HEIGHT, CAPE_STEP_HEIGHT, CAPE_STEP, ADD_VALUE);
        }
    }

    /// `InvisibilityCloakItem.tick`.
    fn tick_invisibility_cloak(&mut self, arena: &mut Arena) {
        let Some(aether) = &self.aether else {
            return;
        };
        let (enabled, attacked, wearing) = (aether.invisibility_enabled, aether.attacked_with_invisibility, aether.wearing_cloak);
        let now = match (enabled, config().balance_invisibility_cloak) {
            (false, _) => Some(false),
            (true, false) => Some(true),
            (true, true) if !attacked && !wearing => Some(true),
            (true, true) if attacked && wearing => Some(false),
            _ => None,
        };
        if let Some(now) = now {
            self.set_aether_synced("setWearingInvisibilityCloak", Synced::Bool(now), arena);
        }
        let wearing = self.aether.as_ref().is_some_and(|aether| aether.wearing_cloak);
        if self.entity_data.invisible() != wearing {
            self.entity_data.set_invisible(wearing);
            let mut packet = PacketWriter::new(calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD);
            packet.utf(INVISIBILITY_CHANNEL, 32767).expect("channel names are short");
            let packet = packet.i32(self.entity_id).bool(wearing).finish();
            self.to_everyone(packet, arena);
        }
    }

    /// `SlowFallAccessory.handleSlowFall`.
    fn fall_slowly(&mut self) {
        let in_fluid = self.movement.wetness.contact.is_in_any();
        let still = self.entity_data.fall_flying() || in_fluid || self.entity_data.shift_key_down();
        let gravity = self.gravity();
        let body = &mut self.movement.body;
        if body.delta[1] <= SLOW_FALL_FROM && !body.on_ground && !still && gravity > LEAST_GRAVITY {
            body.delta[1] *= SLOW_FALL;
        }
        if body.delta[1] > FALL_FORGOTTEN_ABOVE && body.fall_distance > 1.0 {
            body.fall_distance = 1.0;
        }
        self.movement.reset_flying_ticks();
    }

    /// `FreezingAccessory.freezeTick`: what is around the player freezes, and the accessory wears a third as much. The
    /// game does it once the player's turn is over.
    fn freeze_nearby(&mut self, slot: usize) {
        if !self.movement.wetness.contact.is_in_any() && !self.abilities.flying() && self.game_mode != SPECTATOR {
            let block = self.movement.body.position.map(|axis| axis.floor() as i32);
            self.signal(Signal::AetherFreezing { slot, block });
        }
    }

    /// `ItemStack.hurtAndBreak` on a worn accessory. Whether it broke.
    pub(in crate::game) fn wear_accessory(&mut self, slot: usize, amount: i32, arena: &mut Arena) -> bool {
        let Some(mut stack) = self.aether.as_ref().and_then(|aether| aether.accessories.items[slot].clone()) else {
            return false;
        };
        let broke = self.wear_stack(&mut stack, amount, arena).is_some();
        if let Some(aether) = &mut self.aether {
            aether.accessories.items[slot] = Some(stack).filter(|stack| !stack.is_empty());
        }
        broke
    }

    /// One of a stack into the first empty accessory slot that takes it, for a dispenser.
    pub(in crate::game) fn equip_accessory(&mut self, stack: &mut ItemStack) -> Option<ItemStack> {
        let worn = &self.aether()?.accessories;
        let slot = (0..SLOTS).find(|&slot| worn.items[slot].is_none() && slot_accepts(slot, stack))?;
        let equipped = stack.split(1);
        self.aether_mut()?.accessories.items[slot] = Some(equipped.clone());
        Some(equipped)
    }

    /// Whether the player may put a stack into an accessory slot.
    pub(in crate::game) fn may_wear(&self, slot: usize, stack: &ItemStack) -> bool {
        self.aether.is_some() && slot_accepts(slot, stack)
    }

    /// `AccessoryInventory.dropOnDeath`: the worn items, off the player.
    pub(super) fn take_accessories(&mut self) -> Vec<ItemStack> {
        let Some(aether) = &mut self.aether else {
            return Vec::new();
        };
        aether.accessories.items.iter_mut().filter_map(Option::take).collect()
    }

    pub(in crate::game) fn is_creative_or_spectator(&self) -> bool {
        self.game_mode == CREATIVE || self.game_mode == SPECTATOR
    }
}

/// An Aether item's name without its namespace.
pub(in crate::game) fn accessory_name(item: u32) -> Option<&'static str> {
    calcite_data::registry("minecraft:item")?.name_of(item as usize)?.strip_prefix("aether:")
}

/// `ClientGrabItemPacket`: the stack the client takes over into the menu it just opened.
pub(in crate::game) fn grab_packet(stack: &ItemStack) -> Vec<u8> {
    let mut data = Vec::new();
    ItemStack::write_optional(Some(stack), &mut data);
    payload("aether:grab_from_accessories_inventory", &data)
}

impl PlayListener {
    /// `getAttribute(GRAVITY)`, which makes the attribute one of the player's own.
    pub(in crate::game) fn gravity(&mut self) -> f64 {
        self.attributes.ensure(GRAVITY);
        self.attributes.value(GRAVITY)
    }

    pub(in crate::game) fn own_motion(&self) -> [f64; 3] {
        self.movement.body.delta
    }

    pub(in crate::game) fn is_crouched(&self) -> bool {
        self.entity_data.pose() == super::Pose::Crouching
    }

    pub(in crate::game) fn eyes_in_water(&self) -> bool {
        self.movement.wetness.contact.eyes_in(calcite_data::FluidType::is_water)
    }

    /// What an aerbunny does for the player it rides (`Aerbunny.handlePlayerInput`). Whether the player glides, which
    /// it doesn't stay for.
    pub(in crate::game) fn lifted_by_aerbunny(&mut self) -> bool {
        let gliding = self.entity_data.fall_flying();
        if !self.movement.body.on_ground && !gliding {
            self.attributes.ensure(GRAVITY);
        }
        let floats = !self.abilities.flying() && !self.movement.wetness.contact.is_in_any() && self.attributes.value(GRAVITY) > AERBUNNY_LIFTS_ABOVE;
        let body = &mut self.movement.body;
        body.reset_fall();
        if !body.on_ground && !gliding && floats {
            body.delta[1] += AERBUNNY_LIFT;
        }
        self.movement.reset_flying_ticks();
        gliding
    }

    /// `DimensionHooks.travelling`: nobody is kicked for flying while someone falls out of the Aether.
    fn forgive_aether_fall(&mut self) {
        if crate::modded::aether::present() && crate::modded::aether::time::fall_ticks_left(self.movement.body.vertical_collision_below) {
            self.forgive_floating();
        }
    }
}
