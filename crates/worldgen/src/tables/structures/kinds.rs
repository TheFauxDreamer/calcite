use calcite_data::{SpawnCount, Spawner, mob_category};
use calcite_registries::codecs::structures::max_horizontal;
use calcite_registries::value::Value;

use super::Structures;
use super::pools::{provider, saved_processors, waterlogging};
use crate::names::intern;
use crate::structure_defs::{
    AetherStructure, BetterEndStructure, BronzeDungeonDef, GlowstoneSetupDef, GoldDungeonDef, SilverDungeonDef, JigsawStructureDef, ModdedJigsaw, PortalPlacement, PortalSetupDef, SpawnOverrideDef, StructureDef, StructureKind, TerrainAdjustment,
};
use crate::tables::features::heightmap;
use crate::tables::leak;
use crate::tables::values::{height_def, int_def};

const ENTITY_TYPE: &str = "minecraft:entity_type";

fn terrain(value: &Value) -> TerrainAdjustment {
    match value.text() {
        "bury" => TerrainAdjustment::Bury,
        "beard_thin" => TerrainAdjustment::BeardThin,
        "beard_box" => TerrainAdjustment::BeardBox,
        "encapsulate" => TerrainAdjustment::Encapsulate,
        _ => TerrainAdjustment::None,
    }
}

fn count(value: &Value) -> SpawnCount {
    int_def(value)
}

fn spawner(value: &Value) -> Spawner {
    let data = value.at(0);
    let entity = data.at(0).text();
    let entity_type = calcite_data::registry(ENTITY_TYPE).and_then(|registry| registry.id_of(entity)).unwrap_or_else(|| panic!("{entity} is an entity type"));
    Spawner::new(entity_type as u16, count(data.at(1)), value.at(1).int())
}

fn spawn_overrides(value: &Value) -> &'static [SpawnOverrideDef] {
    let Value::Map(entries) = value else {
        panic!("spawn overrides are a map, not {value:?}");
    };
    leak::slice(
        entries
            .iter()
            .map(|(category, entry)| SpawnOverrideDef {
                category: mob_category(category.text()).unwrap_or_else(|| panic!("{} is a mob category", category.text())),
                pieces: entry.at(0).text() == "piece",
                spawns: leak::slice(entry.at(1).items().iter().map(spawner).collect()),
            })
            .collect(),
    )
}

fn portal_placement(value: &Value) -> PortalPlacement {
    match value.text() {
        "on_land_surface" => PortalPlacement::OnLandSurface,
        "partly_buried" => PortalPlacement::PartlyBuried,
        "on_ocean_floor" => PortalPlacement::OnOceanFloor,
        "in_mountain" => PortalPlacement::InMountain,
        "underground" => PortalPlacement::Underground,
        _ => PortalPlacement::InNether,
    }
}

fn setup(value: &Value) -> PortalSetupDef {
    PortalSetupDef {
        placement: portal_placement(value.at(0)),
        air_pocket_probability: value.at(1).float(),
        mossiness: value.at(2).float(),
        overgrown: value.at(3).boolean(),
        vines: value.at(4).boolean(),
        can_be_cold: value.at(5).boolean(),
        replace_with_blackstone: value.at(6).boolean(),
        weight: value.at(7).float(),
    }
}

fn glowstone_setup(value: &Value) -> GlowstoneSetupDef {
    GlowstoneSetupDef {
        placement: portal_placement(value.at(0)),
        air_pocket_probability: value.at(1).float(),
        mossiness: value.at(2).float(),
        overgrown: value.at(3).boolean(),
        vines: value.at(4).boolean(),
        replace_with_holystone: value.at(5).boolean(),
        weight: value.at(6).float(),
    }
}

fn max_distance(value: &Value) -> [i32; 2] {
    match value {
        Value::First(full) => [full.at(0).int(), full.at(1).int()],
        both => [max_horizontal(both); 2],
    }
}

fn padding(value: &Value) -> Option<[i32; 2]> {
    let [bottom, top] = match value {
        Value::First(both) => [both.int(); 2],
        Value::Second(record) => [record.at(0).int(), record.at(1).int()],
        other => panic!("a dimension padding is a number or a record, not {other:?}"),
    };
    (bottom != 0 || top != 0).then_some([bottom, top])
}

impl Structures<'_, '_, '_> {
    pub(super) fn structure(&mut self, id: &str, value: &Value) -> StructureDef {
        let (kind, body) = value.case();
        let settings = body.at(0);
        StructureDef {
            name: leak::text(id),
            biomes: self.biome_set(settings.at(0)),
            spawn_overrides: spawn_overrides(settings.at(1)),
            step: leak::text(settings.at(2).text()),
            terrain_adaptation: terrain(settings.at(3)),
            kind: self.kind(kind, body),
        }
    }

    fn kind(&mut self, kind: u16, body: &Value) -> StructureKind {
        match kind {
            0 => StructureKind::BuriedTreasure,
            1 => StructureKind::DesertPyramid,
            2 => StructureKind::EndCity,
            3 => StructureKind::Fortress,
            4 => StructureKind::Igloo,
            5 => StructureKind::Jigsaw(self.jigsaw(body)),
            6 => StructureKind::JungleTemple,
            7 => StructureKind::Mineshaft { mesa: body.at(1).text() == "mesa" },
            8 => StructureKind::NetherFossil { height: height_def(body.at(1)) },
            9 => StructureKind::OceanMonument,
            10 => StructureKind::OceanRuin { warm: body.at(1).text() == "warm", large_probability: body.at(2).float(), cluster_probability: body.at(3).float() },
            11 => StructureKind::RuinedPortal { setups: leak::slice(body.at(1).items().iter().map(setup).collect()) },
            12 => StructureKind::Shipwreck { beached: body.at(1).boolean() },
            13 => StructureKind::Stronghold,
            14 => StructureKind::SwampHut,
            15 => StructureKind::WoodlandMansion,
            16 => StructureKind::Jigsaw(self.mod_jigsaw(body, ModdedJigsaw::Citadel)),
            17 => StructureKind::Jigsaw(self.mod_jigsaw(body, ModdedJigsaw::IceologerCabin)),
            18 => StructureKind::Jigsaw(self.mod_jigsaw(body, ModdedJigsaw::IllusionerShack)),
            19 => StructureKind::Jigsaw(self.mod_jigsaw(body, ModdedJigsaw::IllusionerTrainingGrounds)),
            20..=24 => StructureKind::Aether(self.aether(kind, body)),
            _ => StructureKind::BetterEnd(BetterEndStructure::ALL[usize::from(kind) - 25]),
        }
    }

    fn aether(&mut self, kind: u16, body: &Value) -> AetherStructure {
        let mut lists = |settings: &Value| [0, 1, 2].map(|index| saved_processors(self.features, settings.at(index)));
        match kind {
            20 => {
                let [rooms, tunnels, boss] = lists(body.at(4));
                AetherStructure::BronzeDungeon(BronzeDungeonDef { max_rooms: body.at(1).int(), above_bottom: body.at(2).int(), below_top: body.at(3).int(), rooms, tunnels, boss })
            }
            21 => {
                let [rooms, floors, boss] = lists(body.at(6));
                AetherStructure::SilverDungeon(SilverDungeonDef {
                    max_y: body.at(1).int(),
                    below_terrain: body.at(2).int(),
                    above_terrain: body.at(3).int(),
                    min_y: body.at(4).int(),
                    range_y: body.at(5).int(),
                    rooms,
                    floors,
                    boss,
                })
            }
            22 => {
                let [islands, tunnels, boss] = lists(body.at(7));
                AetherStructure::GoldDungeon(GoldDungeonDef {
                    stub_count: body.at(1).int(),
                    below_terrain: body.at(2).int(),
                    min_y: body.at(3).int(),
                    range_y: body.at(4).int(),
                    island_foliage: self.features.placed(body.at(5)),
                    stub_foliage: self.features.placed(body.at(6)),
                    islands,
                    tunnels,
                    boss,
                })
            }
            23 => AetherStructure::LargeAercloud { blocks: provider(self.features, body.at(1)), size: body.at(2).int(), range_y: body.at(3).int() },
            _ => AetherStructure::RuinedPortal { setups: leak::slice(body.at(1).items().iter().map(glowstone_setup).collect()) },
        }
    }

    /// Friends & Foes' jigsaw structures, with vanilla's defaults for what their codec leaves out
    /// (`JigsawStructure.DEFAULT_DIMENSION_PADDING`, `DEFAULT_LIQUID_SETTINGS`).
    fn mod_jigsaw(&mut self, body: &Value, modded: ModdedJigsaw) -> JigsawStructureDef {
        JigsawStructureDef {
            start_pool: self.pool(body.at(1)),
            start_jigsaw_name: body.field(2).map(|name| intern(name.text())),
            max_depth: body.at(3).int(),
            start_height: height_def(body.at(4)),
            use_expansion_hack: false,
            project_start_to_heightmap: body.field(5).map(heightmap),
            max_distance: max_distance(body.at(6)),
            pool_aliases: &[],
            dimension_padding: None,
            apply_waterlogging: true,
            modded: Some(modded),
        }
    }

    fn jigsaw(&mut self, body: &Value) -> JigsawStructureDef {
        JigsawStructureDef {
            start_pool: self.pool(body.at(1)),
            start_jigsaw_name: body.field(2).map(|name| intern(name.text())),
            max_depth: body.at(3).int(),
            start_height: height_def(body.at(4)),
            use_expansion_hack: body.at(5).boolean(),
            project_start_to_heightmap: body.field(6).map(heightmap),
            max_distance: max_distance(body.at(7)),
            pool_aliases: self.aliases(body.at(8)),
            dimension_padding: padding(body.at(9)),
            apply_waterlogging: waterlogging(body.at(10)),
            modded: None,
        }
    }
}
