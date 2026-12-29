use calcite_data::{AttackRule, BlockState, Direction, UseItemRule, UseRule};
use calcite_loot::EntityFacts;
use super::super::loot_thrown::LootThrown;
use calcite_items::{ItemStack, item_tag};
use calcite_protocol::play::BlockHit;

use super::super::Level;
use super::super::blocks::Pos;
use super::super::daylight::invert_daylight_detector;
use super::super::game_events::Source;
use super::super::modded::{aether, betterend};
use super::anchor::{fuel_anchor, use_anchor};
use super::beehive::harvest_hive;
use super::redstone_use::{cycle_repeater, light_ore, switch_comparator, teleport_egg, toggle_wire};
use super::berries::{bush_refuses_bone_meal, pick_glow_berries, pick_sweet_berries};
use super::bookshelf::{shelve_book, take_book};
use super::campfire::use_campfire;
use super::cauldron::use_cauldron;
use super::decorated_pot::{fill_pot, tap_pot};
use super::composter::{compost, extract};
use super::cake::{add_candle, eat_cake, eat_candle_cake, snuff_candle, snuff_candle_cake};
use super::pots::{pot_plant, take_plant};
use super::records::{eject_record, insert_record};
use super::technical_use::{clear_moving_piston, cycle_light, pose_statue, pose_weathering_statue};
use super::{Effect, Looking, NotPorted, PlaceContext, is_true, toggle};

const POWERED: &str = "powered";
const TUNE_NOTE_BLOCK: &str = "minecraft:tune_noteblock";
const PLAY_NOTE_BLOCK: &str = "minecraft:play_noteblock";
const BELL_RING: &str = "minecraft:bell_ring";
const TOP_INSTRUMENTS: &str = "minecraft:noteblock_top_instruments";

pub struct Hand<'a> {
    pub held: Option<&'a ItemStack>,
    pub hit: BlockHit,
    pub looking: Looking,
    pub secondary: bool,
    pub offhand: Option<&'a ItemStack>,
    pub face: Direction,
    pub hit_height: f64,
    pub location: [f64; 3],
    pub position: [f64; 3],
    pub may_build: bool,
    pub game_master: bool,
    pub creative: bool,
    pub can_eat: bool,
    pub main: bool,
    pub source: Option<Source>,
    pub user: Option<&'a EntityFacts>,
}

impl Hand<'_> {
    pub fn holds_tagged(&self, tag: &str) -> bool {
        self.held.is_some_and(|stack| item_tag(tag).is_some_and(|items| items.contains(&stack.item)))
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_none()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    Limited,
    Unlimited,
    Shrinking,
}

pub struct Fill {
    pub filled: ItemStack,
    pub rule: FillRule,
}

#[derive(Default)]
pub struct Outcome {
    pub stat: Option<&'static str>,
    pub item_used: Option<u32>,
    pub consumes_held: bool,
    pub eats: Option<(i32, f32)>,
    pub gives: Option<ItemStack>,
    pub fills: Option<Fill>,
    pub reshapes: Option<ItemStack>,
    pub used_after_fill: bool,
    pub wears: i32,
    pub server_swing: bool,
}

pub enum BlockUse {
    Pass,
    TryEmptyHand,
    Consumed,
    Used(Outcome),
    Threw(LootThrown),
    PlayerSide,
}

pub fn use_item_on(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> Result<BlockUse, NotPorted> {
    match state.block().use_item_rule() {
        UseItemRule::TryEmptyHand => Ok(BlockUse::TryEmptyHand),
        UseItemRule::Note if hand.face == Direction::Up && hand.holds_tagged(TOP_INSTRUMENTS) => Ok(BlockUse::Pass),
        UseItemRule::Note => Ok(BlockUse::TryEmptyHand),
        UseItemRule::Cake => Ok(add_candle(level, state, pos, hand, effects)),
        UseItemRule::CandleCake => Ok(snuff_candle_cake(level, state, pos, hand, effects)),
        UseItemRule::Candle => Ok(snuff_candle(level, state, pos, hand, effects)),
        UseItemRule::FlowerPot => Ok(pot_plant(level, state, pos, hand, effects)),
        UseItemRule::Composter => Ok(compost(level, state, pos, hand, effects)),
        UseItemRule::Cauldron => Ok(use_cauldron(level, state, pos, hand, effects)),
        UseItemRule::Jukebox => Ok(insert_record(level, state, pos, hand, effects)),
        UseItemRule::RespawnAnchor => Ok(fuel_anchor(level, state, pos, hand, effects)),
        UseItemRule::Beehive => harvest_hive(level, state, pos, hand, effects),
        UseItemRule::ChiseledBookshelf => Ok(shelve_book(level, state, pos, hand, effects)),
        UseItemRule::DecoratedPot => fill_pot(level, state, pos, hand, effects),
        UseItemRule::Campfire => Ok(use_campfire(level, state, pos, hand, effects)),
        UseItemRule::SweetBerryBush if bush_refuses_bone_meal(state, hand) => Ok(BlockUse::Pass),
        UseItemRule::SweetBerryBush => Ok(BlockUse::TryEmptyHand),
        UseItemRule::RedstoneOre => {
            light_ore(level, state, pos);
            level.drain_events(effects);
            Ok(if places_block(level, hand)? { BlockUse::Pass } else { BlockUse::Used(Outcome::default()) })
        }
        UseItemRule::CopperGolemStatue => Ok(pose_statue(level, state, pos, hand, effects)),
        UseItemRule::WeatheringCopperGolemStatue => pose_weathering_statue(level, state, pos, hand, effects),
        UseItemRule::Sign | UseItemRule::CeilingHangingSign | UseItemRule::WallHangingSign => Ok(BlockUse::TryEmptyHand),
        UseItemRule::Tnt | UseItemRule::Pumpkin | UseItemRule::Lectern | UseItemRule::Shelf | UseItemRule::Vault | UseItemRule::TreasureChest => Ok(BlockUse::PlayerSide),
        UseItemRule::BetterEnd(class) => Ok(betterend::use_item_on(level, class, state, pos, hand, effects)),
    }
}

fn places_block(level: &Level, hand: &Hand) -> Result<bool, NotPorted> {
    let Some(stack) = hand.held.filter(|stack| calcite_data::item_interaction(stack.item).block >= 0) else {
        return Ok(false);
    };
    PlaceContext::new(level, hand.hit, stack, hand.looking, hand.secondary)?.can_place(level)
}

pub fn use_without_item(
    level: &mut Level,
    state: BlockState,
    pos: Pos,
    looking: Direction,
    hand: &Hand,
    effects: &mut Vec<Effect>,
) -> Result<BlockUse, NotPorted> {
    match state.block().use_rule() {
        UseRule::Pass | UseRule::Fence => Ok(BlockUse::Pass),
        UseRule::Door | UseRule::TrapDoor | UseRule::FenceGate => {
            let toggled = toggle(level, state, pos, looking, hand.source, effects)?;
            Ok(if toggled { BlockUse::Used(Outcome::default()) } else { BlockUse::Pass })
        }
        UseRule::Note => {
            level.tune_note(state, pos, hand.source);
            level.drain_events(effects);
            Ok(BlockUse::Used(Outcome { stat: Some(TUNE_NOTE_BLOCK), ..Outcome::default() }))
        }
        UseRule::Bell => match level.hit_bell(state, pos, hand.face, hand.hit_height, hand.source) {
            Some(rang) => {
                level.drain_events(effects);
                Ok(BlockUse::Used(Outcome { stat: rang.then_some(BELL_RING), ..Outcome::default() }))
            }
            None => Ok(BlockUse::Pass),
        },
        UseRule::Cake => Ok(eat_cake(level, state, pos, hand, effects)),
        UseRule::CandleCake => Ok(eat_candle_cake(level, state, pos, hand, effects)),
        UseRule::FlowerPot => Ok(take_plant(level, state, pos, hand.source, effects)),
        UseRule::Composter => Ok(extract(level, state, pos, hand.source, effects)),
        UseRule::Jukebox => Ok(eject_record(level, state, pos, effects)),
        UseRule::RespawnAnchor => Ok(use_anchor(state)),
        UseRule::ChiseledBookshelf => Ok(take_book(level, state, pos, hand, effects)),
        UseRule::DecoratedPot => Ok(tap_pot(level, state, pos, hand.source, effects)),
        UseRule::Button | UseRule::CopperButton if is_true(state, POWERED) => Ok(BlockUse::Consumed),
        UseRule::Button | UseRule::CopperButton => {
            level.press_button(state, pos, hand.source);
            level.drain_events(effects);
            Ok(BlockUse::Used(Outcome::default()))
        }
        UseRule::CaveVines => Ok(pick_glow_berries(level, state, pos, hand, effects)),
        UseRule::SweetBerryBush => Ok(pick_sweet_berries(level, state, pos, hand, effects)),
        UseRule::Repeater => Ok(cycle_repeater(level, state, pos, hand, effects)),
        UseRule::Comparator => Ok(switch_comparator(level, state, pos, hand, effects)),
        UseRule::DaylightDetector => Ok(invert_daylight_detector(level, state, pos, hand, effects)),
        UseRule::GameMasterScreen if hand.game_master && level.block_entity(pos).is_some() => Ok(BlockUse::Used(Outcome::default())),
        UseRule::GameMasterScreen | UseRule::CommandBlock => Ok(BlockUse::Pass),
        UseRule::RedstoneWire => Ok(toggle_wire(level, state, pos, hand, effects)),
        UseRule::DragonEgg => {
            teleport_egg(level, state, pos);
            level.drain_events(effects);
            Ok(BlockUse::Used(Outcome::default()))
        }
        UseRule::Light => Ok(cycle_light(level, state, pos, hand, effects)),
        UseRule::MovingPiston => Ok(clear_moving_piston(level, pos, effects)),
        UseRule::AetherBerryBush => Ok(aether::pick_berry_bush(level, state, pos, hand, effects)),
        UseRule::CrystalFruitLeaves => Ok(aether::pick_crystal_fruit(level, state, pos, hand, effects)),
        UseRule::AetherDoorway => Ok(aether::use_doorway(level, state, pos, hand, effects)),
        UseRule::ChestMimic => Ok(aether::use_mimic(level, state, pos, effects)),
        // A locked treasure chest; an open one is a menu.
        UseRule::TreasureChest => Ok(BlockUse::Used(Outcome::default())),
        UseRule::Lever => {
            level.pull_lever(state, pos);
            level.drain_events(effects);
            Ok(BlockUse::Used(Outcome::default()))
        }
        UseRule::BetterEnd(class) => Ok(betterend::use_without_item(class)),
        _ => Err(NotPorted),
    }
}

pub fn attack(level: &mut Level, state: BlockState, pos: Pos, source: Source, effects: &mut Vec<Effect>) -> Result<Option<&'static str>, NotPorted> {
    match state.block().attack_rule() {
        AttackRule::Nothing => Ok(None),
        AttackRule::Note => {
            level.play_note(state, pos, Some(source));
            level.drain_events(effects);
            Ok(Some(PLAY_NOTE_BLOCK))
        }
        AttackRule::RedstoneOre => {
            light_ore(level, state, pos);
            level.drain_events(effects);
            Ok(None)
        }
        AttackRule::DragonEgg => {
            teleport_egg(level, state, pos);
            level.drain_events(effects);
            Ok(None)
        }
    }
}
