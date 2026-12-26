use calcite_data::{BlockState, Direction, PlaceRule};
use calcite_items::Value;
use calcite_worldgen::feature::shape::{is_smoke_source, note_instrument};

use super::super::super::Level;
use super::super::super::block_entities::item_data_contains;
use super::super::{NotPorted, PlaceContext, facing, has_neighbor_signal, with, with_bool};
use super::{FACING, WATERLOGGED, full_water, waterlogged};

const POWERED: &str = "powered";
const ORIENTATION: &str = "orientation";
const BLOCK_STATE: &str = "minecraft:block_state";
const MODE: &str = "mode";
const BOOK: &str = "Book";

pub(super) fn state(level: &Level, rule: PlaceRule, default: BlockState, context: &PlaceContext) -> Result<BlockState, NotPorted> {
    let pos = context.pos();
    let away = context.horizontal_direction().opposite();
    let facing_to = |direction: Direction| with(default, FACING, direction.name());
    Ok(match rule {
        PlaceRule::FacingAway => facing_to(away),
        PlaceRule::FacingAwayWaterlogged => waterlogged(level, facing_to(away), pos),
        PlaceRule::FacingClockwise => facing_to(context.horizontal_direction().clockwise()),
        PlaceRule::FacingLook => facing_to(context.nearest_looking_direction().opposite()),
        PlaceRule::FacingLooked => facing_to(context.nearest_looking_direction()),
        PlaceRule::FacingClicked => facing_to(context.face()),
        PlaceRule::FacingClickedWaterlogged => waterlogged(level, facing_to(context.face()), pos),
        PlaceRule::Waterlogged => waterlogged(level, default, pos),
        PlaceRule::WaterloggedFull => with_bool(default, WATERLOGGED, full_water(level, pos)),
        PlaceRule::Hopper => {
            let direction = context.face().opposite();
            facing_to(if direction.is_horizontal() { direction } else { Direction::Down })
        }
        PlaceRule::Shelf => waterlogged(level, with_bool(facing_to(away), POWERED, has_neighbor_signal(level, pos)), pos),
        PlaceRule::Lectern => {
            let book = context.game_master && item_data_contains(&context.stack, BOOK);
            with_bool(facing_to(away), "has_book", book)
        }
        PlaceRule::DecoratedPot => with_bool(waterlogged(level, facing_to(context.horizontal_direction()), pos), "cracked", false),
        PlaceRule::CalibratedSensor => with(waterlogged(level, default, pos), FACING, context.horizontal_direction().name()),
        PlaceRule::Campfire => campfire(level, default, context),
        PlaceRule::Jigsaw => {
            let front = context.face();
            let top = if front.is_horizontal() { Direction::Up } else { away };
            oriented(default, front, top)
        }
        PlaceRule::Crafter => crafter(level, default, context),
        PlaceRule::Lamp => with_bool(default, "lit", has_neighbor_signal(level, pos)),
        PlaceRule::Note => note_instrument(level, default, pos),
        PlaceRule::TestBlock => test_block(default, context),
        PlaceRule::Rail => {
            let direction = context.horizontal_direction();
            let east_west = direction == Direction::East || direction == Direction::West;
            waterlogged(level, with(default, "shape", if east_west { "east_west" } else { "north_south" }), pos)
        }
        PlaceRule::EndRod => end_rod(level, default, context),
        PlaceRule::HugeMushroom => Direction::ALL.iter().fold(default, |state, direction| {
            with_bool(state, direction.name(), level.block(direction.relative(pos)).block() != default.block())
        }),
        _ => return Err(NotPorted),
    })
}

fn oriented(default: BlockState, front: Direction, top: Direction) -> BlockState {
    with(default, ORIENTATION, &format!("{}_{}", front.name(), top.name()))
}

fn campfire(level: &Level, default: BlockState, context: &PlaceContext) -> BlockState {
    let pos = context.pos();
    let water = level.block(pos).fluid().is_water_source();
    let state = with_bool(default, WATERLOGGED, water);
    let state = with_bool(state, "signal_fire", is_smoke_source(level.block(Direction::Down.relative(pos))));
    with(with_bool(state, "lit", !water), FACING, context.horizontal_direction().name())
}

fn crafter(level: &Level, default: BlockState, context: &PlaceContext) -> BlockState {
    let front = context.nearest_looking_direction().opposite();
    let top = match front {
        Direction::Down => context.horizontal_direction().opposite(),
        Direction::Up => context.horizontal_direction(),
        _ => Direction::Up,
    };
    with_bool(oriented(default, front, top), "triggered", has_neighbor_signal(level, context.pos()))
}

fn test_block(default: BlockState, context: &PlaceContext) -> BlockState {
    let Some(Value::Map(entries)) = context.stack.component(BLOCK_STATE) else {
        return default;
    };
    entries.iter().fold(default, |state, entry| match entry {
        (Value::String(name), Value::String(mode)) if name == MODE => with(state, MODE, mode),
        _ => state,
    })
}

fn end_rod(level: &Level, default: BlockState, context: &PlaceContext) -> BlockState {
    let face = context.face();
    let behind = level.block(face.opposite().relative(context.pos()));
    let facing_clicked = behind.block() == default.block() && facing(behind) == Some(face);
    with(default, FACING, if facing_clicked { face.opposite() } else { face }.name())
}
