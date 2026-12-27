use calcite_data::{BlockState, Direction, ReplaceRule};
use calcite_worldgen::feature::survive;

use super::super::Level;
use super::super::blocks::Pos;
use super::placement::{has_vacant_face, segment_property};
use super::{NotPorted, PlaceContext, has_tag, value};

const SLAB_TYPE: &str = "type";
const DOUBLE: &str = "double";
const BOTTOM: &str = "bottom";
const LAYERS: &str = "layers";
const MAX_LAYERS: usize = 8;
const CANDLES: &str = "candles";
const MAX_STACK: usize = 4;
const CAMPFIRES: &str = "minecraft:campfires";
const CANDLE_BLOCKS: &str = "minecraft:candles";
const CANDLE_CAKES: &str = "minecraft:candle_cakes";
const LIT: &str = "lit";
const WATERLOGGED: &str = "waterlogged";

pub fn can_light(state: BlockState) -> bool {
    let unlit = value(state, LIT) == Some("false");
    let dry = value(state, WATERLOGGED) == Some("false");
    (has_tag(state, CAMPFIRES) || has_tag(state, CANDLE_BLOCKS)) && dry && unlit || has_tag(state, CANDLE_CAKES) && unlit
}

pub fn can_be_replaced(level: &Level, state: BlockState, context: &PlaceContext) -> Result<bool, NotPorted> {
    let block = state.block();
    let plain = block.is_replaceable() && (context.item_empty() || !context.holds(block));
    Ok(match block.replace_rule() {
        ReplaceRule::Plain => plain,
        ReplaceRule::Slab => slab_replaceable(state, context),
        ReplaceRule::SnowLayer => snow_replaceable(state, context),
        ReplaceRule::Candle => stacks(state, context, CANDLES) || plain,
        ReplaceRule::Segmented => stacks(state, context, segment_property(block)) || plain,
        ReplaceRule::SeaPickle => stacks(state, context, "pickles") || plain,
        ReplaceRule::TurtleEgg => stacks(state, context, "eggs") || plain,
        ReplaceRule::Multiface => !context.holds(block) || has_vacant_face(state),
        ReplaceRule::Vine => {
            let clicked = level.block(context.pos());
            if clicked.block() == block { Direction::ALL.iter().any(|side| value(clicked, side.name()) == Some("false")) } else { plain }
        }
        ReplaceRule::PlantBody => plain && !context.holds(block.plant_parts().0),
        ReplaceRule::Never => false,
        ReplaceRule::Doorway => {
            level.refuse_at_doorway(context.pos());
            false
        }
        ReplaceRule::Held => context.holds(block),
    })
}

fn stacks(state: BlockState, context: &PlaceContext, property: &str) -> bool {
    let amount: usize = value(state, property).and_then(|amount| amount.parse().ok()).unwrap_or(1);
    !context.secondary && context.holds(state.block()) && amount < MAX_STACK
}

fn slab_replaceable(state: BlockState, context: &PlaceContext) -> bool {
    if value(state, SLAB_TYPE) == Some(DOUBLE) || !context.holds(state.block()) {
        return false;
    }
    if !context.replacing_clicked() {
        return true;
    }
    let above = context.clicked_above_half();
    let face = context.face();
    if value(state, SLAB_TYPE) == Some(BOTTOM) {
        face == Direction::Up || above && face.is_horizontal()
    } else {
        face == Direction::Down || !above && face.is_horizontal()
    }
}

pub(super) fn candles(state: BlockState) -> usize {
    value(state, CANDLES).and_then(|candles| candles.parse().ok()).unwrap_or(1)
}

fn layers(state: BlockState) -> usize {
    value(state, LAYERS).and_then(|layers| layers.parse().ok()).unwrap_or(1)
}

fn snow_replaceable(state: BlockState, context: &PlaceContext) -> bool {
    let layers = layers(state);
    if !context.holds(state.block()) || layers >= MAX_LAYERS {
        return layers == 1;
    }
    !context.replacing_clicked() || context.face() == Direction::Up
}

pub fn can_survive(level: &Level, state: BlockState, pos: Pos) -> Result<bool, NotPorted> {
    Ok(survive::can_survive(state, level, pos))
}
