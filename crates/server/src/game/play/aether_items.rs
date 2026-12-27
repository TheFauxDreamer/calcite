//! What The Aether's items do when a player uses them, as far as it takes only the player and the blocks.

use calcite_data::attribute_ids::MAX_HEALTH;
use calcite_data::block_recipes::ConversionKind;
use calcite_data::{ItemUseRule, item_interaction, tagged};
use crate::game::entities::{COLD_PARACHUTE, GOLDEN_PARACHUTE, Opening};
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_nbt::Tag;
use calcite_protocol::play::{self, BlockHit, Sound};
use calcite_random::RandomSource;

use super::advancements::Broadcast;
use super::block_item::Used;
use super::combat::Arena;
use super::item_use::{Held, Swing, UseContext, UseOrigin, UseResult};
use super::menu::Kind;
use super::mining::Tool;
use super::scores::Scores;
use super::sight::Signal;
use super::swing::{MAIN_HAND, OFF_HAND, SwingAnimation};
use super::wear::Wear;
use super::{CREATIVE, PlayListener, vitals};
use crate::game::sounds::{PLAYERS, PlacedSound};
use crate::game::text::Text;
use crate::game::{Shared, send};
use crate::modded::aether::config::config;
use crate::modded::aether::present;
use crate::modded::aether::player::{payload, SLOTS, Synced, equip_sound};
use crate::outbox::Outbox;
use crate::world::blocks::Pos;
use crate::world::interaction::PlaceContext;

const AMBROSIUM_EAT_TICKS: i32 = 16;
const AMBROSIUM_HEALTH: f32 = 1.0;
const ACTIVATION_ITEMS: &str = "aether:aether_portal_activation_items";
const DEPLOYABLE_PARACHUTES: &str = "aether:deployable_parachutes";
const DEPLOY_BELOW: f64 = -1.5;
const INVENTORY_SLOTS: usize = 36;
const SHARD_LIMIT: &str = "aether.life_shard_limit";
const GRAVITITE_SPEED: f32 = 8.0;
const FLOATING_WEAR: i32 = 4;

/// `AmbrosiumShardItem.getUseDuration`.
pub(super) fn ambrosium_duration() -> i32 {
    if config().edible_ambrosium { AMBROSIUM_EAT_TICKS } else { 0 }
}

fn swing_hand(slot: EquipmentSlot) -> i32 {
    if slot == EquipmentSlot::OffHand { OFF_HAND } else { MAIN_HAND }
}

impl PlayListener {
    fn missing_health(&self) -> bool {
        self.entity_data.health() < self.attributes.value(MAX_HEALTH) as f32
    }

    pub(super) fn eat_ambrosium(&mut self, stack: &ItemStack, slot: EquipmentSlot) -> UseResult {
        if !config().edible_ambrosium {
            return UseResult::Pass;
        }
        if !self.missing_health() && self.game_mode != CREATIVE {
            return UseResult::Fail;
        }
        self.start_using_item(slot, stack);
        UseResult::CONSUME
    }

    pub(super) fn eat_gummy_swet(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, context: &mut UseContext) -> UseResult {
        if !config().healing_gummy_swets {
            return self.item_use(stack, slot, context);
        }
        if !self.missing_health() || self.game_mode == CREATIVE {
            return UseResult::Fail;
        }
        self.start_using_item(slot, stack);
        UseResult::CONSUME
    }

    /// `finishUsingItem` of the items that heal, and of the dart shooters. Whether this was one.
    pub(super) fn finish_aether_item(&mut self, stack: &mut ItemStack, context: &mut UseContext) -> bool {
        if item_interaction(stack.item).use_rule == ItemUseRule::AetherDartShooter {
            self.shoot_dart(stack, context);
            return true;
        }
        let most = self.attributes.value(MAX_HEALTH) as f32;
        let health = match item_interaction(stack.item).use_rule {
            ItemUseRule::AetherAmbrosium if config().edible_ambrosium => AMBROSIUM_HEALTH,
            ItemUseRule::AetherGummySwet if config().healing_gummy_swets => most,
            _ => return false,
        };
        vitals::heal(&mut self.entity_data, health, most);
        self.consume_aether_item(stack, context);
        true
    }

    /// `ConsumableItem.consume`.
    fn consume_aether_item(&mut self, stack: &mut ItemStack, context: &mut UseContext) {
        let item = stack.item;
        stack.consume(1, self.has_infinite_materials());
        let (advancements, mut rewards) = self.rewards(context.commands, context.shared, context.scores.board, context.announcements);
        advancements.consume_item(stack, &mut rewards);
        self.award_item_used(item, context.commands, context.scores);
    }

    pub(super) fn use_life_shard(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, context: &mut UseContext) -> UseResult {
        let Some(shards) = self.aether().map(|aether| aether.life_shards).filter(|_| self.game_mode != CREATIVE) else {
            return UseResult::Pass;
        };
        let limit = config().maximum_life_shards;
        if shards >= limit {
            send(context.commands, play::system_chat(&Text::translatable(SHARD_LIMIT, vec![Tag::Int(limit)]).into_tag(), true));
            return UseResult::Pass;
        }
        self.swing_to(context.commands, swing_hand(slot), SwingAnimation::DEFAULT, false);
        self.consume_aether_item(stack, context);
        let arena = Arena { commands: context.commands, shared: context.shared, scores: context.scores };
        self.set_aether_synced("setLifeShardCount", Synced::Int(shards + 1), &arena);
        UseResult::CONSUME
    }

    pub(super) fn open_lore_book(&mut self, origin: &mut UseOrigin) -> UseResult {
        self.open_aether_menu(Kind::LoreBook, origin.commands, origin.shared, origin.scores, origin.followups);
        UseResult::Success { swing: Swing::Predicted, held: Held::Same }
    }

    /// `AccessoryItem.use`: puts the accessory on, in an empty slot if there is one.
    pub(super) fn put_on_accessory(&mut self, stack: &mut ItemStack, origin: &mut UseOrigin) -> UseResult {
        if self.entity_data.shift_key_down() {
            return UseResult::Pass;
        }
        let fits: Vec<usize> = (0..SLOTS).filter(|&slot| self.may_wear(slot, stack)).collect();
        let Some(aether) = self.aether_mut() else {
            return UseResult::Pass;
        };
        let items = &mut aether.accessories.items;
        let Some(slot) = fits.iter().copied().find(|&slot| items[slot].is_none()).or(fits.first().copied()) else {
            return UseResult::Pass;
        };
        let equipped = stack.split(1);
        let swapped = items[slot].replace(equipped.clone());
        if let Some(event) = equip_sound(&equipped) {
            let seed = origin.shared.world.levels[self.level].sound_seeds.borrow_mut().next_long();
            let sound = Sound { source: PLAYERS, position: self.position(), volume: 1.0, pitch: 1.0, seed };
            let packet = play::sound(event as i32, &sound);
            self.signal(Signal::Announce(Broadcast::Sound(PlacedSound { range: None, level: self.level, position: sound.position, volume: 1.0, packet })));
        }
        let held = match swapped {
            Some(swapped) if stack.is_empty() => Held::To(swapped),
            Some(mut swapped) => {
                self.add_item(&mut swapped);
                Held::Same
            }
            None => Held::Same,
        };
        UseResult::Success { swing: Swing::Predicted, held }
    }

    /// `ItemUseConversion.convertBlock`.
    pub(super) fn convert_block(&mut self, kind: ConversionKind, stack: &mut ItemStack, pos: Pos, commands: &Outbox, shared: &mut Shared) -> Used {
        let level = &mut shared.world.levels[self.level];
        if !level.convert_with_item(kind, pos) {
            return Used::Pass;
        }
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        stack.consume(1, self.has_infinite_materials());
        Used::Success { to_self: false }
    }

    /// `GravititeTool.floatBlock`.
    pub(super) fn float_block(&mut self, stack: &mut ItemStack, pos: Pos, slot: EquipmentSlot, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) -> bool {
        if self.entity_data.shift_key_down() {
            return false;
        }
        let level = &mut shared.world.levels[self.level];
        let state = level.block(pos);
        if !Tool::of(stack).is_some_and(|tool| tool.mining_speed(state) == GRAVITITE_SPEED || tool.correct_for_drops(state)) || !level.float_off(pos) {
            return false;
        }
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        self.hurt_and_break(stack, FLOATING_WEAR, slot, &mut Wear { shared, commands, scores });
        true
    }

    /// `AetherPortalItem.useOn`.
    pub(super) fn build_portal_frame(&mut self, stack: &mut ItemStack, hit: BlockHit, slot: EquipmentSlot, commands: &Outbox, shared: &mut Shared) -> Used {
        let level = &mut shared.world.levels[self.level];
        let Ok(context) = PlaceContext::new(level, hit, stack, self.looking(), self.entity_data.shift_key_down()) else {
            return Used::Fail;
        };
        if !level.build_aether_portal(&context) {
            return Used::Fail;
        }
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        self.swing_to(commands, swing_hand(slot), SwingAnimation::DEFAULT, false);
        stack.consume(1, self.has_infinite_materials());
        Used::Consume
    }

    /// `DimensionHooks.createPortal`: an item that opens portals to the Aether, used inside a frame.
    pub(super) fn light_aether_portal(&mut self, hit: BlockHit, slot: EquipmentSlot, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) -> bool {
        if !present() {
            return false;
        }
        let Some(mut stack) = self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty() && tagged("minecraft:item", ACTIVATION_ITEMS, stack.item)).cloned() else {
            return false;
        };
        let level = &mut shared.world.levels[self.level];
        if !level.light_aether_portal(hit.direction.relative(hit.pos)) {
            return false;
        }
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        let mut body = self.entity_id.to_be_bytes().to_vec();
        body.push(u8::from(slot == EquipmentSlot::MainHand));
        let packet = payload("aether:interact_with_portal", &body);
        send(commands, packet.clone());
        self.signal(Signal::ToOthers(vec![packet]));
        self.apply_effects(commands, effects);
        if self.game_mode == CREATIVE {
            return true;
        }
        let remainder = calcite_data::crafting_remainder(stack.item).map(|(item, count)| ItemStack::new(item, count, Patch::default()));
        if stack.count > 1 {
            stack.count -= 1;
            self.inventory.set_item_by_slot(slot, Some(stack));
            if let Some(mut remainder) = remainder {
                self.add_item(&mut remainder);
            }
        } else if stack.is_damageable() {
            self.hurt_and_break(&mut stack, 1, slot, &mut Wear { shared, commands, scores });
            self.inventory.set_item_by_slot(slot, Some(stack));
        } else {
            self.inventory.set_item_by_slot(slot, remainder);
        }
        true
    }

    /// `ParachuteItem.use`: opened in the air, over another parachute if the player hangs from one.
    pub(super) fn use_parachute(&mut self, stack: &mut ItemStack, slot: EquipmentSlot, origin: &mut UseOrigin) -> UseResult {
        let falls = !self.movement.body.on_ground && !self.movement.wetness.contact.is_in_any() && !self.entity_data.shift_key_down();
        let other_vehicle = self.vehicle.is_some() && !self.aether().is_some_and(|aether| aether.on_parachute);
        let Some(kind) = parachute(stack).filter(|_| falls && !other_vehicle) else {
            return UseResult::Pass;
        };
        let item = stack.item;
        self.signal(Signal::Parachute(Box::new(Opening { kind, delta: self.movement.body.delta })));
        self.hurt_and_break(stack, 1, slot, &mut Wear { shared: origin.shared, commands: origin.commands, scores: origin.scores });
        self.award_item_used(item, origin.commands, origin.scores);
        UseResult::Success { swing: Swing::Predicted, held: Held::Same }
    }

    /// `AetherPlayerAttachment.activateParachute`: a parachute in the inventory opens by itself in a fast fall.
    pub(super) fn deploy_parachute(&mut self, arena: &mut Arena) {
        let still = self.game_mode == CREATIVE || self.entity_data.shift_key_down() || self.entity_data.fall_flying() || self.vehicle.is_some();
        if still || self.movement.body.delta[1] >= DEPLOY_BELOW {
            return;
        }
        let deployable = (0..INVENTORY_SLOTS).any(|slot| self.inventory.get(slot).is_some_and(|stack| tagged("minecraft:item", DEPLOYABLE_PARACHUTES, stack.item)));
        let found = (0..INVENTORY_SLOTS).filter(|_| deployable).find_map(|slot| {
            let stack = self.inventory.get(slot)?;
            Some((slot, parachute(stack)?, stack.clone()))
        });
        let Some((slot, kind, mut stack)) = found else {
            return;
        };
        self.signal(Signal::Parachute(Box::new(Opening { kind, delta: self.movement.body.delta })));
        self.hurt_and_break(&mut stack, 1, EquipmentSlot::MainHand, &mut Wear { shared: arena.shared, commands: arena.commands, scores: arena.scores });
        self.inventory.set(slot, Some(stack).filter(|stack| !stack.is_empty()));
    }

    pub(in crate::game) fn boarded_parachute(&mut self, on_parachute: bool) {
        if let Some(aether) = self.aether_mut() {
            aether.on_parachute = on_parachute;
        }
    }
}

fn parachute(stack: &ItemStack) -> Option<&'static str> {
    if stack.is_empty() || item_interaction(stack.item).use_rule != ItemUseRule::AetherParachute {
        return None;
    }
    let name = calcite_data::registry("minecraft:item").and_then(|items| items.name_of(stack.item as usize))?;
    [COLD_PARACHUTE, GOLDEN_PARACHUTE].into_iter().find(|kind| *kind == name)
}
