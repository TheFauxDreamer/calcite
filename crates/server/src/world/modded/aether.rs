//! The Aether 1.5.11's blocks with code of their own: its grasses, berry bushes, crystal fruit leaves, boss doorways,
//! chest mimics and melting blocks. Their collision shapes are in `calcite_physics`, and what they do to an entity
//! inside or on top of them is in `game/inside/blocks.rs`.

mod icestone;
mod item_uses;
mod incubator;
mod melting;
mod plants;
mod updates;

use std::sync::LazyLock;

use calcite_data::{Block, BlockState};
use calcite_items::{ItemStack, Patch};
use calcite_random::RandomSource;

pub use incubator::Incubated;
pub use melting::{is_aether_frosted_ice, is_unstable_obsidian};

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS, sound_event};
use super::super::game_events::{BLOCK_CHANGE, Context};
use super::super::interaction::{BlockUse, Hand, Outcome};
use super::super::block_entities::{Treasure, key_kind};
use super::super::interaction::{Effect, ParticleEffect, cycle, value, with};
use crate::modded::aether::config::config;

pub const DOUBLE_DROPS: &str = "double_drops";
const INVISIBLE: &str = "invisible";
const NO_ITEM: u32 = 0;
const REMOVAL_PUFFS: usize = 2;
const PUFF_SPREAD: f64 = 0.375;
const LOW_PITCH: f32 = 0.8;
const PITCH_SPREAD: f32 = 0.4;

static BUSH_PICK: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.sweet_berry_bush.pick_berries"));

/// What an Aether block asks of the entities around it, which the game carries out after the block's own change.
#[derive(Clone, Debug)]
pub enum AetherEvent {
    /// A gravitite block starts to float: `FloatingBlockEntity`.
    Float { pos: Pos, state: BlockState, natural: bool, by_tool: bool },
    /// A chest mimic shows itself.
    Mimic { pos: Pos, state: BlockState },
    /// A trapped block lets its guard out in front of the player who stepped on it.
    Trap { pos: Pos, state: BlockState, position: [f64; 3], y_rot: f32 },
    /// A block went out or froze where it may not be: `RecipeHooks.banOrConvert`.
    Smothered { pos: Pos },
    /// The function a block recipe runs where it happened.
    Function { pos: Pos, name: Box<str> },
    /// An egg hatched in an incubator.
    Incubated(Box<Incubated>),
}

pub fn block(name: &str) -> Block {
    Block::from_name(name).unwrap_or_else(|| panic!("The Aether has {name}"))
}

/// The named block, keeping the `double_drops` of the block it takes the place of.
fn turned_into(name: &str, state: BlockState) -> BlockState {
    let next = block(name).default_state();
    value(state, DOUBLE_DROPS).map_or(next, |double| with(next, DOUBLE_DROPS, double))
}

/// The block a sheepuff eats, as its broken look, and what it leaves.
pub fn grazed(state: BlockState) -> Option<(BlockState, BlockState)> {
    let grass = state.block();
    (grass.name() == "aether:aether_grass_block").then(|| (grass.default_state(), turned_into("aether:aether_dirt", state)))
}

fn no_tool() -> ItemStack {
    ItemStack::new(NO_ITEM, 0, Patch::default())
}

/// What a trapped block turns into, and the entity it lets out.
pub fn trap(state: BlockState) -> Option<(BlockState, &'static str)> {
    let (facade, guard) = match state.block().name() {
        "aether:trapped_carved_stone" => ("aether:carved_stone", "aether:sentry"),
        "aether:trapped_sentry_stone" => ("aether:sentry_stone", "aether:sentry"),
        "aether:trapped_angelic_stone" => ("aether:locked_angelic_stone", "aether:valkyrie"),
        "aether:trapped_light_angelic_stone" => ("aether:locked_light_angelic_stone", "aether:valkyrie"),
        "aether:trapped_hellfire_stone" => ("aether:locked_hellfire_stone", "aether:fire_minion"),
        "aether:trapped_light_hellfire_stone" => ("aether:locked_light_hellfire_stone", "aether:fire_minion"),
        _ => return None,
    };
    Some((block(facade).default_state(), guard))
}

/// `DoorwayBlock.useWithoutItem`: a player in creative mode hides or shows the doorway.
pub fn use_doorway(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if !hand.creative {
        return BlockUse::Pass;
    }
    level.set_block(pos, cycle(state, INVISIBLE), UPDATE_ALL);
    level.drain_events(effects);
    BlockUse::Used(Outcome::default())
}

/// `ChestMimicBlock.useWithoutItem`.
pub fn use_mimic(level: &mut Level, state: BlockState, pos: Pos, effects: &mut Vec<Effect>) -> BlockUse {
    if !super::super::blocks::chest_blocked(level, pos) {
        level.queue_effect(Effect::Aether(Box::new(AetherEvent::Mimic { pos, state })));
        level.drain_events(effects);
    }
    BlockUse::Used(Outcome::default())
}

fn picked_sound(level: &mut Level, pos: Pos) {
    let pitch = LOW_PITCH + level.random.next_float() * PITCH_SPREAD;
    level.play_sound(*BUSH_PICK, pos, 1.0, pitch);
}

/// `BerryBushBlock.useWithoutItem`: picking works as on a sweet berry bush only when the config asks for it.
pub fn pick_berry_bush(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if !config().berry_bush_consistency {
        return BlockUse::Pass;
    }
    level.drop_picked(state, pos, hand, None);
    picked_sound(level, pos);
    level.set_block(pos, turned_into(plants::BERRY_BUSH_STEM, state), UPDATE_ALL);
    level.block_game_event(BLOCK_CHANGE, pos, Context::of(hand.source, Some(state)));
    level.drain_events(effects);
    BlockUse::Used(Outcome::default())
}

/// `CrystalFruitLeavesBlock.useWithoutItem`: the fruit drops, without the leaves' sticks.
pub fn pick_crystal_fruit(level: &mut Level, state: BlockState, pos: Pos, hand: &Hand, effects: &mut Vec<Effect>) -> BlockUse {
    if !config().crystal_leaves_consistency {
        return BlockUse::Pass;
    }
    level.drop_picked(state, pos, hand, Some("aether:skyroot_stick"));
    picked_sound(level, pos);
    level.set_block(pos, turned_into("aether:crystal_leaves", state), UPDATE_ALL);
    level.block_game_event(BLOCK_CHANGE, pos, Context::of(hand.source, Some(state)));
    level.drain_events(effects);
    BlockUse::Used(Outcome::default())
}

impl Level {
    /// The block's own drops, but for the item it leaves out.
    fn drop_picked(&mut self, state: BlockState, pos: Pos, hand: &Hand, without: Option<&str>) {
        let without = without.map(super::super::blocks::item_named);
        let breaker = hand.user.map(|user| calcite_loot::EntityParams { this: user.clone(), ..calcite_loot::EntityParams::default() });
        let breaker = breaker.as_ref().map_or(super::super::drops::LootBreaker::Nobody, super::super::drops::LootBreaker::Known);
        for stack in crate::uncaught::uncaught(self.block_loot(state, pos, &no_tool(), breaker, None)) {
            if Some(stack.item) != without {
                self.pop_resource(pos, stack);
            }
        }
    }

    pub(in crate::world) fn queue_aether_event(&mut self, event: AetherEvent) {
        self.queue_effect(Effect::Aether(Box::new(event)));
    }

    /// `FloatingBlock.tick`: gravitite floats up while the block above lets it, and enchanted gravitite only with a
    /// redstone signal.
    pub(in crate::world) fn floating_tick(&mut self, state: BlockState, pos: Pos) {
        let powered = state.block().name() == "aether:enchanted_gravitite";
        let [x, y, z] = pos;
        let starts = if powered { self.has_neighbor_signal(pos) } else { y <= self.max_y() + 1 };
        if starts && super::super::falling::is_free(self.block([x, y + 1, z])) {
            self.queue_aether_event(AetherEvent::Float { pos, state, natural: !powered, by_tool: false });
            self.set_block(pos, block("minecraft:air").default_state(), UPDATE_ALL);
        } else if let Some(delay) = state.block().fall_delay() {
            self.schedule_tick(pos, state.block(), delay);
        }
    }

    /// `BerryBushBlock.playerDestroy`, after the drops.
    pub fn berry_bush_harvested(&mut self, state: BlockState, pos: Pos) {
        self.leave_berry_bush_stem(state, pos);
    }

    /// The stem a broken berry bush leaves, which breaks too when the config makes these bushes act as vanilla's do.
    pub(in crate::world) fn leave_berry_bush_stem(&mut self, state: BlockState, pos: Pos) {
        self.set_block(pos, turned_into(plants::BERRY_BUSH_STEM, state), UPDATE_ALL);
        if config().berry_bush_consistency {
            self.destroy_block(pos, true, super::super::blocks::UPDATE_LIMIT);
        }
    }

    pub(in crate::world) fn reveal_mimic(&mut self, state: BlockState, pos: Pos) {
        self.queue_aether_event(AetherEvent::Mimic { pos, state });
    }

    /// `DoorwayBlock.canBeReplaced`: the smoke waits here for the level's next effects, as nothing is placed yet.
    pub(in crate::world) fn refuse_at_doorway(&self, pos: Pos) {
        self.refused_doorways.borrow_mut().push(pos);
    }

    /// `EntityUtil.spawnRemovalParticles`, twice for each doorway something was tried on.
    pub(crate) fn refused_doorways(&mut self) -> Vec<Effect> {
        let doorways = std::mem::take(self.refused_doorways.get_mut());
        let mut smoke = Vec::new();
        for pos in doorways {
            for _ in 0..REMOVAL_PUFFS {
                let position = self.removal_puff(pos);
                smoke.push(Effect::Particle(ParticleEffect { kind: calcite_data::particle_id("minecraft:poof"), position, spread: [0.0; 3], speed: 0.0, count: 1 }));
            }
        }
        smoke
    }

    /// Where a puff of `EntityUtil.spawnRemovalParticles` goes up.
    pub fn removal_puff(&mut self, pos: Pos) -> [f64; 3] {
        pos.map(|axis| f64::from(axis) + 0.5 + f64::from(self.random.next_float() - self.random.next_float()) * PUFF_SPREAD)
    }

    pub fn treasure(&self, pos: Pos) -> Option<&Treasure> {
        self.block_entity(pos)?.treasure()
    }

    /// `TreasureChestBlockEntity.tryUnlock`.
    pub fn unlock_treasure(&mut self, pos: Pos, key: &ItemStack) -> bool {
        let Some(treasure) = self.block_entity_mut(pos).and_then(|entity| entity.treasure_mut()).filter(|treasure| key_kind(key).as_ref() == Some(&treasure.kind)) else {
            return false;
        };
        treasure.locked = false;
        self.block_entity_changed(pos);
        self.send_block_updated(pos);
        true
    }

    pub(super) fn set_for_clients(&mut self, pos: Pos, state: BlockState) {
        self.set_block(pos, state, UPDATE_CLIENTS);
    }
}
