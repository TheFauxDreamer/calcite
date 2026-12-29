use crate::world::modded::betterend::shears_like_vanilla;
use crate::outbox::Outbox;
use crate::world::block_entities::ReleaseStatus;
use calcite_data::game_rule_ids::BLOCK_DROPS;
use calcite_data::{BetterEndBlock, BlockState, DestroyRule, PlayerDestroyRule, WillDestroyRule, registry, tagged};
use calcite_items::{EquipmentSlot, ItemStack, Patch, Value, item_tag};


use super::PlayListener;
use super::mining::Tool;
use super::scores::Scores;
use super::sight::Signal;
use super::wear::Wear;
use crate::game::Shared;
use crate::world::block_entities::{BlockEntity, EntityLoot};
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::drops::LootBreaker;
use crate::world::interaction::{Breaker, has_tag, will_destroy};

const ITEMS: &str = "minecraft:item";
const MINED: &str = "minecraft:mined";
const SHEARS: &str = "minecraft:shears";
const DEBUG_STICK: &str = "minecraft:debug_stick";
/// `CloudStaffItem.canDestroyBlock`: a creative player breaks nothing with it.
const CLOUD_STAFF: &str = "aether:cloud_staff";
const FIRE: &str = "minecraft:fire";
const GUARDED_BY_PIGLINS: &str = "minecraft:guarded_by_piglins";
const MINING_EXHAUSTION: f32 = 0.005;
const ENCHANTMENTS: &str = "minecraft:enchantments";
const HAMMERS: &str = "wunder:tools/hammers";
const RESONANCE: &str = "betterend:resonance";
const SILK_TOUCH: &str = "minecraft:silk_touch";
const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";
const BREAKS_DECORATED_POTS: &str = "minecraft:breaks_decorated_pots";
const PREVENTS_SHATTERING: &str = "minecraft:prevents_decorated_pot_shattering";
const PREVENTS_BEE_SPAWNS: &str = "minecraft:prevents_bee_spawns_when_mining";
const PREVENTS_ICE_MELTING: &str = "minecraft:prevents_ice_melting";

pub fn item_name(item: u32) -> &'static str {
    registry(ITEMS)
        .and_then(|items| items.name_of(item as usize))
        .unwrap_or_else(|| panic!("item {item} is registered"))
}

/// What a hammer with Resonance still has to break.
pub struct Resonance {
    pub others: Vec<Pos>,
    pub tool: ItemStack,
    pub adjusted: BlockState,
}

pub struct BlockDrop {
    pub state: BlockState,
    pub pos: Pos,
    pub tool: Option<ItemStack>,
    pub block_entity: Option<EntityLoot>,
    pub breaker: calcite_loot::EntityParams,
}

fn shatters_pots(tool: &ItemStack) -> bool {
    let breaks = item_tag(BREAKS_DECORATED_POTS).is_some_and(|items| items.contains(&tool.item));
    breaks && !has_enchantment_tagged(tool, PREVENTS_SHATTERING)
}

/// Whether a tool has Silk Touch, which picks a berry bush of The Aether's up whole.
fn silk_touches(tool: &ItemStack) -> bool {
    calcite_data::entry_id(ENCHANTMENT_REGISTRY, SILK_TOUCH).is_some_and(|silk| tool.enchantment_level(silk) > 0)
}

pub(in crate::game) fn has_enchantment_tagged(tool: &ItemStack, tag: &str) -> bool {
    let Some(Value::Map(enchantments)) = tool.component(ENCHANTMENTS) else {
        return false;
    };
    enchantments
        .iter()
        .any(|(enchantment, _)| matches!(enchantment, Value::Reference(id) if tagged(ENCHANTMENT_REGISTRY, tag, *id)))
}

impl PlayListener {
    pub(super) fn destroy_block(
        &mut self,
        pos: Pos,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> bool {
        let instabuild = self.abilities.instabuild();
        let state = shared.world.levels[self.level].block(pos);
        if let Some(stack) = self.main_hand().cloned() {
            if item_name(stack.item) == DEBUG_STICK {
                let mut stick = stack;
                self.debug_stick(&mut stick, pos, false, commands, shared);
                self.inventory.set_item_by_slot(EquipmentSlot::MainHand, Some(stick));
                return false;
            }
            if (Tool::of(&stack).is_some_and(|tool| !tool.breaks_in_creative) || item_name(stack.item) == CLOUD_STAFF) && instabuild {
                return false;
            }
        }
        if let Some(broken) = self.start_resonance((pos, state), commands, shared, scores) {
            return broken;
        }
        if state.block().is_game_master() && !self.can_use_game_master_blocks(shared) {
            shared.world.levels[self.level].block_updated(pos);
            return false;
        }
        if self.block_action_restricted(&shared.world.levels[self.level], pos) {
            return false;
        }
        self.break_block((pos, state), None, commands, shared, scores).is_some()
    }

    /// Breaks a block the player may break, and gives the state that `playerWillDestroy` made of it. With `resonating`,
    /// a copy of a tool that is worn later on for all it broke, the block drops what that copy gets out of it.
    fn break_block(
        &mut self,
        (pos, state): (Pos, BlockState),
        resonating: Option<&ItemStack>,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Option<BlockState> {
        let instabuild = self.abilities.instabuild();
        if !instabuild && state.block().will_destroy_rule() == WillDestroyRule::ShulkerBox {
            let mut announcements = Vec::new();
            self.unpack_with_trigger(pos, commands, shared, &*scores.board, &mut announcements);
            for broadcast in announcements {
                self.signal(Signal::Announce(broadcast));
            }
        }
        let breaker = Breaker {
            source: Some(self.vibration_source()),
            prevents_drops: instabuild,
            correct_tool: self.has_correct_tool_for_drops(state),
            shatters_pots: self.main_hand().is_some_and(shatters_pots),
            keeps_bees: self.main_hand().is_some_and(|tool| has_enchantment_tagged(tool, PREVENTS_BEE_SPAWNS)),
            block_drops: shared.world.rules.boolean(BLOCK_DROPS),
            shears: self.main_hand().is_some_and(shears_like_vanilla),
        };
        if !instabuild && state.block().will_destroy_rule() == WillDestroyRule::DoublePlant {
            self.drop_before_removal(state, pos, shared);
        }
        let level = &mut shared.world.levels[self.level];
        let mut effects = Vec::new();
        let Ok(adjusted) = will_destroy(level, pos, state, &breaker, &mut effects) else {
            return None;
        };
        if has_tag(state, GUARDED_BY_PIGLINS) {
            self.signal(Signal::AngerPiglins(false));
        }
        let bees = level.beehive_bees(pos);
        let released = (!instabuild && !breaker.keeps_bees).then(|| level.hive_release(pos, state, ReleaseStatus::Emergency, Some(self.uuid()))).flatten();
        let block_entity = level.block_entity(pos).map(BlockEntity::loot);
        let replacement = level.block(pos).fluid_block();
        let changed = level.set_block(pos, replacement, UPDATE_ALL);
        if changed {
            crate::game::mods::block_broken(self.uuid(), self.level, pos, state);
            self.broke_with_aether_gear(state, pos);
        }
        if changed && state.block().destroy_rule() == DestroyRule::MovingPiston {
            level.remove_extended_base(adjusted, pos);
        }
        if changed && state.block().destroy_rule() == DestroyRule::BetterEnd(BetterEndBlock::PedestalBlock) {
            level.pedestal_destroyed(pos);
        }
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        if changed && shared.world.seats.occupied(self.level, pos) {
            self.signal(Signal::SeatBroken(pos));
        }
        if instabuild {
            return Some(adjusted);
        }
        let correct_tool = self.has_correct_tool_for_drops(adjusted);
        let tool = resonating.or_else(|| self.main_hand()).cloned();
        let tool_before = tool.clone();
        if resonating.is_none() {
            self.mine_block(adjusted, &mut Wear { shared, commands, scores });
        }
        if changed && correct_tool {
            self.award_named_stat(MINED, state.block().name(), 1, commands, scores);
            self.food.cause_exhaustion(MINING_EXHAUSTION, self.abilities.invulnerable());
            let rule = state.block().player_destroy_rule();
            let hive = block_entity.is_some() && rule == PlayerDestroyRule::Beehive;
            let leaves_stem = rule == PlayerDestroyRule::AetherBerryBush && tool.as_ref().is_none_or(|tool| !silk_touches(tool));
            let melts = tool.as_ref().is_none_or(|tool| !has_enchantment_tagged(tool, PREVENTS_ICE_MELTING));
            if rule != PlayerDestroyRule::DoublePlant {
                let miner = calcite_loot::EntityParams { this: self.loot_facts(shared), ..calcite_loot::EntityParams::default() };
                self.signal(Signal::DropResources(Box::new(BlockDrop { state: adjusted, pos, tool, block_entity, breaker: miner })));
            }
            match rule {
                PlayerDestroyRule::Ice if melts => {
                    let melted = state.block().melts_into().expect("an ice block melts into a state");
                    self.signal(Signal::MeltBrokenIce(pos, melted));
                }
                PlayerDestroyRule::BetterEnd(BetterEndBlock::EmeraldIceBlock) if melts => self.signal(Signal::MeltBrokenEmeraldIce(pos)),
                PlayerDestroyRule::BetterEnd(BetterEndBlock::UpDownPlantBlock) => self.signal(Signal::TellBlockBelow(pos)),
                PlayerDestroyRule::AetherBerryBush if leaves_stem => self.signal(Signal::BushHarvested(pos, adjusted)),
                PlayerDestroyRule::TurtleEgg | PlayerDestroyRule::CrabEgg => self.signal(Signal::CrackEgg(pos, Some(adjusted))),
                _ => {}
            }
            let bees = bees.map(|bees| bees - released.as_ref().map_or(0, |release| release.releases.len()));
            let releasing = hive && !breaker.keeps_bees && released.is_some();
            if hive && !breaker.keeps_bees {
                if let Some(release) = released {
                    self.signal(Signal::ReleaseHive(Box::new(release)));
                }
                shared.world.levels[self.level].beehive_destroyed(pos, state);
                self.signal(Signal::AngerBees(pos));
            }
            if let Some(bees) = bees {
                let with = tool_before.unwrap_or_else(|| ItemStack::new(0, 0, calcite_items::Patch::default()));
                self.signal(Signal::NestDestroyed(Box::new((state, with, bees as i32, releasing))));
            }
        }
        Some(adjusted)
    }

    /// Better End's `ServerPlayerGameModeMixin`: a hammer with Resonance breaks a cube of blocks at once. None for any
    /// other tool. The blocks beyond the first wait until that one's drops have fallen.
    fn start_resonance(&mut self, (pos, state): (Pos, BlockState), commands: &Outbox, shared: &mut Shared, scores: &mut Scores) -> Option<bool> {
        let tool = self.main_hand().filter(|tool| tagged(ITEMS, HAMMERS, tool.item))?.clone();
        let radius = calcite_data::entry_id(ENCHANTMENT_REGISTRY, RESONANCE).map_or(0, |resonance| tool.enchantment_level(resonance));
        if radius <= 0 || self.shift_key_down() {
            return None;
        }
        if state.is_air() {
            return Some(false);
        }
        if state.block().is_game_master() && !self.can_use_game_master_blocks(shared) {
            shared.world.levels[self.level].block_updated(pos);
            return Some(false);
        }
        if self.block_action_restricted(&shared.world.levels[self.level], pos) {
            return Some(false);
        }
        let Some(adjusted) = self.break_block((pos, state), Some(&tool), commands, shared, scores) else {
            return Some(false);
        };
        let ranges = self.looking().ordered_by_nearest()[0].offset().map(|step| match step {
            1.. => 0..=2 * radius,
            0 => -radius..=radius,
            _ => -2 * radius..=0,
        });
        let [across, up, along] = ranges;
        let mut others = Vec::new();
        for dx in across {
            for dy in up.clone() {
                others.extend(along.clone().filter(|&dz| [dx, dy, dz] != [0; 3]).map(|dz| [pos[0] + dx, pos[1] + dy, pos[2] + dz]));
            }
        }
        self.signal(Signal::Resonate(Box::new(Resonance { others, tool, adjusted })));
        Some(true)
    }

    /// One of the blocks around the first.
    pub(in crate::game) fn resonate(&mut self, pos: Pos, tool: &ItemStack, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        let state = shared.world.levels[self.level].block(pos);
        if state.is_air() || state.block().destroy_time() < 0.0 || self.under_spawn_protection(shared, pos) {
            return;
        }
        if state.block().is_game_master() && !self.can_use_game_master_blocks(shared) || self.block_action_restricted(&shared.world.levels[self.level], pos) {
            return;
        }
        self.break_block((pos, state), Some(tool), commands, shared, scores);
    }

    /// The hammer wears as if it had broken the first block alone.
    pub(in crate::game) fn end_resonance(&mut self, first: BlockState, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        if !self.abilities.instabuild() {
            self.mine_block(first, &mut Wear { shared, commands, scores });
        }
    }

    fn drop_before_removal(&self, state: BlockState, pos: Pos, shared: &mut Shared) {
        let tool = self.main_hand().cloned().unwrap_or_else(|| ItemStack::new(0, 0, Patch::default()));
        let miner = calcite_loot::EntityParams { this: self.loot_facts(shared), ..calcite_loot::EntityParams::default() };
        shared.world.levels[self.level].drop_block_loot(state, pos, &tool, LootBreaker::Known(&miner), None);
    }

    fn mine_block(&mut self, state: BlockState, wear: &mut Wear) {
        let Some(stack) = self.main_hand() else {
            return;
        };
        let Some(tool) = Tool::of(stack) else {
            return;
        };
        let item = stack.item;
        let shears = item_name(item) == SHEARS;
        let wears = if shears { !has_tag(state, FIRE) } else { state.block().destroy_time() != 0.0 };
        if wears && tool.damage_per_block > 0 {
            self.hurt_equipped(EquipmentSlot::MainHand, tool.damage_per_block, wear);
        }
        self.award_item_used(item, wear.commands, wear.scores);
    }
}
