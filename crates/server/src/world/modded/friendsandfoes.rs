//! Friends & Foes 5.0.8's blocks with code of their own: the crab egg (`CrabEggBlock`), the penguin egg
//! (`PenguinEggBlock`), and the copper buttons' waxing and scraping tables (`WaxableBlocksMap`,
//! `FriendsAndFoesOxidizable`). The buttons' oxidising follows vanilla's weathering, through the next stages the
//! extraction reads from the blocks.

use std::sync::LazyLock;

use calcite_data::{Block, BlockState};
use calcite_random::RandomSource;

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS, sound_event};
use super::super::destroy_event::DESTROY_BLOCK;
use super::super::game_events::{BLOCK_PLACE, Context};
use super::super::hatching::Hatchling;
use super::super::interaction::{value, with};

const CRAB: &str = "friendsandfoes:crab";
const PENGUIN: &str = "friendsandfoes:penguin";
const CRAB_BURROW_SPOT_BLOCKS: &str = "friendsandfoes:crab_burrow_spot_blocks";
const HATCH: &str = "hatch";
const EGGS: &str = "eggs";
const MAX_HATCH: i32 = 2;
/// The level event a crab egg sends when it is placed on sand it can hatch on.
const CRAB_EGG_PLACED_EVENT: i32 = 2005;
const CRAB_OFFSET: f64 = 0.3;
const CRAB_SPACING: f64 = 0.2;
const BLOCK_CENTER: f64 = 0.5;
/// A third of the penguin egg's 24000 hatching ticks, and the spread added to each stage.
const PENGUIN_STAGE_TICKS: i32 = 8000;
const PENGUIN_STAGE_SPREAD: i32 = 300;
/// The sound a crab egg makes when it breaks under a step or a player's pickaxe.
pub const CRAB_EGG_BREAK: &str = "friendsandfoes:entity.crab.egg_break";

static CRAB_EGG: LazyLock<Option<Block>> = LazyLock::new(|| Block::from_name("friendsandfoes:crab_egg"));
static PENGUIN_EGG: LazyLock<Option<Block>> = LazyLock::new(|| Block::from_name("friendsandfoes:penguin_egg"));
static CRAB_EGG_CRACK: LazyLock<u32> = LazyLock::new(|| sound_event("friendsandfoes:entity.crab.egg_crack"));
static CRAB_EGG_HATCH: LazyLock<u32> = LazyLock::new(|| sound_event("friendsandfoes:entity.crab.egg_hatch"));
static PENGUIN_EGG_CRACK: LazyLock<u32> = LazyLock::new(|| sound_event("friendsandfoes:entity.penguin.egg_crack"));
static PENGUIN_EGG_HATCH: LazyLock<u32> = LazyLock::new(|| sound_event("friendsandfoes:entity.penguin.egg_hatch"));

/// `WaxableBlocksMap.UNWAXED_TO_WAXED_BLOCKS`.
const WAXED: [(&str, &str); 4] = [
    ("friendsandfoes:copper_button", "friendsandfoes:waxed_copper_button"),
    ("friendsandfoes:exposed_copper_button", "friendsandfoes:waxed_exposed_copper_button"),
    ("friendsandfoes:weathered_copper_button", "friendsandfoes:waxed_weathered_copper_button"),
    ("friendsandfoes:oxidized_copper_button", "friendsandfoes:waxed_oxidized_copper_button"),
];
/// `FriendsAndFoesOxidizable.NEXT_BY_BLOCK`.
const OXIDISED: [(&str, &str); 3] = [
    ("friendsandfoes:copper_button", "friendsandfoes:exposed_copper_button"),
    ("friendsandfoes:exposed_copper_button", "friendsandfoes:weathered_copper_button"),
    ("friendsandfoes:weathered_copper_button", "friendsandfoes:oxidized_copper_button"),
];

pub fn is_crab_egg(block: Block) -> bool {
    *CRAB_EGG == Some(block)
}

pub fn is_penguin_egg(block: Block) -> bool {
    *PENGUIN_EGG == Some(block)
}

fn number(state: BlockState, property: &str) -> i32 {
    value(state, property).and_then(|text| text.parse().ok()).unwrap_or(0)
}

/// The block a table pairs with the state's, with the state's properties.
fn paired(table: &[(&str, &str)], state: BlockState, forward: bool) -> Option<BlockState> {
    let name = state.block().name();
    let (_, other) = table.iter().map(|&(from, to)| if forward { (from, to) } else { (to, from) }).find(|&(from, _)| from == name)?;
    Some(Block::from_name(other)?.with_properties_of(state))
}

/// `OnUseOxidizable.getWaxedState`.
pub fn waxed(state: BlockState) -> Option<BlockState> {
    paired(&WAXED, state, true)
}

/// `OnUseOxidizable.getUnWaxedState`.
pub fn unwaxed(state: BlockState) -> Option<BlockState> {
    paired(&WAXED, state, false)
}

/// `FriendsAndFoesOxidizable.getPrevious`: the stage an axe scrapes it back to.
pub fn scraped(state: BlockState) -> Option<BlockState> {
    paired(&OXIDISED, state, false)
}

impl Level {
    /// `CrabEggBlock.onPlace`.
    pub(in crate::world) fn crab_egg_placed(&mut self, [x, y, z]: Pos) {
        if self.block([x, y - 1, z]).is_in_tag(CRAB_BURROW_SPOT_BLOCKS) {
            self.level_event(CRAB_EGG_PLACED_EVENT, [x, y, z], 0);
        }
    }

    /// `CrabEggBlock.randomTick`: as the turtle egg's, on the crabs' burrow blocks, without its game events.
    pub(in crate::world) fn crab_egg_random_tick(&mut self, state: BlockState, pos: Pos) {
        let [x, y, z] = pos;
        if !self.should_update_hatch_level(pos) || !self.block([x, y - 1, z]).is_in_tag(CRAB_BURROW_SPOT_BLOCKS) {
            return;
        }
        let hatch = number(state, HATCH);
        if hatch < MAX_HATCH {
            self.egg_sound(*CRAB_EGG_CRACK, pos);
            self.set_block(pos, with(state, HATCH, &(hatch + 1).to_string()), UPDATE_CLIENTS);
            return;
        }
        self.egg_sound(*CRAB_EGG_HATCH, pos);
        self.remove_block(pos);
        for egg in 0..number(state, EGGS) {
            self.level_event(DESTROY_BLOCK, pos, i32::from(state.id()));
            let position = [f64::from(x) + CRAB_OFFSET + f64::from(egg) * CRAB_SPACING, f64::from(y), f64::from(z) + CRAB_OFFSET];
            self.hatch(Hatchling { kind: CRAB, position, y_rot: 0.0, baby: true, home: None, persistent: false, turns_head: false, sound: None });
        }
    }

    /// `PenguinEggBlock.onPlace`: each stage waits a third of a day, and a little more.
    pub(in crate::world) fn penguin_egg_placed(&mut self, state: BlockState, pos: Pos) {
        self.block_game_event(BLOCK_PLACE, pos, Context::of(None, Some(state)));
        let delay = PENGUIN_STAGE_TICKS + self.random.next_int_bounded(PENGUIN_STAGE_SPREAD);
        self.schedule_tick(pos, state.block(), delay);
    }

    /// `PenguinEggBlock.tick`.
    pub(in crate::world) fn penguin_egg_tick(&mut self, state: BlockState, pos: Pos) {
        let hatch = number(state, HATCH);
        if hatch < MAX_HATCH {
            self.egg_sound(*PENGUIN_EGG_CRACK, pos);
            self.set_block(pos, with(state, HATCH, &(hatch + 1).to_string()), UPDATE_CLIENTS);
            return;
        }
        let [x, y, z] = pos;
        self.level_event(DESTROY_BLOCK, pos, i32::from(state.id()));
        let position = [f64::from(x) + BLOCK_CENTER, f64::from(y), f64::from(z) + BLOCK_CENTER];
        self.hatch(Hatchling { kind: PENGUIN, position, y_rot: 0.0, baby: true, home: None, persistent: false, turns_head: false, sound: None });
        self.egg_sound(*PENGUIN_EGG_HATCH, pos);
        self.remove_block(pos);
    }
}
