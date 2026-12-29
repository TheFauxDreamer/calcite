use calcite_data::{BlockState, Direction};

use crate::feature::betterend;
use super::{ShapeClass, ShapeLevel, Update};
use crate::feature::blocks::{block, property, tag, with, with_flag};
use crate::feature::traits::FluidKind;

const HEAD_AGES: i32 = 25;
const PITCHER_DOUBLE_AGE: u32 = 3;
const BERRIES: &str = "berries";

pub(super) fn update_shape<L: ShapeLevel + ?Sized>(
    update: &Update,
    level: &mut L,
    class: ShapeClass,
    state: BlockState,
) -> Option<BlockState> {
    let position = update.position;
    let direction = update.direction;
    let neighbor = update.neighbor;
    match class {
        ShapeClass::AttachedStem => attached_stem(state, direction, neighbor),
        ShapeClass::BambooSapling => {
            if !update.survives(level, state) {
                return Some(BlockState::AIR);
            }
            let bamboo = block("minecraft:bamboo");
            (direction == Direction::Up && neighbor.block() == bamboo).then(|| bamboo.default_state())
        }
        ShapeClass::PlantHead => plant_head(update, level, state),
        ShapeClass::PlantBody => plant_body(update, level, state),
        ShapeClass::ChorusPlant => {
            let rooted = |state: BlockState, level: &L| if betterend::on_end_stones(level.block(Direction::Down.relative(position))) { with_flag(state, "down", true) } else { state };
            if !update.survives(level, state) {
                level.schedule_block_tick(position, state.block(), 1);
                return Some(rooted(state, level));
            }
            let connects = neighbor.block() == state.block()
                || neighbor.block() == block("minecraft:chorus_flower")
                || direction == Direction::Down && tag("minecraft:supports_chorus_plant").contains(neighbor.block());
            Some(rooted(with_flag(state, direction.name(), connects), level))
        }
        ShapeClass::ChorusFlower => {
            if direction != Direction::Up && !update.survives(level, state) {
                level.schedule_block_tick(position, state.block(), 1);
            }
            None
        }
        ShapeClass::Frogspawn => (!update.survives(level, state)).then_some(BlockState::AIR),
        ShapeClass::BigDripleaf => {
            if direction == Direction::Down && !update.survives(level, state) {
                return Some(BlockState::AIR);
            }
            update.waterlogged_tick(level, state);
            let stem = block("minecraft:big_dripleaf_stem");
            (direction == Direction::Up && neighbor.block() == state.block()).then(|| stem.with_properties_of(state))
        }
        ShapeClass::PitcherCrop => {
            let age = property(state, "age").and_then(|age| age.parse::<u32>().ok()).expect("a pitcher crop has an age");
            if age >= PITCHER_DOUBLE_AGE {
                return None;
            }
            Some(if update.survives(level, state) { state } else { BlockState::AIR })
        }
        other => unreachable!("{other:?} isn't a growing plant's shape class"),
    }
}

fn attached_stem(state: BlockState, direction: Direction, neighbor: BlockState) -> Option<BlockState> {
    let block = state.block();
    let fruit = block.stem_fruit().expect("an attached stem has a fruit");
    let facing = property(state, "facing").and_then(Direction::from_name);
    if neighbor.block() == fruit || facing != Some(direction) {
        return None;
    }
    let stem = block.stem_partner().expect("an attached stem has a stem");
    Some(with(stem.default_state(), "age", "7"))
}

fn plant_head<L: ShapeLevel + ?Sized>(update: &Update, level: &mut L, state: BlockState) -> Option<BlockState> {
    let block = state.block();
    let growth = block.growth_direction().expect("a growing plant grows in a direction");
    let (_, body) = block.plant_parts();
    if update.direction == growth.opposite() {
        if !update.survives(level, state) {
            level.schedule_block_tick(update.position, block, 1);
        } else {
            let ahead = level.block(growth.relative(update.position)).block();
            if ahead == block || ahead == body {
                return Some(copy_berries(state, body.default_state()));
            }
        }
    }
    let neighbor = update.neighbor.block();
    if update.direction == growth && (neighbor == block || neighbor == body) {
        return Some(copy_berries(state, body.default_state()));
    }
    if block.grows_into_water() {
        level.schedule_fluid_tick(update.position, FluidKind::Water);
    }
    None
}

fn plant_body<L: ShapeLevel + ?Sized>(update: &Update, level: &mut L, state: BlockState) -> Option<BlockState> {
    let block = state.block();
    let growth = block.growth_direction().expect("a growing plant grows in a direction");
    if update.direction == growth.opposite() && !update.survives(level, state) {
        level.schedule_block_tick(update.position, block, 1);
    }
    let (head, _) = block.plant_parts();
    let neighbor = update.neighbor.block();
    if update.direction == growth && neighbor != block && neighbor != head {
        let age = level.next_int(HEAD_AGES);
        return Some(copy_berries(state, with(head.default_state(), "age", &age.to_string())));
    }
    if block.grows_into_water() {
        level.schedule_fluid_tick(update.position, FluidKind::Water);
    }
    None
}

fn copy_berries(from: BlockState, to: BlockState) -> BlockState {
    match property(from, BERRIES) {
        Some(berries) => with(to, BERRIES, berries),
        None => to,
    }
}
