use calcite_data::{RedstoneRule, BlockState, Direction};

use super::super::Level;
use calcite_items::ItemStack;

use super::super::block_entities::{jukebox_output, type_name};
use super::super::blocks::{Pos, chest_blocked, chest_is_first, chest_partner};
use super::super::interaction::is_true;

const CHESTS: [&str; 2] = ["minecraft:chest", "minecraft:trapped_chest"];
const CONTAINERS: [&str; 12] = [
    "minecraft:decorated_pot",
    "minecraft:barrel",
    "minecraft:shulker_box",
    "minecraft:dispenser",
    "minecraft:dropper",
    "minecraft:hopper",
    "minecraft:furnace",
    "minecraft:blast_furnace",
    "minecraft:smoker",
    "minecraft:brewing_stand",
    "bclib:furnace",
    "betterend:end_stone_smelter",
];
const JUKEBOX: &str = "minecraft:jukebox";
const CHISELED_BOOKSHELF: &str = "minecraft:chiseled_bookshelf";
const SHELF: &str = "minecraft:shelf";
const COMMAND_BLOCK: &str = "minecraft:command_block";
const CONTAINER_STACK_LIMIT: i32 = 99;
const LECTERN: &str = "minecraft:lectern";
const CREAKING_HEART: &str = "minecraft:creaking_heart";
const CRAFTER: &str = "minecraft:crafter";
const HAS_BOOK: &str = "has_book";
const LIT: &str = "lit";
const MAX_SIGNAL: i32 = 15;

impl Level {
    pub(super) fn analog_output_signal(&self, state: BlockState, pos: Pos, direction: Direction) -> i32 {
        if state.block().redstone_rule() == RedstoneRule::SculkSensor {
            return self.sculk_sensor_output(state, pos);
        }
        if state.block().redstone_rule() == RedstoneRule::DetectorRail {
            return self.detector_signal(state, pos);
        }
        if state.block().redstone_rule() == RedstoneRule::CopperBulb {
            return if is_true(self.block(pos), LIT) { MAX_SIGNAL } else { 0 };
        }
        if let Some(signal) = state.analog_output() {
            return signal;
        }
        let Some(kind) = state.block_entity_type().map(type_name) else {
            return 0;
        };
        if CHESTS.contains(&kind) {
            return self.chest_signal(state, pos);
        }
        if CONTAINERS.contains(&kind) {
            return signal_from(&self.containers_at(&[pos]));
        }
        if kind == CRAFTER {
            return self.crafter(pos).map_or(0, |crafter| crafter.redstone_signal());
        }
        if kind == JUKEBOX {
            return jukebox_output(self.jukebox_record(pos));
        }
        if kind == COMMAND_BLOCK {
            return self.command_block_signal(pos);
        }
        if kind == SHELF {
            return self.shelf_signal(state, pos, direction);
        }
        if kind == CHISELED_BOOKSHELF {
            return self.bookshelf_signal(pos);
        }
        if kind == CREAKING_HEART {
            return self.creaking_heart_output(state, pos);
        }
        if kind == LECTERN {
            return self.lectern(pos).filter(|_| is_true(state, HAS_BOOK)).map_or(0, |lectern| lectern.redstone_signal());
        }
        0
    }

    fn chest_signal(&self, state: BlockState, pos: Pos) -> i32 {
        let positions = self.chest_signal_containers(state, pos);
        let containers = self.containers_at(&positions);
        if containers.len() < positions.len() {
            return signal_from(&self.containers_at(&[pos]));
        }
        signal_from(&containers)
    }

    pub(super) fn unpack_analog_containers(&mut self, state: BlockState, pos: Pos) {
        let Some(kind) = state.block_entity_type().map(type_name) else {
            return;
        };
        let positions = if CHESTS.contains(&kind) {
            self.chest_signal_containers(state, pos)
        } else if CONTAINERS.contains(&kind) || kind == CRAFTER {
            vec![pos]
        } else {
            Vec::new()
        };
        for container in positions {
            self.unpack_loot(container, None);
        }
    }

    fn chest_signal_containers(&self, state: BlockState, pos: Pos) -> Vec<Pos> {
        if chest_blocked(self, pos) {
            return Vec::new();
        }
        match chest_partner(self, state, pos) {
            Some(partner) if chest_blocked(self, partner) => Vec::new(),
            Some(partner) if chest_is_first(state) => vec![pos, partner],
            Some(partner) => vec![partner, pos],
            None => vec![pos],
        }
    }

    fn containers_at(&self, positions: &[Pos]) -> Vec<&[Option<ItemStack>]> {
        positions.iter().filter_map(|&pos| self.container_items(pos)).collect()
    }
}

pub fn signal_from(containers: &[&[Option<ItemStack>]]) -> i32 {
    let size: usize = containers.iter().map(|items| items.len()).sum();
    if size == 0 {
        return 0;
    }
    let mut total = 0.0f32;
    for stack in containers.iter().flat_map(|items| items.iter().flatten()) {
        if stack.count > 0 {
            total += stack.count as f32 / CONTAINER_STACK_LIMIT.min(stack.max_stack_size()) as f32;
        }
    }
    total /= size as f32;
    lerp_discrete(total, 0, MAX_SIGNAL)
}

fn lerp_discrete(alpha: f32, from: i32, to: i32) -> i32 {
    let delta = to - from;
    from + (alpha * (delta - 1) as f32).floor() as i32 + i32::from(alpha > 0.0)
}
