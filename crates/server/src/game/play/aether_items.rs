//! What The Aether's items do when a player uses them, as far as it takes only the player and the blocks.

use calcite_data::attribute_ids::MAX_HEALTH;
use calcite_data::block_recipes::ConversionKind;
use calcite_data::{ItemUseRule, item_interaction};
use calcite_items::{EquipmentSlot, ItemStack};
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
use crate::modded::aether::player::{SLOTS, Synced, equip_sound};
use crate::outbox::Outbox;
use crate::world::blocks::Pos;
use crate::world::interaction::PlaceContext;

const AMBROSIUM_EAT_TICKS: i32 = 16;
const AMBROSIUM_HEALTH: f32 = 1.0;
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

    /// `finishUsingItem` of the items that heal. Whether this was one.
    pub(super) fn finish_aether_item(&mut self, stack: &mut ItemStack, context: &mut UseContext) -> bool {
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
}
