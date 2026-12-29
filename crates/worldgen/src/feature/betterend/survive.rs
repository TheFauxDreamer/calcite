use calcite_data::{BlockState, Direction};
use calcite_lighting::light_dampening_into;
use calcite_physics::SupportType;

use crate::feature::blocks::{above, below, block, flag, property, tag};
use crate::feature::level::LevelReader;
use crate::feature::survive::{can_support_center, facing, has, may_place_on};
use crate::feature::traits::{FluidKind, Ground, can_be_replaced, is_solid, survive_rule};

const FULL_FLUID: u8 = 8;
const TERRAIN_DAMPENING: u8 = 5;
const OBELISK_HEIGHT: i32 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BetterEndSurvive {
    AbstractVineBlock,
    BaseAttachedBlock,
    BaseChair,
    BaseDoublePlantBlock,
    BasePlantBlock,
    BaseWallPlantBlock,
    BlueVineLanternBlock,
    BulbVineBlock,
    BulbVineSeedBlock,
    CavePumpkinVineBlock,
    EndLanternBlock,
    EndLilyBlock,
    EndLotusLeafBlock,
    EndUnderwaterWallPlantBlock,
    FeatureSaplingBlock,
    GlowingPillarLuminophorBlock,
    HydraluxBlock,
    HydrothermalVentBlock,
    LanceleafBlock,
    LargeAmaranitaBlock,
    LumecornBlock,
    MossyDragonBoneBlock,
    MossyObsidian,
    NeonCactusPlantBlock,
    RespawnObeliskBlock,
    SmallJellyshroomBlock,
    SmaragdantCrystalShardBlock,
    StalactiteBlock,
    SulphurCrystalBlock,
    UnderwaterPlantBlock,
    UpDownPlantBlock,
    VentBubbleColumnBlock,
}

/// `DecorationSupport.isCubeLeaves`.
pub fn is_cube_leaves<L: LevelReader + ?Sized>(level: &L, position: [i32; 3], state: BlockState) -> bool {
    has(state, "minecraft:leaves") && level.collision_shape_full_block(state, position)
}

/// `DecorationSupport.isSupport`.
pub fn is_decoration_support<L: LevelReader + ?Sized>(level: &L, position: [i32; 3], state: BlockState, face: Direction) -> bool {
    is_solid(state) && level.face_sturdy(state, position, face, SupportType::Full) || is_cube_leaves(level, position, state)
}

/// `BaseTerrainBlock.willSurvive`.
pub fn terrain_survives<L: LevelReader + ?Sized>(state: BlockState, level: &L, position: [i32; 3]) -> bool {
    let over = level.block(above(position));
    if over.block() == block("minecraft:snow") && property(over, "layers") == Some("1") {
        return true;
    }
    level.fluid(above(position)).amount != FULL_FLUID && light_dampening_into(state, over, calcite_lighting::pos::Direction::Up) < TERRAIN_DAMPENING
}

/// `SurvivesOnTrait.test`, in a level.
pub(in crate::feature) fn is_ground<L: LevelReader + ?Sized>(ground: Ground, level: &L, position: [i32; 3], state: BlockState) -> bool {
    match ground {
        Ground::Decoration => is_decoration_support(level, position, state, Direction::Up),
        of_state => state_is_ground(Some(of_state), state),
    }
}

/// `Survival.survivesOn`, which knows only the ground's state.
fn state_is_ground(ground: Option<Ground>, state: BlockState) -> bool {
    match ground {
        Some(Ground::Tag(name)) => tag(name).contains(state.block()),
        Some(Ground::Blocks(blocks)) => blocks.iter().any(|name| state.block() == block(name)),
        Some(Ground::Decoration) | None => false,
    }
}

fn is(state: BlockState, name: &str) -> bool {
    state.block() == block(name)
}

/// The classes that name their ground in code instead of in the trait.
fn is_terrain(plant: BlockState, state: BlockState) -> bool {
    match plant.block().name() {
        "betterend:charnia_cyan" | "betterend:charnia_green" | "betterend:charnia_light_blue" | "betterend:charnia_orange" | "betterend:charnia_purple"
        | "betterend:charnia_red" => is_solid(state),
        "betterend:blue_vine" => is(state, "betterend:end_moss") || is(state, "betterend:end_mycelium"),
        "betterend:glowing_pillar_roots" => is(state, "betterend:amber_moss"),
        "betterend:end_lily_seed" | "betterend:end_lotus_seed" => has(state, "wunder:surfaces/end/stones"),
        _ => state_is_ground(survive_rule(plant.block()).ground, state),
    }
}

pub(in crate::feature) fn can_survive<L: LevelReader + ?Sized>(class: BetterEndSurvive, state: BlockState, level: &L, position: [i32; 3]) -> bool {
    use BetterEndSurvive as Class;

    let own = |other: BlockState| other.block() == state.block();
    let under = || level.block(below(position));
    let over = || level.block(above(position));
    let shape = property(state, "shape");
    let behind = || facing(state).opposite().relative(position);
    let hangs = || own(over()) || has(over(), "minecraft:leaves") || can_support_center(level, above(position), Direction::Down);
    let in_water = || level.fluid(position).is_source_of(FluidKind::Water);
    let behind_supports = || is_decoration_support(level, behind(), level.block(behind()), facing(state));
    match class {
        Class::AbstractVineBlock => hangs(),
        Class::BaseAttachedBlock => {
            can_support_center(level, behind(), facing(state)) || is_cube_leaves(level, behind(), level.block(behind()))
        }
        Class::BaseChair => {
            let seat = over();
            flag(state, "top") || seat.is_air() || own(seat) && flag(seat, "top")
        }
        Class::BaseDoublePlantBlock if flag(state, "top") => own(under()),
        Class::BaseDoublePlantBlock => double_plant_ground(state, level, position) && can_be_replaced(over()),
        Class::BasePlantBlock => {
            let decorates = matches!(survive_rule(state.block()).ground, Some(Ground::Decoration));
            is_terrain(state, under()) || decorates && is_decoration_support(level, below(position), under(), Direction::Up)
        }
        Class::BaseWallPlantBlock => behind_supports(),
        Class::EndUnderwaterWallPlantBlock => in_water() && behind_supports(),
        Class::BlueVineLanternBlock => !flag(state, "natural") || is(under(), "betterend:blue_vine"),
        Class::GlowingPillarLuminophorBlock => !flag(state, "natural") || is(under(), "betterend:glowing_pillar_roots"),
        Class::BulbVineBlock => hangs() && (shape == Some("bottom") || own(under())),
        Class::BulbVineSeedBlock | Class::CavePumpkinVineBlock => is_decoration_support(level, above(position), over(), Direction::Down),
        Class::EndLanternBlock if flag(state, "is_floor") => can_support_center(level, below(position), Direction::Up),
        Class::EndLanternBlock => can_support_center(level, above(position), Direction::Down),
        Class::EndLilyBlock => match shape {
            Some("top") => own(under()),
            Some("bottom") => is_terrain(state, under()),
            _ => own(over()) && own(under()),
        },
        Class::EndLotusLeafBlock => level.fluid(below(position)).is_water(),
        Class::FeatureSaplingBlock => may_place_on(state, level, below(position)),
        Class::HydraluxBlock => match shape {
            Some("flower_big_top" | "flower_small_top") => own(under()),
            Some("roots") => is(under(), "betterend:sulphuric_rock") && own(over()),
            _ => own(under()) && own(over()),
        },
        Class::HydrothermalVentBlock => is(under(), "betterend:sulphuric_rock"),
        Class::LanceleafBlock => match shape {
            Some("top") => own(under()),
            Some("bottom") => is_terrain(state, under()) && own(over()),
            _ => own(under()) && own(over()),
        },
        Class::LargeAmaranitaBlock => own(under()) || is_terrain(state, under()),
        Class::LumecornBlock => match shape {
            Some("bottom_big" | "bottom_small") => has(under(), "wunder:surfaces/end/stones"),
            Some("light_top") => own(under()),
            _ => own(under()) && own(over()),
        },
        Class::MossyDragonBoneBlock | Class::MossyObsidian => terrain_survives(state, level, position),
        Class::NeonCactusPlantBlock => {
            let support = level.block(behind());
            own(support) || level.face_sturdy(support, behind(), facing(state), SupportType::Full)
        }
        Class::RespawnObeliskBlock => {
            let [x, y, z] = position;
            (0..OBELISK_HEIGHT).all(|height| can_be_replaced(level.block([x, y + height, z])))
        }
        Class::SmallJellyshroomBlock => {
            let support = level.block(behind());
            can_support_center(level, behind(), facing(state)) && support.light().can_occlude() && support.light().emission() == 0
        }
        Class::SmaragdantCrystalShardBlock => level.face_sturdy(level.block(behind()), behind(), facing(state), SupportType::Full),
        Class::StalactiteBlock => {
            let holds = |at: [i32; 3]| {
                let beside = level.block(at);
                is_stalactite(beside) && size(beside) >= size(state) || level.collision_shape_full_block(beside, at)
            };
            holds(above(position)) || holds(below(position))
        }
        Class::SulphurCrystalBlock => is_terrain(state, level.block(behind())),
        Class::UnderwaterPlantBlock => is_terrain(state, under()) && in_water(),
        Class::UpDownPlantBlock => {
            let held = can_support_center(level, above(position), Direction::Up) || own(over());
            (is_terrain(state, under()) || own(under())) && held
        }
        Class::VentBubbleColumnBlock => own(under()) || is(under(), "betterend:hydrothermal_vent"),
    }
}

/// `BaseDoublePlantBlock.canStayAt`, for a block of that class.
pub fn double_plant_stays<L: LevelReader + ?Sized>(state: BlockState, level: &L, position: [i32; 3]) -> bool {
    if flag(state, "top") {
        level.block(below(position)).block() == state.block()
    } else {
        double_plant_ground(state, level, position) && level.block(above(position)).block() == state.block()
    }
}

/// `BaseDoublePlantBlock.isTerrain`.
pub(super) fn double_plant_ground<L: LevelReader + ?Sized>(state: BlockState, level: &L, position: [i32; 3]) -> bool {
    let ground = level.block(below(position));
    survive_rule(state.block()).ground.is_some_and(|own| is_ground(own, level, below(position), ground))
}

pub(super) fn is_stalactite(state: BlockState) -> bool {
    matches!(survive_rule(state.block()).survive, crate::feature::survive::SurviveClass::BetterEnd(BetterEndSurvive::StalactiteBlock))
}

fn size(state: BlockState) -> i32 {
    property(state, "size").and_then(|size| size.parse().ok()).expect("a stalactite has a size")
}
