use calcite_data::{BlockState, Direction};
use calcite_physics::SupportType;

use super::survive::{double_plant_ground, is_cube_leaves, is_stalactite};
use crate::feature::blocks::{above, below, block, flag, property, with, with_flag};
use crate::feature::level::LevelReader;
use crate::feature::shape::{ShapeClass, ShapeLevel, Update, shape_classes};
use crate::feature::survive::{can_support_center, facing, has};

const VENT_DELAY: i32 = 20;
const BUBBLES_DELAY: i32 = 5;
const CACTUS_DELAY: i32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BetterEnd {
    Vine,
    Chair,
    DoublePlant,
    CavePumpkinVine,
    Lantern,
    Lily,
    Portal,
    EternalPedestal,
    Fur,
    Vent,
    LargeAmaranita,
    MengerSponge,
    NeonCactus,
    Pedestal,
    Obelisk,
    SilkMothNest,
    Stalactite,
    VentBubbles,
}

fn is_pedestal(state: BlockState) -> bool {
    shape_classes(state.block()).contains(&ShapeClass::BetterEnd(BetterEnd::Pedestal))
}

fn kept_if(stays: bool, state: BlockState) -> BlockState {
    if stays { state } else { BlockState::AIR }
}

fn water() -> BlockState {
    block("minecraft:water").default_state()
}

/// `PedestalBlock.isPlaceable`: whether a pedestal in this state shows an item on top.
pub fn pedestal_holds_items(state: BlockState) -> bool {
    matches!(property(state, "state"), Some("default" | "pedestal_top"))
}

/// The bottom of a neon cactus over its ground.
pub fn cactus_bottom(ground: BlockState) -> &'static str {
    match ground.block().name() {
        "minecraft:end_stone" | "betterend:endstone_dust" => "sand",
        "betterend:end_moss" => "moss",
        _ => "empty",
    }
}

pub(in crate::feature) fn update_shape<L: ShapeLevel + ?Sized>(
    update: &Update,
    level: &mut L,
    class: BetterEnd,
    state: BlockState,
) -> Option<BlockState> {
    let position = update.position;
    let own = |level: &L, at: [i32; 3]| level.block(at).block() == state.block();
    let shaped = match class {
        BetterEnd::Vine if !update.survives(level, state) => BlockState::AIR,
        BetterEnd::Vine if !own(level, below(position)) => with(state, "shape", "bottom"),
        BetterEnd::Vine if !own(level, above(position)) => with(state, "shape", "top"),
        BetterEnd::Vine => with(state, "shape", "middle"),
        BetterEnd::Chair => kept_if(own(level, if flag(state, "top") { below(position) } else { above(position) }), state),
        BetterEnd::DoublePlant if flag(state, "top") => kept_if(own(level, below(position)), state),
        BetterEnd::DoublePlant => kept_if(double_plant_ground(state, level, position) && own(level, above(position)), state),
        BetterEnd::CavePumpkinVine => {
            let grown = matches!(property(state, "age"), Some("2" | "3"));
            if !update.survives(level, state) {
                BlockState::AIR
            } else if grown && level.block(below(position)).block() != block("betterend:cave_pumpkin") {
                with(state, "age", "1")
            } else {
                state
            }
        }
        BetterEnd::Lantern | BetterEnd::Fur => {
            if class == BetterEnd::Fur || level.is_server_level() {
                update.waterlogged_tick(level, state);
            }
            match update.survives(level, state) {
                true => state,
                false if flag(state, "waterlogged") => water(),
                false => BlockState::AIR,
            }
        }
        BetterEnd::Lily => match update.survives(level, state) {
            true => state,
            false if property(state, "shape") == Some("top") => BlockState::AIR,
            false => water(),
        },
        BetterEnd::Portal => state,
        BetterEnd::Vent => {
            if !update.survives(level, state) {
                return Some(water());
            }
            if flag(state, "waterlogged") && update.direction == Direction::Up && update.neighbor.block() == block("minecraft:water") {
                level.schedule_block_tick(position, state.block(), VENT_DELAY);
            }
            state
        }
        BetterEnd::VentBubbles => {
            if !update.survives(level, state) {
                return Some(water());
            }
            let over = above(position);
            if level.block(over).block() == block("minecraft:water") {
                level.set_without_update(over, state.block().default_state());
                level.schedule_block_tick(over, state.block(), BUBBLES_DELAY);
            }
            state
        }
        BetterEnd::LargeAmaranita if !update.survives(level, state) => BlockState::AIR,
        BetterEnd::LargeAmaranita => {
            let shape = match (own(level, below(position)), own(level, above(position))) {
                (true, true) => "middle",
                (false, true) => "bottom",
                _ => "top",
            };
            with(state, "shape", shape)
        }
        BetterEnd::MengerSponge if level.sponge_absorbs(position) => block("betterend:menger_sponge_wet").default_state(),
        BetterEnd::MengerSponge => state,
        BetterEnd::NeonCactus => {
            if !update.survives(level, state) {
                level.schedule_block_tick(position, state.block(), CACTUS_DELAY);
            }
            update.waterlogged_tick(level, state);
            let ground = level.block(facing(state).opposite().relative(position));
            with(state, "bottom", cactus_bottom(ground))
        }
        BetterEnd::Pedestal => pedestal(update, level, state),
        BetterEnd::EternalPedestal => {
            let updated = pedestal(update, level, state);
            if pedestal_holds_items(updated) { updated } else { with_flag(updated, "active", false) }
        }
        BetterEnd::Obelisk => {
            let whole = match property(state, "shape") {
                Some("bottom") => own(level, above(position)),
                Some("middle") => own(level, above(position)) && own(level, below(position)),
                _ => own(level, below(position)),
            };
            kept_if(whole, state)
        }
        BetterEnd::SilkMothNest => {
            let over = above(position);
            let hangs = flag(state, "active") || can_support_center(level, over, Direction::Down) || is_cube_leaves(level, over, level.block(over));
            kept_if(hangs, state)
        }
        BetterEnd::Stalactite => {
            let tip = if flag(state, "is_floor") { Direction::Up } else { Direction::Down };
            let ends = update.direction == tip && !is_stalactite(update.neighbor);
            let state = if ends { with(state, "size", "0") } else { state };
            kept_if(update.survives(level, state), state)
        }
    };
    Some(shaped)
}

/// `PedestalBlock.updateShape`.
fn pedestal<L: ShapeLevel + ?Sized>(update: &Update, level: &mut L, state: BlockState) -> BlockState {
    let updated = if update.direction.is_horizontal() { state } else { pedestal_state(update, level, state) };
    if !pedestal_holds_items(updated) {
        level.move_pedestal_item(update.position, updated);
    }
    updated
}

fn pedestal_state<L: LevelReader + ?Sized>(update: &Update, level: &L, state: BlockState) -> BlockState {
    let up = above(update.position);
    let (over, under) = match update.direction {
        Direction::Up => (update.neighbor, level.block(below(update.position))),
        _ => (level.block(up), update.neighbor),
    };
    let covered = level.face_sturdy(over, up, Direction::Down, SupportType::Full) || has(over, "minecraft:walls");
    stacked_pedestal(state, is_pedestal(over), is_pedestal(under), covered)
}

/// The state of a pedestal between its neighbours. One that shows no item loses its item and its light.
pub fn stacked_pedestal(state: BlockState, pedestal_over: bool, pedestal_under: bool, covered: bool) -> BlockState {
    let shape = match (pedestal_over, pedestal_under) {
        (false, true) if covered => "column_top",
        (false, false) if covered => "column",
        (true, true) => "pillar",
        (false, true) => "pedestal_top",
        (true, false) => "bottom",
        (false, false) => "default",
    };
    let stacked = with(state, "state", shape);
    if pedestal_holds_items(stacked) { stacked } else { with_flag(with_flag(stacked, "has_item", false), "has_light", false) }
}
