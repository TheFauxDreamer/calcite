use std::sync::LazyLock;

use calcite_data::{Block, registry};
use calcite_world::HeightmapKind;

use super::Level;
use super::block_entities::{Beacon, Data, valid_beacon_effect};
use super::blocks::Pos;
use super::interaction::{Effect, has_tag};

enum Out {
    Sound(&'static str),
    Event(BeaconEvent),
}

const BLOCKS_CHECK_PER_TICK: i32 = 10;
const MAX_LEVELS: i32 = 4;
const LEVELS_FOR_SECONDARY: i32 = 4;
const PULSE_INTERVAL: i64 = 80;
const OPAQUE: u8 = 15;
const BASE_BLOCKS: &str = "minecraft:beacon_base_blocks";
const SOUND_EVENTS: &str = "minecraft:sound_event";
const AMBIENT: &str = "minecraft:block.beacon.ambient";
const ACTIVATE: &str = "minecraft:block.beacon.activate";
const DEACTIVATE: &str = "minecraft:block.beacon.deactivate";
pub const POWER_SELECT: &str = "minecraft:block.beacon.power_select";

static BEDROCK: LazyLock<Block> = LazyLock::new(|| Block::from_name("minecraft:bedrock").expect("a vanilla block"));

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BeaconEvent {
    Powers { pos: Pos, levels: i32, primary: usize, secondary: Option<usize> },
    Constructed { pos: Pos, levels: i32 },
}

pub fn beacon_sound(name: &str) -> u32 {
    registry(SOUND_EVENTS)
        .and_then(|events| events.id_of(name))
        .expect("vanilla has the beacon sounds") as u32
}

fn required_levels(effect: Option<usize>) -> i32 {
    let Some(effect) = effect else {
        return 0;
    };
    super::block_entities::beacon_effect_tier(effect).map_or(i32::MAX, |tier| tier as i32 + 1)
}

pub fn validate_effects(primary: Option<usize>, secondary: Option<usize>, levels: i32) -> bool {
    if secondary.is_some() && levels < LEVELS_FOR_SECONDARY {
        return false;
    }
    let (primary_level, secondary_level) = (required_levels(primary), required_levels(secondary));
    if primary_level > levels || secondary_level > levels {
        return false;
    }
    primary_level < MAX_LEVELS && (secondary_level == 0 || secondary_level >= MAX_LEVELS || primary == secondary)
}

pub fn filter_effect(effect: Option<usize>) -> Option<usize> {
    effect.filter(|&effect| valid_beacon_effect(effect))
}

impl Level {
    pub(in crate::world) fn tick_beacon(&mut self, pos: Pos) {
        let [x, y, z] = pos;
        let last_set_block = self.height(HeightmapKind::WorldSurface, x, z);
        let min_y = self.min_y();
        let game_time = self.game_time();
        let Some(mut beacon) = self.beacon(pos).cloned() else {
            return;
        };
        let check_y = match beacon.last_check_y {
            Some(last) if last >= y => last + 1,
            _ => {
                beacon.checking = false;
                beacon.last_check_y = Some(y - 1);
                y
            }
        };
        let mut last_check_y = beacon.last_check_y.unwrap_or(y - 1);
        for check_y in check_y..check_y + BLOCKS_CHECK_PER_TICK {
            if check_y > last_set_block {
                break;
            }
            let state = self.block([x, check_y, z]);
            if state.block().beacon_beam() {
                beacon.checking = true;
            } else if !beacon.checking || state.light().dampening() >= OPAQUE && state.block() != *BEDROCK {
                beacon.checking = false;
                last_check_y = last_set_block;
                break;
            }
            last_check_y += 1;
        }
        let previous_levels = beacon.levels;
        let mut events = Vec::new();
        if game_time % PULSE_INTERVAL == 0 {
            if beacon.beam {
                beacon.levels = self.beacon_base(x, y, z);
            }
            if beacon.levels > 0 && beacon.beam {
                if let Some(primary) = beacon.primary {
                    events.push(Out::Event(BeaconEvent::Powers {
                        pos,
                        levels: beacon.levels,
                        primary,
                        secondary: beacon.secondary,
                    }));
                }
                events.push(Out::Sound(AMBIENT));
            }
        }
        if last_check_y >= last_set_block {
            last_check_y = min_y - 1;
            let was_active = previous_levels > 0;
            beacon.beam = beacon.checking;
            let is_active = beacon.levels > 0;
            if !was_active && is_active {
                events.push(Out::Sound(ACTIVATE));
                events.push(Out::Event(BeaconEvent::Constructed { pos, levels: beacon.levels }));
            } else if was_active && !is_active {
                events.push(Out::Sound(DEACTIVATE));
            }
        }
        beacon.last_check_y = Some(last_check_y);
        if let Some(stored) = self.beacon_mut(pos) {
            *stored = beacon;
        }
        for event in events {
            match event {
                Out::Sound(name) => self.play_sound(beacon_sound(name), pos, 1.0, 1.0),
                Out::Event(event) => self.queue_effect(Effect::Beacon(event)),
            }
        }
    }

    fn beacon_base(&self, x: i32, y: i32, z: i32) -> i32 {
        let mut levels = 0;
        for step in 1..=MAX_LEVELS {
            let layer = y - step;
            if layer < self.min_y() {
                break;
            }
            let complete = (x - step..=x + step)
                .all(|layer_x| (z - step..=z + step).all(|layer_z| has_tag(self.block([layer_x, layer, layer_z]), BASE_BLOCKS)));
            if !complete {
                break;
            }
            levels = step;
        }
        levels
    }

    pub fn beacon(&self, pos: Pos) -> Option<&Beacon> {
        match &self.block_entity(pos)?.data {
            Data::Beacon(beacon) => Some(beacon),
            _ => None,
        }
    }

    pub fn beacon_mut(&mut self, pos: Pos) -> Option<&mut Beacon> {
        match &mut self.block_entity_mut(pos)?.data {
            Data::Beacon(beacon) => Some(beacon),
            _ => None,
        }
    }

    pub fn beacon_removed(&mut self, pos: Pos) {
        self.play_sound(beacon_sound(DEACTIVATE), pos, 1.0, 1.0);
    }
}
