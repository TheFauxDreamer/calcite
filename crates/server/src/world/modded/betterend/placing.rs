//! `getStateForPlacement`.

use std::sync::LazyLock;

use calcite_data::{BetterEndBlock, Block, BlockState, Direction};
use calcite_physics::SupportType;
use calcite_worldgen::feature::LevelReader;
use calcite_worldgen::feature::betterend::{cactus_bottom, stacked_pedestal};
use calcite_worldgen::feature::survive::{can_support_center, can_survive};
use calcite_worldgen::noise::OpenSimplexNoise;

use super::super::super::Level;
use super::super::super::blocks::Pos;
use super::super::super::interaction::{PlaceContext, has_tag, with, with_bool};
use super::pedestal::is_pedestal;
use super::placed::is_stalactite;
use super::{above, below};

const FACING: &str = "facing";
const SHAPE: &str = "shape";
const IS_FLOOR: &str = "is_floor";
const WATERLOGGED: &str = "waterlogged";
const WALLS: &str = "minecraft:walls";
const COLOR_SCALE: f64 = 0.1;
const COLOR_SPREAD: f64 = 3.5;
const COLOR_MIDDLE: f64 = 4.0;

/// The noise that colours umbrella tree membranes, helix tree leaves and jellyshroom caps.
static COLOR_NOISE: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(0));

fn waterlogged(level: &Level, state: BlockState, pos: Pos) -> BlockState {
    with_bool(state, WATERLOGGED, level.water_source_at(pos))
}

/// The first way the player looks that the block can hang on.
fn attached(level: &Level, default: BlockState, context: &PlaceContext, horizontal: bool) -> Option<BlockState> {
    context
        .nearest_looking_directions()
        .into_iter()
        .filter(|direction| !horizontal || direction.is_horizontal())
        .map(|direction| with(default, FACING, direction.opposite().name()))
        .find(|state| can_survive(*state, level, context.pos()))
}

/// A lantern or stalactite, on the floor or under the ceiling: whichever was clicked, then the other.
fn floor_or_ceiling(default: BlockState, ceiling_first: bool, floor: bool, ceiling: bool) -> Option<BlockState> {
    let on_floor = match (floor, ceiling) {
        (true, true) => !ceiling_first,
        (true, false) => true,
        (false, true) => false,
        (false, false) => return None,
    };
    Some(with_bool(default, IS_FLOOR, on_floor))
}

/// `MHelper.floor(NOISE.eval(x * 0.1, y * 0.1, z * 0.1) * 3.5 + 4)`.
pub(super) fn noise_color(pos: Pos) -> i32 {
    let [x, y, z] = pos.map(|axis| f64::from(axis) * COLOR_SCALE);
    let color = COLOR_NOISE.eval(x, y, z) * COLOR_SPREAD + COLOR_MIDDLE;
    if color < 0.0 { (color - 1.0) as i32 } else { color as i32 }
}

fn supports_as_floor(level: &Level, pos: Pos) -> bool {
    can_support_center(level, below(pos), Direction::Up)
}

fn supports_as_ceiling(level: &Level, pos: Pos) -> bool {
    can_support_center(level, above(pos), Direction::Down)
}

pub fn state_for_placement(level: &Level, class: BetterEndBlock, block: Block, context: &PlaceContext) -> Option<BlockState> {
    use BetterEndBlock as Class;

    let default = block.default_state();
    let pos = context.pos();
    let own = |at: Pos| level.block(at).block() == block;
    let clicked = with(default, FACING, context.face().name());
    Some(match class {
        Class::BaseAttachedBlock => attached(level, default, context, false)?,
        Class::FurBlock | Class::SmaragdantCrystalShardBlock | Class::SulphurCrystalBlock => attached(level, waterlogged(level, default, pos), context, false)?,
        Class::BaseWallPlantBlock => attached(level, default, context, true)?,
        Class::CaveMossBlock => {
            let shape = match context.face() {
                Direction::Up => "bottom",
                Direction::Down => "top",
                _ => "middle",
            };
            with(default, SHAPE, shape)
        }
        Class::EndLanternBlock => {
            let ceiling_first = context.face() != Direction::Up;
            waterlogged(level, floor_or_ceiling(default, ceiling_first, supports_as_floor(level, pos), supports_as_ceiling(level, pos))?, pos)
        }
        Class::StalactiteBlock => {
            let floor = is_stalactite(level.block(below(pos))) || supports_as_floor(level, pos);
            let ceiling = is_stalactite(level.block(above(pos))) || supports_as_ceiling(level, pos);
            waterlogged(level, floor_or_ceiling(default, context.face() == Direction::Down, floor, ceiling)?, pos)
        }
        Class::EndLotusStemBlock => waterlogged(level, clicked, pos),
        Class::NeonCactusPlantBlock => {
            let ground = level.block(context.face().opposite().relative(pos));
            with(waterlogged(level, clicked, pos), "bottom", cactus_bottom(ground))
        }
        Class::PedestalBlock => {
            let over = level.block(above(pos));
            let covered = level.face_sturdy(over, above(pos), Direction::Down, SupportType::Full) || has_tag(over, WALLS);
            stacked_pedestal(default, is_pedestal(over), is_pedestal(level.block(below(pos))), covered)
        }
        Class::LargeAmaranitaBlock => {
            let shape = match (own(below(pos)), own(above(pos))) {
                (true, true) => "middle",
                (false, true) => "bottom",
                _ => "top",
            };
            with(default, SHAPE, shape)
        }
        Class::MossyGlowshroomCapBlock => with_bool(default, "transition", is_mossy_log(level.block(below(pos)))),
        Class::HelixTreeLeavesBlock | Class::JellyshroomCapBlock | Class::UmbrellaTreeMembraneBlock => with(default, "color", &noise_color(pos).to_string()),
        Class::EndPathBlock if !can_survive(default, level, pos) => path_source(block).default_state(),
        _ => default,
    })
}

/// `EndWoodBlocks.MOSSY_GLOWSHROOM.isTreeLog`.
fn is_mossy_log(state: BlockState) -> bool {
    matches!(state.block().name(), "betterend:mossy_glowshroom_log" | "betterend:mossy_glowshroom_bark")
}

/// What a Better End path is of, and turns back into once it is covered.
pub fn path_source(path: Block) -> Block {
    path.terrain_blocks()[0].expect("a Better End path has a source")
}
