use calcite_registries::value::Value;

use crate::chunk::HeightmapKind;
use crate::feature::defs::{EveryLayerDef, FindInDirectionDef, ModifierDef};
use crate::tables::features::blocks::{direction, offset, predicate};
use crate::tables::leak;
use crate::tables::values::{height_def, int_def};

pub fn placement(value: &Value) -> &'static [ModifierDef] {
    leak::slice(value.items().iter().map(modifier).collect())
}

pub fn heightmap(value: &Value) -> HeightmapKind {
    match value.text() {
        "WORLD_SURFACE_WG" => HeightmapKind::WorldSurfaceWg,
        "WORLD_SURFACE" => HeightmapKind::WorldSurface,
        "OCEAN_FLOOR_WG" => HeightmapKind::OceanFloorWg,
        "OCEAN_FLOOR" => HeightmapKind::OceanFloor,
        "MOTION_BLOCKING" => HeightmapKind::MotionBlocking,
        _ => HeightmapKind::MotionBlockingNoLeaves,
    }
}

pub fn modifier(value: &Value) -> ModifierDef {
    let (kind, body) = value.case();
    match kind {
        0 => ModifierDef::Filter(predicate(body.at(0))),
        1 => ModifierDef::Rarity(body.at(0).int()),
        2 => ModifierDef::RandomChance(body.at(0).float()),
        3 => ModifierDef::SurfaceRelative { heightmap: heightmap(body.at(0)), min: body.at(1).int(), max: body.at(2).int() },
        4 => ModifierDef::SurfaceWaterDepth(body.at(0).int()),
        5 => ModifierDef::Biome,
        6 => ModifierDef::Count(int_def(body.at(0))),
        7 => ModifierDef::NoiseBasedCount { ratio: body.at(0).int(), factor: body.at(1).double(), offset: body.at(2).double() },
        8 => ModifierDef::NoiseThresholdCount { level: body.at(0).double(), below: body.at(1).int(), above: body.at(2).int() },
        9 => ModifierDef::CountOnEveryLayer(int_def(body.at(0))),
        10 => ModifierDef::Cuboid { xz_size: int_def(body.at(0)), y_size: int_def(body.at(1)), edges: body.at(2).boolean(), interior: body.at(3).boolean() },
        11 => ModifierDef::EnvironmentScan {
            up: body.at(0).text() == "up",
            target: predicate(body.at(1)),
            allowed: predicate(body.at(2)),
            max_steps: body.at(3).int(),
        },
        12 => ModifierDef::Heightmap(heightmap(body.at(0))),
        13 => ModifierDef::HeightRange(height_def(body.at(0))),
        14 => ModifierDef::InSquare,
        15 => ModifierDef::Offset([int_def(body.at(0)), int_def(body.at(1)), int_def(body.at(2))]),
        16 => ModifierDef::RandomlySelected(placement(body.at(0))),
        18 => ModifierDef::AetherConfig(leak::text(body.at(0).text())),
        19 => ModifierDef::AetherDungeonBlacklist,
        20 => ModifierDef::AetherHoliday,
        21 => ModifierDef::AetherImprovedLayer { heightmap: heightmap(body.at(0)), count: int_def(body.at(1)), vertical_bounds: body.at(2).int() },
        22 => ModifierDef::WoverEveryLayer(EveryLayerDef { min: body.at(0).int(), max: body.at(1).int(), top: body.at(2).boolean() }),
        23 => ModifierDef::WoverIs { predicate: predicate(body.at(0)), offset: body.field(1).map_or([0; 3], offset) },
        24 => ModifierDef::WoverFindInDirection(FindInDirectionDef {
            directions: leak::slice(body.at(0).items().iter().map(direction).collect()),
            distance: body.at(1).int(),
            random_select: body.at(2).boolean(),
            offset: body.at(3).int(),
            surface: predicate(body.at(4)),
        }),
        25 => ModifierDef::WoverInBiome {
            negate: body.at(0).boolean(),
            biomes: leak::slice(body.at(1).items().iter().map(|biome| leak::text(biome.text())).collect()),
        },
        _ => ModifierDef::Fixed(leak::slice(body.at(0).items().iter().map(offset).collect())),
    }
}
