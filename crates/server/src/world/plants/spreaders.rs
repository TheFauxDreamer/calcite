use std::sync::LazyLock;

use calcite_data::{Block, BlockState, BonemealRule};
use calcite_random::RandomSource;
use calcite_worldgen::feature::defs::FeatureId;
use calcite_worldgen::feature::{FeatureLevel, LevelReader, bone_meal_features, huge_mushroom_radius, named_feature, place_feature, placed_feature};

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_ALL, named};
use super::super::tags::block_tag;

const GRASS_ATTEMPTS: i32 = 128;
const ATTEMPTS_PER_STEP: i32 = 16;
const TALL_GRASS_CHANCE: f32 = 0.1;
const FLOWER_CHANCE: f32 = 0.125;
const MUSHROOM_CHANCE: f64 = 0.4;
const MUSHROOM_BASE_HEIGHT: i32 = 4;
const NYLIUM: &str = "minecraft:nylium";

static SHORT_GRASS: LazyLock<Block> = LazyLock::new(|| named("minecraft:short_grass"));
static WARPED_NYLIUM: LazyLock<Block> = LazyLock::new(|| named("minecraft:warped_nylium"));
static CRIMSON_NYLIUM: LazyLock<Block> = LazyLock::new(|| named("minecraft:crimson_nylium"));

fn spread(random: &mut impl RandomSource) -> i32 {
    random.next_int_bounded(3) - 1
}

fn above([x, y, z]: Pos) -> Pos {
    [x, y + 1, z]
}

fn feature_of(state: BlockState) -> Option<FeatureId> {
    named_feature(state.block().random_tick_name())
}

impl Level {
    pub(super) fn grow_grass(&mut self, grass: BlockState, pos: Pos) {
        'attempts: for attempt in 0..GRASS_ATTEMPTS {
            let mut test = above(pos);
            for _ in 0..attempt / ATTEMPTS_PER_STEP {
                let dx = spread(&mut self.random);
                let dy = spread(&mut self.random) * self.random.next_int_bounded(3) / 2;
                let dz = spread(&mut self.random);
                test = [test[0] + dx, test[1] + dy, test[2] + dz];
                if self.stops_bonemeal_spread(grass, test) {
                    continue 'attempts;
                }
            }
            self.grass_bonemeal_effect(grass, test);
        }
    }

    fn stops_bonemeal_spread(&self, grass: BlockState, [x, y, z]: Pos) -> bool {
        self.block([x, y - 1, z]).block() != grass.block() || LevelReader::collision_shape_full_block(self, self.block([x, y, z]), [x, y, z])
    }

    fn grass_bonemeal_effect(&mut self, grass: BlockState, test: Pos) {
        let current = self.block(test);
        if current.block() == *SHORT_GRASS
            && self.random.next_float() < TALL_GRASS_CHANCE
            && self.valid_bonemeal_target(BonemealRule::TallGrass, current, test).unwrap_or(false)
        {
            self.perform_bonemeal(BonemealRule::TallGrass, current, test);
        }
        if !current.is_air() || !self.is_inside_build_height(test[1]) {
            return;
        }
        if self.random.next_float() < FLOWER_CHANCE {
            let features = self.biome_at(test).map_or(&[][..], bone_meal_features);
            if features.is_empty() {
                return;
            }
            let feature = features[self.random.next_int_bounded(features.len() as i32) as usize];
            self.place_configured(feature, test);
        } else if let Some(placed) = placed_feature(grass.block().random_tick_name()) {
            self.grow_feature(|level, random| place_feature(level, random, placed, test));
        }
    }

    pub(in crate::world) fn place_configured(&mut self, feature: FeatureId, origin: Pos) -> bool {
        self.grow_feature(|level, random| level.place_feature(random, feature, origin))
    }

    pub(super) fn mushroom_can_grow(&self, state: BlockState, [_, y, _]: Pos) -> bool {
        feature_of(state)
            .and_then(huge_mushroom_radius)
            .is_some_and(|radius| self.is_inside_build_height(y + MUSHROOM_BASE_HEIGHT + radius))
    }

    pub(super) fn mushroom_succeeds(&mut self) -> bool {
        f64::from(self.random.next_float()) < MUSHROOM_CHANCE
    }

    pub(super) fn grow_mushroom(&mut self, state: BlockState, pos: Pos) {
        let Some(feature) = feature_of(state) else {
            return;
        };
        let left = self.block(pos).fluid_block();
        self.set_block(pos, left, UPDATE_ALL);
        if !self.place_configured(feature, pos) {
            self.set_block(pos, state, UPDATE_ALL);
        }
    }

    pub(super) fn open_above(&self, pos: Pos) -> bool {
        let above = above(pos);
        self.block(above).is_air() && self.is_inside_build_height(above[1])
    }

    pub(super) fn feature_placer_can_grow(&self, pos: Pos) -> bool {
        self.block(above(pos)).is_air()
    }

    pub(super) fn place_from_above(&mut self, state: BlockState, pos: Pos) {
        let above = above(pos);
        if state.block().bonemeal_rule() == BonemealRule::Nylium && !self.is_inside_build_height(above[1]) {
            return;
        }
        if let Some(feature) = feature_of(state) {
            self.place_configured(feature, above);
        }
    }

    pub(super) fn netherrack_can_grow(&self, pos: Pos) -> bool {
        self.block(above(pos)).light().propagates_skylight_down() && self.any_nylium_around(pos)
    }

    fn any_nylium_around(&self, [x, y, z]: Pos) -> bool {
        let nylium = block_tag(NYLIUM);
        (x - 1..=x + 1).any(|x| (y - 1..=y + 1).any(|y| (z - 1..=z + 1).any(|z| nylium.contains(self.block([x, y, z])))))
    }

    fn nylium_around(&self, [x, y, z]: Pos) -> (bool, bool) {
        let nylium = block_tag(NYLIUM);
        let mut found = (false, false);
        for at in (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).flat_map(move |y| (z - 1..=z + 1).map(move |z| [x, y, z]))) {
            let state = self.block(at);
            if !nylium.contains(state) {
                continue;
            }
            if state.block() == *WARPED_NYLIUM {
                found.0 = true;
            } else if state.block() == *CRIMSON_NYLIUM {
                found.1 = true;
            }
        }
        found
    }

    pub(super) fn spread_nylium(&mut self, pos: Pos) {
        let grown = match self.nylium_around(pos) {
            (true, true) => {
                if self.random.next_boolean() {
                    *WARPED_NYLIUM
                } else {
                    *CRIMSON_NYLIUM
                }
            }
            (true, false) => *WARPED_NYLIUM,
            (false, true) => *CRIMSON_NYLIUM,
            (false, false) => return,
        };
        self.set_block(pos, grown.default_state(), UPDATE_ALL);
    }
}

impl Level {
    pub(super) fn fungus_can_grow(&self, state: BlockState, [x, y, z]: Pos) -> bool {
        state.block().fungus_base().is_some_and(|base| self.block([x, y - 1, z]).block() == base) && self.is_inside_build_height(y + 1)
    }

    pub(super) fn grow_fungus(&mut self, state: BlockState, pos: Pos) {
        if let Some(feature) = feature_of(state) {
            self.place_configured(feature, pos);
        }
    }
}
