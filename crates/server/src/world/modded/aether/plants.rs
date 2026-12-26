//! `AetherGrassBlock`, `EnchantedAetherGrassBlock` and `BerryBushStemBlock`.

use std::sync::LazyLock;

use calcite_data::{Block, BlockState};
use calcite_random::RandomSource;
use calcite_worldgen::feature::{LevelReader, bone_meal_features, place_feature, placed_feature};

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::with_bool;
use super::{block, turned_into};
use crate::world::sky::LightReader;

pub const BERRY_BUSH: &str = "aether:berry_bush";
pub const BERRY_BUSH_STEM: &str = "aether:berry_bush_stem";
const AETHER_GRASS: &str = "aether:aether_grass_block";
const GRASS_BONEMEAL: &str = "aether:aether_grass_bonemeal";
const ENCHANTED_GRASS_BONEMEAL: &str = "aether:enchanted_aether_grass_bonemeal";
const SNOWY: &str = "snowy";
const SNOW: &str = "minecraft:snow";
const LOADED_RANGE: i32 = 3;
const LIGHT: i32 = 9;
const SPREADS: usize = 4;
const RIPENING_ODDS: i32 = 60;
const STEM_BONEMEAL_ODDS: f64 = 0.45;
const BONEMEAL_ATTEMPTS: i32 = 128;
const ATTEMPTS_PER_STEP: i32 = 16;
const FLOWER_ODDS: i32 = 8;

static AETHER_DIRT: LazyLock<Block> = LazyLock::new(|| block("aether:aether_dirt"));

impl Level {
    fn area_loaded(&self, pos: Pos) -> bool {
        self.has_chunks_at(pos.map(|axis| axis - LOADED_RANGE), pos.map(|axis| axis + LOADED_RANGE))
    }

    pub(in crate::world) fn aether_grass_random_tick(&mut self, state: BlockState, pos: Pos) {
        if self.enchanted_aether_grass_random_tick(state, pos) || !self.area_loaded(pos) {
            return;
        }
        let [x, y, z] = pos;
        if self.max_local_raw_brightness([x, y + 1, z]) < LIGHT {
            return;
        }
        let spread = block(AETHER_GRASS).default_state();
        for _ in 0..SPREADS {
            let target = [
                x + self.random.next_int_bounded(3) - 1,
                y + self.random.next_int_bounded(5) - 3,
                z + self.random.next_int_bounded(3) - 1,
            ];
            if self.block(target).block() == *AETHER_DIRT && self.can_propagate(spread, target) {
                let snowy = self.block([target[0], target[1] + 1, target[2]]).block().name() == SNOW;
                self.set_block(target, with_bool(spread, SNOWY, snowy), UPDATE_ALL);
            }
        }
    }

    /// Turns grass that cannot live here into dirt, and says whether it could not.
    pub(in crate::world) fn enchanted_aether_grass_random_tick(&mut self, state: BlockState, pos: Pos) -> bool {
        if self.can_stay_alive(state, pos) {
            return false;
        }
        if self.area_loaded(pos) {
            self.set_block(pos, AETHER_DIRT.default_state(), UPDATE_ALL);
        }
        true
    }

    /// `AetherGrassBlock.performBonemeal`: vanilla's, with The Aether's plants and one chance in eight of a flower.
    pub(in crate::world) fn grow_aether_grass(&mut self, grass: BlockState, [x, y, z]: Pos) {
        let plants = placed_feature(if grass.block().name() == AETHER_GRASS { GRASS_BONEMEAL } else { ENCHANTED_GRASS_BONEMEAL });
        'attempts: for attempt in 0..BONEMEAL_ATTEMPTS {
            let mut test = [x, y + 1, z];
            for _ in 0..attempt / ATTEMPTS_PER_STEP {
                let dx = self.random.next_int_bounded(3) - 1;
                let dy = (self.random.next_int_bounded(3) - 1) * self.random.next_int_bounded(3) / 2;
                let dz = self.random.next_int_bounded(3) - 1;
                test = [test[0] + dx, test[1] + dy, test[2] + dz];
                let below = self.block([test[0], test[1] - 1, test[2]]);
                if below.block() != grass.block() || LevelReader::collision_shape_full_block(self, self.block(test), test) {
                    continue 'attempts;
                }
            }
            if !self.block(test).is_air() {
                continue;
            }
            if self.random.next_int_bounded(FLOWER_ODDS) == 0 {
                let features = self.biome_at(test).map_or(&[][..], bone_meal_features);
                if !features.is_empty() {
                    let feature = features[self.random.next_int_bounded(features.len() as i32) as usize];
                    self.place_configured(feature, test);
                }
            } else if let Some(plants) = plants {
                self.grow_feature(|level, random| place_feature(level, random, plants, test));
            }
        }
    }

    pub(in crate::world) fn berry_bush_stem_random_tick(&mut self, state: BlockState, pos: Pos) {
        let [x, y, z] = pos;
        if self.raw_brightness([x, y + 1, z], 0) >= LIGHT && self.random.next_int_bounded(RIPENING_ODDS) == 0 {
            self.ripen_berry_bush(state, pos);
        }
    }

    pub(in crate::world) fn ripen_berry_bush(&mut self, state: BlockState, pos: Pos) {
        self.set_block(pos, turned_into(BERRY_BUSH, state), UPDATE_ALL);
    }

    pub(in crate::world) fn berry_bush_stem_takes_bonemeal(&mut self) -> bool {
        f64::from(self.random.next_float()) <= STEM_BONEMEAL_ODDS
    }
}
