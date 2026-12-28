//! Bone meal, and the ageing it shares with random ticks.

use calcite_data::{BetterEndBlock, Block, BlockState, Direction};
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::feature::traits::can_be_replaced;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL, UPDATE_CLIENTS};
use super::super::super::drops::center;
use super::super::super::interaction::{facing, has_tag, is_true, value, with, with_bool};
use super::{above, below, block, is, one, state as named_state};

const AGE: &str = "age";
const RIPE: i32 = 3;
const CAVE_PUMPKIN: &str = "betterend:cave_pumpkin";
const SMALL: &str = "small";
const ROTATION: &str = "rotation";
const SAPLING_ODDS: f32 = 0.45;
const AMARANITA_CHANCE: i32 = 8;
const JELLYSHROOM_CHANCE: i32 = 16;
const UNDERWATER_CHANCE: i32 = 4;
/// Plants of a class that takes bone meal which say no to it themselves.
const REFUSES_BONE_MEAL: [&str; 8] = [
    "betterend:bolux_mushroom",
    "betterend:bubble_coral",
    "betterend:bulb_vine",
    "betterend:end_lily",
    "betterend:hydralux",
    "betterend:large_amaranita_mushroom",
    "betterend:pond_anemone",
    "betterend:tenanea_flowers",
];

pub(super) fn age(state: BlockState) -> i32 {
    value(state, AGE).and_then(|age| age.parse().ok()).unwrap_or(0)
}

pub(super) fn aged(state: BlockState, age: i32) -> BlockState {
    with(state, AGE, &age.to_string())
}

impl Level {
    /// `isValidBonemealTarget`.
    pub(in crate::world) fn end_plant_takes_bone_meal(&self, class: BetterEndBlock, state: BlockState, pos: Pos) -> bool {
        use BetterEndBlock as Class;
        if REFUSES_BONE_MEAL.contains(&state.block().name()) {
            return false;
        }
        match class {
            Class::AbstractVineBlock => self.vine_can_grow(state.block(), pos, None),
            Class::CrystalMossCoverBlock => self.glow_lichen_can_spread(state, pos),
            Class::PottableCropBlock => age(state) < RIPE,
            Class::SmallAmaranitaBlock => has_tag(self.block(below(pos)), "wunder:surfaces/end/stones") && self.is_empty_block(above(pos)),
            Class::SmallJellyshroomBlock => facing(state) == Some(Direction::Up) && has_tag(self.block(below(pos)), "minecraft:nylium"),
            Class::TwistedUmbrellaMossBlock => self.is_empty_block(above(pos)),
            Class::UmbrellaMossBlock => can_survive(named_state("betterend:umbrella_moss_tall"), self, pos) && self.is_empty_block(above(pos)),
            _ => true,
        }
    }

    /// `isBonemealSuccess`, where it is not the same question again.
    pub(in crate::world) fn end_plant_answers_bone_meal(&mut self, class: BetterEndBlock) -> bool {
        match class {
            BetterEndBlock::FeatureSaplingBlock => self.random.next_float() < SAPLING_ODDS,
            BetterEndBlock::SmallAmaranitaBlock => self.random.next_int_bounded(AMARANITA_CHANCE) == 0,
            BetterEndBlock::SmallJellyshroomBlock => self.random.next_int_bounded(JELLYSHROOM_CHANCE) == 0,
            _ => true,
        }
    }

    /// `performBonemeal`.
    pub(in crate::world) fn end_plant_grows(&mut self, class: BetterEndBlock, state: BlockState, pos: Pos) {
        use BetterEndBlock as Class;
        match class {
            Class::AbstractVineBlock => self.grow_vine(state.block(), pos),
            Class::BaseDoublePlantBlock | Class::BasePlantBlock | Class::UnderwaterPlantBlock => self.loose_item(center(pos), one(state.block())),
            Class::TwistedUmbrellaMossTallBlock => self.loose_item(center(pos), one(block("betterend:twisted_umbrella_moss"))),
            Class::UmbrellaMossTallBlock => self.loose_item(center(pos), one(block("betterend:umbrella_moss"))),
            Class::BasePlantWithAgeBlock => self.age_plant(state, pos),
            Class::UnderwaterPlantWithAgeBlock => {
                if self.random.next_int_bounded(UNDERWATER_CHANCE) == 0 {
                    self.age_plant(state, pos);
                }
            }
            Class::CavePumpkinVineBlock => self.grow_cave_pumpkin(state, pos),
            Class::CrystalMossCoverBlock => self.spread_glow_lichen(state, pos),
            Class::PottableCropBlock => {
                if age(state) < RIPE {
                    self.set_block(pos, aged(state, age(state) + 1), UPDATE_ALL);
                }
            }
            Class::TwistedUmbrellaMossBlock => self.grow_umbrella_moss("betterend:twisted_umbrella_moss_tall", pos),
            Class::UmbrellaMossBlock => self.grow_umbrella_moss("betterend:umbrella_moss_tall", pos),
            Class::FeatureSaplingBlock => self.advance_end_sapling(state, pos),
            Class::SmallAmaranitaBlock | Class::SmallJellyshroomBlock => self.grow_end_feature(state, pos),
            _ => {}
        }
    }

    fn age_plant(&mut self, state: BlockState, pos: Pos) {
        if age(state) < RIPE {
            self.set_block(pos, aged(state, age(state) + 1), UPDATE_ALL);
        } else {
            self.grow_adult(state, pos);
        }
    }

    /// `FeatureSaplingBlock.advanceTree`.
    fn advance_end_sapling(&mut self, state: BlockState, pos: Pos) {
        const STAGE: &str = "stage";
        const UPDATE_INVISIBLE: u32 = super::super::super::blocks::UPDATE_INVISIBLE;
        if value(state, STAGE) == Some("0") {
            self.set_block(pos, with(state, STAGE, "1"), UPDATE_INVISIBLE);
        } else {
            self.grow_end_feature(state, pos);
        }
    }

    /// The hanging pumpkin under its vine: a small one first, then a ripe one.
    fn grow_cave_pumpkin(&mut self, state: BlockState, pos: Pos) {
        let under = self.block(below(pos));
        if !can_be_replaced(under) && !(is(under, CAVE_PUMPKIN) && is_true(under, SMALL)) {
            return;
        }
        let age = age(state);
        if age < RIPE {
            self.set_block(pos, aged(state, age + 1), UPDATE_ALL);
        }
        if age >= RIPE - 1 {
            self.set_block(below(pos), with_bool(named_state(CAVE_PUMPKIN), SMALL, age < RIPE), UPDATE_ALL);
        }
    }

    fn grow_umbrella_moss(&mut self, tall: &str, pos: Pos) {
        let rotation = self.random.next_int_bounded(4);
        let tall = with(named_state(tall), ROTATION, &rotation.to_string());
        self.place_grown(&[(pos, tall), (above(pos), with_bool(tall, "top", true))]);
    }

    /// `AbstractVineBlock.canGrow`; without a bottom it is looked for.
    pub(super) fn vine_can_grow(&self, vine: Block, pos: Pos, bottom: Option<Pos>) -> bool {
        let [longest, space, _] = vine.vine_growth().expect("a vine has its growth numbers");
        let own = |at: Pos| self.block(at).block() == vine;
        let bottom = bottom.unwrap_or_else(|| {
            let mut bottom = pos;
            while own(bottom) {
                bottom = below(bottom);
            }
            bottom
        });
        if (0..=space).any(|under| !self.block([bottom[0], bottom[1] - under, bottom[2]]).is_air()) {
            return false;
        }
        let mut top = pos;
        while own(top) {
            top = above(top);
        }
        top[1] - bottom[1] <= longest
    }

    /// `AbstractVineBlock.grow`.
    pub(super) fn grow_vine(&mut self, vine: Block, pos: Pos) {
        let shape = if self.block(above(pos)).block() == vine { "middle" } else { "top" };
        self.set_block(pos, with(vine.default_state(), "shape", shape), super::WITHOUT_UPDATE);
        let mut end = pos;
        while self.block(end).block() == vine {
            end = below(end);
        }
        self.set_block(end, vine.default_state(), UPDATE_ALL);
    }

    /// `GrowthPlacer`: every block first, then the neighbours of each hear of it.
    pub(super) fn place_grown(&mut self, blocks: &[(Pos, BlockState)]) {
        for &(pos, state) in blocks {
            self.set_block(pos, state, super::WITHOUT_UPDATE);
        }
        self.notify_grown(blocks.iter().map(|&(pos, _)| pos));
    }

    pub(super) fn notify_grown(&mut self, placed: impl Iterator<Item = Pos>) {
        for pos in placed {
            let state = self.block(pos);
            self.update_neighbors_at(pos, state.block());
            self.update_neighbour_shapes(state, pos, UPDATE_CLIENTS, super::super::super::blocks::UPDATE_LIMIT);
        }
    }

    /// The features plants grow into, which are placed once the mod's features are.
    pub(super) fn grow_end_feature(&mut self, _state: BlockState, _pos: Pos) {}
}
