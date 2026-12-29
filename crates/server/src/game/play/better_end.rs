//! Clicks on Better End's blocks that reach the player's inventory or spawn point.

use calcite_data::{BetterEndBlock, Block, BlockState, item_interaction, particle_id};
use calcite_items::{EquipmentSlot, ItemStack, Patch, write_particle_of_item};
use calcite_protocol::play::{self, Particles};
use calcite_world::Spawn;
use calcite_worldgen::feature::betterend::pedestal_holds_items;

use super::PlayListener;
use super::breaking::item_name;
use crate::game::sounds::sound_id;
use crate::game::text::Text;
use crate::game::{Shared, send};
use crate::game::better_end_gear as gear;
use crate::modded::betterend::pottable;
use crate::outbox::Outbox;
use crate::world::blocks::{Pos, UPDATE_ALL, item_named};
use crate::world::drops::center;
use crate::world::interaction::{BlockUse, Outcome, value, with};
use crate::world::modded::betterend::ritual_ring_complete;

const AMBER_GEM: &str = "betterend:amber_gem";
const GEMS: i32 = 6;
const INFUSION: &str = "betterend:infusion";
const SET_SPAWN: &str = "message.betterend.set_spawn";
const FAIL_SPAWN: &str = "message.betterend.fail_spawn";
const SET_SPAWN_SOUND: &str = "minecraft:block.respawn_anchor.set_spawn";
const GLASS_BOTTLE: &str = "minecraft:glass_bottle";
const CLUSTER_JUICE: &str = "betterend:umbrella_cluster_juice";
const EMPTY_CLUSTER: &str = "betterend:umbrella_tree_cluster_empty";
const ETERNAL_PEDESTAL: &str = "betterend:eternal_pedestal";
const NATURAL: &str = "natural";
const SOIL_SOUND: &str = "minecraft:block.soul_soil.place";
const REFUSED_SOUND: &str = "minecraft:block.dispenser.fail";
const REFUSED_VOLUME: f32 = 0.6;
const PLANT_SOUND: &str = "minecraft:item.hoe.till";

impl PlayListener {
    pub(super) fn use_on_better_end_block(
        &mut self,
        (class, state, pos): (BetterEndBlock, BlockState, Pos),
        slot: EquipmentSlot,
        held: Option<ItemStack>,
        commands: &Outbox,
        shared: &mut Shared,
    ) -> BlockUse {
        match class {
            BetterEndBlock::PedestalBlock => self.use_on_pedestal(state, pos, slot, held, commands, shared),
            BetterEndBlock::InfusionPedestal => {
                if pedestal_holds_items(state)
                    && let level = &shared.world.levels[self.level]
                    && let Some(pedestal) = level.pedestal(pos)
                {
                    let nothing = held.is_none() && pedestal.item().is_none();
                    if nothing || self.entity_data.shift_key_down() && ritual_ring_complete(level, pos) {
                        return BlockUse::Consumed;
                    }
                }
                self.use_on_pedestal(state, pos, slot, held, commands, shared)
            }
            BetterEndBlock::RespawnObeliskBlock => self.use_on_obelisk(state, pos, slot, held, commands, shared),
            BetterEndBlock::UmbrellaTreeClusterBlock => self.fill_from_cluster(state, pos, slot, held, commands, shared),
            BetterEndBlock::FlowerPotBlock => self.use_on_end_flower_pot(pos, slot, held, commands, shared),
            _ => BlockUse::TryEmptyHand,
        }
    }

    fn finish_level_change(&mut self, commands: &Outbox, shared: &mut Shared) {
        let mut effects = Vec::new();
        shared.world.levels[self.level].drain_events(&mut effects);
        self.apply_effects(commands, effects);
    }

    /// `shrink`, whatever the game mode.
    fn shrink_held(&mut self, slot: EquipmentSlot, mut held: ItemStack, count: i32) {
        held.count -= count;
        self.inventory.set_item_by_slot(slot, (held.count > 0).then_some(held));
    }

    /// `PedestalBlock.useItemOn`. What is laid down leaves the hand of a creative player too.
    fn use_on_pedestal(&mut self, state: BlockState, pos: Pos, slot: EquipmentSlot, held: Option<ItemStack>, commands: &Outbox, shared: &mut Shared) -> BlockUse {
        let level = &mut shared.world.levels[self.level];
        let Some(pedestal) = level.pedestal(pos).filter(|_| pedestal_holds_items(state)) else {
            return BlockUse::Pass;
        };
        if let Some(mut stored) = pedestal.item().cloned() {
            if !self.add_item(&mut stored) {
                return BlockUse::Pass;
            }
            level.take_pedestal_item(pos);
        } else {
            let Some(held) = held else {
                return BlockUse::Consumed;
            };
            level.set_pedestal_item(pos, Some(held.copy_with_count(1)));
            self.shrink_held(slot, held, 1);
        }
        if state.block().name() == ETERNAL_PEDESTAL {
            shared.world.check_eternal_ritual(self.level, pos, (self.uuid(), self.movement.body.position));
        } else {
            level.check_infusion_ritual(pos);
        }
        self.finish_level_change(commands, shared);
        BlockUse::Used(Outcome::default())
    }

    /// `RespawnObeliskBlock.useItemOn`.
    fn use_on_obelisk(&mut self, state: BlockState, pos: Pos, slot: EquipmentSlot, held: Option<ItemStack>, commands: &Outbox, shared: &mut Shared) -> BlockUse {
        let creative = self.is_creative();
        let gems = held.clone().filter(|stack| slot == EquipmentSlot::MainHand && item_name(stack.item) == AMBER_GEM && stack.count >= GEMS);
        let Some(gems) = gems else {
            let block = held.is_some_and(|stack| item_interaction(stack.item).block >= 0);
            if !block && !creative {
                overlay(commands, FAIL_SPAWN);
            }
            return BlockUse::Pass;
        };
        let level = &mut shared.world.levels[self.level];
        let [x, y, z] = pos;
        self.set_respawn(&Spawn { dimension: level.name.clone(), x, y, z, yaw: 0.0, pitch: 0.0 }, false);
        overlay(commands, SET_SPAWN);
        let [px, py, pz] = center(pos);
        let heights = match value(state, "shape") {
            Some("bottom") => [py + 1.0, py - 0.2 + 2.0],
            Some("middle") => [py, py - 0.2 + 1.0],
            _ => [py - 2.0, py - 0.2],
        };
        for (height, spread) in heights.into_iter().zip([0.5, 0.3]) {
            let position = [px, height, pz];
            let packet = play::level_particles(&Particles {
                particle: &infusion_of(item_named(AMBER_GEM)),
                override_limiter: false,
                position,
                spread: [0.14, spread, 0.14],
                speed: 0.1,
                count: 20,
                always_show: false,
            });
            self.send_particles_about(position, packet, commands);
        }
        shared.world.levels[self.level].play_sound(sound_id(SET_SPAWN_SOUND), pos, 1.0, 1.0);
        self.finish_level_change(commands, shared);
        if creative {
            return BlockUse::TryEmptyHand;
        }
        self.shrink_held(slot, gems, GEMS);
        BlockUse::Used(Outcome::default())
    }

    /// `UmbrellaTreeClusterBlock.useItemOn`: a full inventory loses the juice.
    fn fill_from_cluster(&mut self, state: BlockState, pos: Pos, slot: EquipmentSlot, held: Option<ItemStack>, commands: &Outbox, shared: &mut Shared) -> BlockUse {
        let Some(bottles) = held.filter(|stack| item_name(stack.item) == GLASS_BOTTLE) else {
            return BlockUse::Pass;
        };
        if !self.is_creative() {
            self.shrink_held(slot, bottles, 1);
        }
        self.add_item(&mut ItemStack::new(item_named(CLUSTER_JUICE), 1, Patch::default()));
        let empty = Block::from_name(EMPTY_CLUSTER).expect("Better End has empty clusters").default_state();
        let empty = with(empty, NATURAL, value(state, NATURAL).unwrap_or("false"));
        shared.world.levels[self.level].set_block(pos, empty, UPDATE_ALL);
        self.finish_level_change(commands, shared);
        BlockUse::Used(Outcome::default())
    }

    /// `FlowerPotBlock.useItemOn`.
    fn use_on_end_flower_pot(&mut self, pos: Pos, slot: EquipmentSlot, held: Option<ItemStack>, commands: &Outbox, shared: &mut Shared) -> BlockUse {
        let level = &mut shared.world.levels[self.level];
        let Some(pot) = level.end_flower_pot(pos).cloned() else {
            return BlockUse::Pass;
        };
        let block = held.as_ref().and_then(|stack| u16::try_from(item_interaction(stack.item).block).ok()).and_then(Block::from_id);
        if pot.soil.is_none() {
            let (Some(held), Some(block)) = (held, block) else {
                return BlockUse::Pass;
            };
            if !pottable::is_soil(block) {
                self.pot_sound(REFUSED_SOUND, pos, REFUSED_VOLUME, commands, shared);
                return BlockUse::Pass;
            }
            level.change_end_flower_pot(pos, |pot| pot.soil = Some(block.name().to_owned()));
            self.finish_level_change(commands, shared);
            if !self.is_creative() {
                self.shrink_held(slot, held, 1);
            }
            self.pot_sound(SOIL_SOUND, pos, 1.0, commands, shared);
            return BlockUse::Used(Outcome::default());
        }
        let Some(held) = held else {
            let taken = if pot.plant.is_some() {
                level.change_end_flower_pot(pos, |pot| pot.plant = None);
                pot.plant_block()
            } else {
                let soil = pot.soil_block();
                if soil.is_some() {
                    level.change_end_flower_pot(pos, |pot| pot.soil = None);
                }
                soil
            };
            self.finish_level_change(commands, shared);
            if let Some(taken) = taken {
                self.add_item(&mut ItemStack::new(taken.item(), 1, Patch::default()));
            }
            return if pot.plant.is_some() { BlockUse::Used(Outcome::default()) } else { BlockUse::TryEmptyHand };
        };
        let grows = block.zip(pot.soil_block()).filter(|(plant, soil)| pottable::grows_on(*plant, *soil));
        let Some((plant, _)) = grows else {
            return BlockUse::TryEmptyHand;
        };
        level.change_end_flower_pot(pos, |pot| pot.plant = Some(plant.name().to_owned()));
        self.finish_level_change(commands, shared);
        self.pot_sound(PLANT_SOUND, pos, 1.0, commands, shared);
        if !self.is_creative() {
            self.shrink_held(slot, held, 1);
        }
        BlockUse::Used(Outcome::default())
    }

    /// `playSound(player, …)`, which the player's own client is left to play.
    fn pot_sound(&mut self, sound: &str, pos: Pos, volume: f32, commands: &Outbox, shared: &mut Shared) {
        let sound = shared.world.levels[self.level].sound_effect(sound_id(sound), pos, volume, 1.0);
        self.apply_effects(commands, vec![sound]);
    }
}

fn overlay(commands: &Outbox, key: &str) {
    send(commands, play::system_chat(&Text::translatable(key, Vec::new()).into_tag(), true));
}

/// `InfusionParticleType`: the particle in the colours of an item.
fn infusion_of(item: u32) -> Vec<u8> {
    let mut particle = Vec::new();
    write_particle_of_item(particle_id(INFUSION) as u32, item, &mut particle);
    particle
}

impl PlayListener {
    /// Whether endermen don't mind this player's look.
    pub(in crate::game) fn veiled(&self) -> bool {
        gear::veiled(self.inventory.item_by_slot(EquipmentSlot::Head), |effect| self.effects.has(effect))
    }
}
