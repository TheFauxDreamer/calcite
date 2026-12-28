//! Random ticks, and the ticks blocks ask for.

use calcite_data::env_ids::WATER_EVAPORATES;
use calcite_data::{BetterEndBlock, Block, BlockState, Direction};
use calcite_lighting::LightLayer;
use calcite_random::RandomSource;
use calcite_worldgen::feature::survive::can_survive;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::drops::center;
use super::super::super::interaction::{Effect, ParticleEffect, facing, has_tag, is_true, value, with, with_bool};
use super::aging::{age, aged};
use super::{WITHOUT_UPDATE, above, below, block, is, state as named_state};

const FACING: &str = "facing";
const SHAPE: &str = "shape";
const WATERLOGGED: &str = "waterlogged";
const ACTIVE: &str = "active";
const NATURAL: &str = "natural";
const WATER: &str = "minecraft:water";
const EMERALD_ICE: &str = "betterend:emerald_ice";
const SULPHUR_CRYSTAL: &str = "betterend:sulphur_crystal";
const VENT_BUBBLES: &str = "betterend:vent_bubble_column";
const GROW_CHANCE: i32 = 8;
const SLOW_CHANCE: i32 = 16;
const SHARD_CHANCE: i32 = 20;
const RIPEST_CRYSTAL: i32 = 2;
const FULL_FLUID: u8 = 8;
const ICE_MELT_LIGHT: i32 = 11;
const FREEZE_REACH: i32 = 2;
const SNOWFLAKES: i32 = 20;
const VENT_BUBBLES_DELAY: i32 = 5;
const CACTUS_LENGTH: i32 = 12;
const CACTUS_BEND: i32 = 2;
/// `BlocksHelper.HORIZONTAL`.
const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];
/// `TripleShape`, thinnest first.
const SHAPES: [&str; 3] = ["top", "middle", "bottom"];

impl Level {
    /// `BlocksHelper.randomDirection`.
    fn any_direction(&mut self) -> Direction {
        Direction::ALL[self.random.next_int_bounded(6) as usize]
    }

    pub(in crate::world) fn better_end_random_tick(&mut self, class: BetterEndBlock, state: BlockState, pos: Pos) {
        use BetterEndBlock as Class;
        match class {
            Class::AbstractVineBlock => {
                let [_, _, chance] = state.block().vine_growth().expect("a vine has its growth numbers");
                if chance > 0 && self.random.next_int_bounded(chance) == 0 && self.vine_can_grow(state.block(), pos, Some(below(pos))) {
                    self.grow_vine(state.block(), pos);
                }
            }
            Class::BasePlantWithAgeBlock => {
                if self.random.next_int_bounded(GROW_CHANCE) == 0 {
                    let class = if is(state, "betterend:cave_pumpkin_seed") { Class::CavePumpkinVineBlock } else { class };
                    self.end_plant_grows(class, state, pos);
                }
            }
            Class::UnderwaterPlantWithAgeBlock => self.end_plant_grows(class, state, pos),
            Class::PottableCropBlock => {
                if self.end_plant_takes_bone_meal(class, state, pos) && self.random.next_int_bounded(GROW_CHANCE) == 0 {
                    self.end_plant_grows(class, state, pos);
                }
            }
            Class::FeatureSaplingBlock => {
                if self.random.next_int_bounded(SLOW_CHANCE) == 0 {
                    self.end_plant_grows(class, state, pos);
                }
            }
            Class::BaseTerrainBlock => self.end_terrain_tick(state, pos),
            Class::CaveMossBlock => self.cave_moss_tick(state, pos),
            Class::MossyDragonBoneBlock => self.mossy_stone_tick(state, pos, "minecraft:bone_block"),
            Class::MossyObsidian => self.mossy_stone_tick(state, pos, "minecraft:obsidian"),
            Class::AncientEmeraldIceBlock => self.ancient_ice_tick(pos),
            Class::EmeraldIceBlock => self.emerald_ice_tick(state, pos),
            Class::BrimstoneBlock => self.brimstone_tick(state, pos),
            Class::BuddingSmaragdantCrystalBlock => self.budding_crystal_tick(pos),
            Class::NeonCactusPlantBlock => self.neon_cactus_random_tick(state, pos),
            Class::UmbrellaTreeClusterEmptyBlock => {
                if is_true(state, NATURAL) && self.random.next_int_bounded(SLOW_CHANCE) == 0 {
                    self.set_block(pos, with_bool(named_state("betterend:umbrella_tree_cluster"), NATURAL, true), UPDATE_ALL);
                }
            }
            _ => {}
        }
    }

    /// The scheduled ticks: a vent's bubbles, and plants that lost their hold.
    pub(in crate::world) fn better_end_tick(&mut self, class: BetterEndBlock, state: BlockState, pos: Pos) {
        if class == BetterEndBlock::HydrothermalVentBlock {
            self.vent_tick(pos);
        } else if !can_survive(state, self, pos) {
            self.destroy_block(pos, true, super::super::super::blocks::UPDATE_LIMIT);
        }
    }

    /// `HydrothermalVentBlock.tick`.
    pub(super) fn vent_tick(&mut self, pos: Pos) {
        let over = above(pos);
        if is(self.block(over), WATER) {
            let bubbles = block(VENT_BUBBLES);
            self.set_block(over, bubbles.default_state(), WITHOUT_UPDATE);
            self.schedule_tick(over, bubbles, VENT_BUBBLES_DELAY);
        }
    }

    fn snowflakes(&mut self, pos: Pos) {
        self.queue_effect(Effect::Particle(ParticleEffect {
            kind: calcite_data::particle_id("betterend:snowflake"),
            position: center(pos),
            spread: [0.5; 3],
            speed: 0.0,
            count: SNOWFLAKES,
        }));
    }

    fn freeze(&mut self, pos: Pos, ice: &str) {
        self.set_block(pos, named_state(ice), UPDATE_ALL);
        self.snowflakes(pos);
    }

    /// `AncientEmeraldIceBlock.randomTick`: water near it freezes, and emerald ice beside it packs.
    fn ancient_ice_tick(&mut self, pos: Pos) {
        let beside = self.any_direction().relative(pos);
        if self.random.next_boolean() {
            let mut near = pos;
            for axis in &mut near {
                *axis += self.between(-FREEZE_REACH, FREEZE_REACH);
            }
            if is(self.block(near), WATER) {
                self.freeze(near, EMERALD_ICE);
            }
        }
        let state = self.block(beside);
        if is(state, WATER) {
            self.freeze(beside, EMERALD_ICE);
        } else if is(state, EMERALD_ICE) {
            self.freeze(beside, "betterend:dense_emerald_ice");
        }
    }

    /// `EmeraldIceBlock.randomTick`.
    fn emerald_ice_tick(&mut self, state: BlockState, pos: Pos) {
        if self.brightness(LightLayer::Block, pos) <= ICE_MELT_LIGHT - i32::from(state.light().dampening()) {
            return;
        }
        if self.block_flag(WATER_EVAPORATES, pos) {
            self.remove_block(pos);
            return;
        }
        let water = named_state(WATER);
        self.set_block(pos, water, UPDATE_ALL);
        self.neighbor_changed_at(pos, water.block(), None);
    }

    /// `EmeraldIceBlock.playerDestroy`, without Silk Touch.
    pub fn melt_broken_emerald_ice(&mut self, pos: Pos) {
        if self.block_flag(WATER_EVAPORATES, pos) {
            self.remove_block(pos);
            return;
        }
        let under = self.block(below(pos));
        if under.is_solid() || under.is_liquid_block() {
            self.set_block(pos, named_state(WATER), UPDATE_ALL);
        }
    }

    /// `BrimstoneBlock.randomTick`: wet brimstone grows sulphur crystals.
    fn brimstone_tick(&mut self, state: BlockState, pos: Pos) {
        let wet = Direction::ALL.into_iter().any(|direction| self.water_source_at(direction.relative(pos)));
        if is_true(state, ACTIVE) != wet {
            self.set_block(pos, with_bool(state.block().default_state(), ACTIVE, wet), UPDATE_ALL);
            return;
        }
        if !wet || self.random.next_int_bounded(SLOW_CHANCE) != 0 {
            return;
        }
        let direction = self.any_direction();
        let side = direction.relative(pos);
        let beside = self.block(side);
        if is(beside, SULPHUR_CRYSTAL) {
            if age(beside) < RIPEST_CRYSTAL && is_true(beside, WATERLOGGED) {
                self.set_block(side, aged(beside, age(beside) + 1), UPDATE_ALL);
            }
        } else if self.water_source_at(side) {
            let crystal = with(named_state(SULPHUR_CRYSTAL), FACING, direction.name());
            self.set_block(side, aged(with_bool(crystal, WATERLOGGED, true), 0), UPDATE_ALL);
        }
    }

    /// `BuddingSmaragdantCrystalBlock.randomTick`.
    fn budding_crystal_tick(&mut self, pos: Pos) {
        let direction = self.any_direction();
        let side = direction.relative(pos);
        let beside = self.block(side);
        if self.random.next_int_bounded(SHARD_CHANCE) != 0 || !(beside.is_air() || is(beside, WATER) && beside.fluid_state().amount() == FULL_FLUID) {
            return;
        }
        let shard = with(named_state("betterend:smaragdant_crystal_shard"), FACING, direction.name());
        self.set_block(side, with_bool(shard, WATERLOGGED, self.water_source_at(side)), UPDATE_ALL);
    }

    /// `NeonCactusPlantBlock.randomTick`: the tip goes on, bends upwards or sends out an arm.
    fn neon_cactus_random_tick(&mut self, state: BlockState, pos: Pos) {
        if !can_survive(state, self, pos) || self.random.next_int_bounded(GROW_CHANCE) > 0 {
            return;
        }
        let cactus = state.block();
        let mut direction = cactus_facing(state);
        if !self.is_empty_block(direction.relative(pos)) {
            return;
        }
        let length = self.cactus_length(state, pos);
        if !(0..CACTUS_LENGTH).contains(&length) {
            return;
        }
        let tip = |facing: Direction| {
            let tip = with(with(state, SHAPE, "top"), "bottom", "empty");
            with(with_bool(tip, WATERLOGGED, false), FACING, facing.name())
        };
        if direction.is_horizontal() {
            if self.cactus_bend(state, pos) > self.random.next_int_bounded(CACTUS_BEND) {
                direction = Direction::Up;
                if !self.block(above(pos)).is_air() {
                    return;
                }
            }
        } else if length > 1 && self.block(direction.opposite().relative(pos)).block() == cactus {
            let side = self.cactus_side(state, pos, direction);
            let at = side.relative(pos);
            if self.is_empty_block(at) {
                self.set_block(at, tip(side), WITHOUT_UPDATE);
            }
        }
        self.set_block(direction.relative(pos), tip(direction), WITHOUT_UPDATE);
        self.thicken_cactus(cactus, direction, pos);
    }

    /// `getSideDirection`: beside the last arm, or anywhere.
    fn cactus_side(&mut self, mut state: BlockState, mut pos: Pos, direction: Direction) -> Direction {
        let cactus = state.block();
        let mut start = direction;
        let mut last = None;
        while state.block() == cactus && !start.is_horizontal() {
            start = cactus_facing(state);
            if last.is_none() {
                last = HORIZONTAL
                    .into_iter()
                    .filter(|side| {
                        let beside = self.block(side.relative(pos));
                        beside.block() == cactus && cactus_facing(beside) == *side
                    })
                    .last();
            }
            pos = direction.relative(pos);
            state = self.block(pos);
        }
        let side = last.map_or_else(|| HORIZONTAL[self.random.next_int_bounded(4) as usize], Direction::clockwise);
        if side.opposite() == start { side.opposite() } else { side }
    }

    /// `getLength`: how far the root is, or -1 where the stem stands on nothing of the End.
    fn cactus_length(&self, state: BlockState, pos: Pos) -> i32 {
        let mut length = 0;
        let mut back = cactus_facing(state).opposite();
        let mut at = pos;
        for _ in 0..CACTUS_LENGTH {
            at = back.relative(at);
            let part = self.block(at);
            if part.block() != state.block() {
                if !has_tag(part, "wunder:surfaces/end/stones") {
                    length = -1;
                }
                break;
            }
            back = cactus_facing(part).opposite();
            length += 1;
        }
        length
    }

    /// `getHorizontal`: how many blocks behind the tip lie flat, short of the bend.
    fn cactus_bend(&self, state: BlockState, pos: Pos) -> i32 {
        let mut count = 0;
        let mut back = cactus_facing(state).opposite();
        let mut at = pos;
        for _ in 0..CACTUS_BEND {
            at = back.relative(at);
            let part = self.block(at);
            if part.block() != state.block() {
                break;
            }
            back = cactus_facing(part).opposite();
            if !back.is_horizontal() {
                break;
            }
            count += 1;
        }
        count
    }

    /// `mutateStem`: the stem behind a new tip grows thicker towards the root.
    fn thicken_cactus(&mut self, cactus: Block, facing: Direction, pos: Pos) {
        let mut back = facing.opposite();
        let mut at = pos;
        for index in 0..CACTUS_LENGTH {
            at = back.relative(at);
            let part = self.block(at);
            if part.block() != cactus {
                return;
            }
            let size = ((index + 2) * 3 / CACTUS_LENGTH) as usize;
            let own = SHAPES.iter().position(|shape| value(part, SHAPE) == Some(shape)).unwrap_or(0);
            back = cactus_facing(part).opposite();
            if own < size {
                self.set_block(at, with(part, SHAPE, SHAPES[size.min(2)]), WITHOUT_UPDATE);
            }
        }
    }
}

fn cactus_facing(state: BlockState) -> Direction {
    facing(state).expect("a neon cactus faces somewhere")
}
