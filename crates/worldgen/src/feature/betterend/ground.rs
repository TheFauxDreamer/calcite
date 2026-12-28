//! What Better End's features ask of the blocks they stand on or grow through.

use std::sync::OnceLock;

use calcite_data::{Block, BlockState, Direction};

use super::survive::BetterEndSurvive;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{block, relative, tag};
use crate::feature::level::LevelReader;
use crate::feature::survive::SurviveClass;
use crate::feature::traits::{FluidKind, can_be_replaced, fluid, is_liquid, is_plant_like, survive_rule};
use crate::tags::BlockTag;

pub struct Known {
    pub end_stones: &'static BlockTag,
    pub terrain: &'static BlockTag,
    pub nylium: &'static BlockTag,
    pub water_plant: &'static BlockTag,
    plants: [&'static BlockTag; 2],
    pub end_moss: Block,
    pub end_stone: BlockState,
    pub water: BlockState,
}

pub fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| Known {
        end_stones: tag("wunder:surfaces/end/stones"),
        terrain: tag("wunder:surfaces/terrain"),
        nylium: tag("minecraft:nylium"),
        water_plant: tag("wunder:vegetation/water_plant"),
        plants: [tag("wunder:plant_like"), tag("wunder:vegetation/plant")],
        end_moss: block("betterend:end_moss"),
        end_stone: block("minecraft:end_stone").default_state(),
        water: block("minecraft:water").default_state(),
    })
}

pub fn is_end_stone(state: BlockState) -> bool {
    known().end_stones.contains(state.block())
}

pub fn is_nylium(state: BlockState) -> bool {
    known().nylium.contains(state.block())
}

/// `state.is(Blocks.WATER)`: the block itself, still or flowing.
pub fn is_water_block(state: BlockState) -> bool {
    state.block() == known().water.block()
}

/// `DefaultFeature.getPosOnSurface` and `getPosOnSurfaceWG`.
pub fn on_surface<L: LevelReader>(level: &L, kind: HeightmapKind, [x, _, z]: [i32; 3]) -> [i32; 3] {
    [x, level.height(kind, x, z), z]
}

/// `BlocksHelper.upRay` and `downRay`: how many blocks past this one are empty, short of `limit`.
pub fn ray<L: LevelReader>(level: &L, position: [i32; 3], direction: Direction, limit: i32) -> i32 {
    (1..limit).take_while(|&distance| level.is_empty_block(relative(position, direction, distance))).count() as i32
}

/// `BlocksHelper.replaceableOrPlant`.
pub fn replaceable_or_plant(state: BlockState) -> bool {
    let known = known();
    is_plant_like(state) || can_be_replaced(state) || known.water_plant.contains(state.block()) || known.plants.iter().any(|tag| tag.contains(state.block()))
}

/// Whether the block's class is `LeavesBlock` or one made from it.
pub fn is_leaves(state: BlockState) -> bool {
    let block = state.block();
    block.property("persistent").is_some() && block.property("distance").is_some()
}

/// What the block is when it is not the plant in it: `getFluidState().createLegacyBlock()`.
pub fn fluid_of(state: BlockState) -> BlockState {
    let fluid = fluid(state);
    match fluid.kind {
        FluidKind::Empty => BlockState::AIR,
        _ if is_liquid(state) => state,
        FluidKind::Water => known().water,
        FluidKind::Lava => block("minecraft:lava").default_state(),
    }
}

fn survive_class(state: BlockState) -> Option<BetterEndSurvive> {
    match survive_rule(state.block()).survive {
        SurviveClass::BetterEnd(class) => Some(class),
        _ => None,
    }
}

/// Whether the block's class is BCLib's `BaseAttachedBlock` or one made from it.
pub fn is_attached(state: BlockState) -> bool {
    use BetterEndSurvive as Class;
    let class = survive_class(state);
    matches!(class, Some(Class::BaseAttachedBlock | Class::SmallJellyshroomBlock | Class::SmaragdantCrystalShardBlock | Class::SulphurCrystalBlock))
}

pub fn is_wall_plant(state: BlockState) -> bool {
    matches!(survive_class(state), Some(BetterEndSurvive::BaseWallPlantBlock | BetterEndSurvive::EndUnderwaterWallPlantBlock))
}

pub fn is_double_plant(state: BlockState) -> bool {
    survive_class(state) == Some(BetterEndSurvive::BaseDoublePlantBlock)
}

/// Whether the block's class is `FurBlock`.
pub fn is_fur(state: BlockState) -> bool {
    static FUR: OnceLock<[Block; 6]> = OnceLock::new();
    let fur = FUR.get_or_init(|| {
        let names = ["glowing_pillar_leaves", "amaranita_fur", "blue_vine_fur", "mossy_glowshroom_fur", "tenanea_outer_leaves", "lucernia_outer_leaves"];
        names.map(|name| block(&format!("betterend:{name}")))
    });
    fur.contains(&state.block())
}

pub fn is_stalactite(state: BlockState) -> bool {
    survive_class(state) == Some(BetterEndSurvive::StalactiteBlock)
}

/// Whether the block's class is BCLib's `BaseVineBlock` or one made from it.
pub fn is_vine(state: BlockState) -> bool {
    matches!(survive_class(state), Some(BetterEndSurvive::AbstractVineBlock | BetterEndSurvive::BulbVineBlock))
}
