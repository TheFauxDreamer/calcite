use calcite_registries::value::Value;

use crate::feature::betterend::{BetterEndDef, CoatDef, IceStarDef, OreLayerDef, StalactiteClusterDef, StalactiteDef};
use crate::tables::features::Features;
use crate::tables::features::blocks::{block_set, predicate, state_id};
use crate::tables::values::{float_def, int_def};

/// `UnderwaterPlantFeature`'s chance and `CharniaFeature`'s, which their settings do not change.
const UNDERWATER_CHANCE: i32 = 5;
const CHARNIA_CHANCE: i32 = 3;

impl Features<'_, '_> {
    /// Better End's features, by their names without its namespace.
    pub(super) fn betterend(&mut self, kind: &str, body: &Value) -> BetterEndDef {
        type Def = BetterEndDef;
        let provider = |index: usize| self.providers.provider(body.at(index));
        let radius = || body.at(0).int();
        match kind {
            "lacugrove" => Def::Lacugrove,
            "dragon_tree" => Def::DragonTree,
            "tenanea" => Def::Tenanea,
            "helix_tree" => Def::HelixTree,
            "umbrella_tree" => Def::UmbrellaTree,
            "jellyshroom" => Def::Jellyshroom,
            "lucernia" => Def::Lucernia,
            "mossy_glowshroom" => Def::MossyGlowshroom,
            "pythadendron_tree" => Def::PythadendronTree,
            "gigantic_amaranita" => Def::GiganticAmaranita,
            "dragon_helix_tree" => Def::DragonHelixTree,
            "tenanea_bush" => Def::TenaneaBush,
            "lumecorn" => Def::Lumecorn,
            "large_amaranita" => Def::LargeAmaranita,
            "amaranita_patch" => Def::AmaranitaPatch,
            "neon_cactus" => Def::NeonCactus,
            "desert_lake" => Def::DesertLake,
            "sulphuric_lake" => Def::SulphuricLake,
            "surface_vent" => Def::SurfaceVent,
            "sulphur_hill" => Def::SulphurHill,
            "fallen_pillar" => Def::FallenPillar,
            "silk_moth_nest" => Def::SilkMothNest,
            "spire" => Def::Spire,
            "floating_spire" => Def::FloatingSpire,
            "geyser" => Def::Geyser,
            "overworld_island" => Def::OverworldIsland,
            "cave_pumpkin" => Def::CavePumpkin,
            "pond_with_waterfall" => Def::PondWithWaterfall,
            "obsidian_boulder" => Def::ObsidianBoulder,
            "obsidian_pillar_basement" => Def::ObsidianPillarBasement,
            "big_aurora_crystal" => Def::BigAuroraCrystal,
            "smaragdant_crystal" => Def::SmaragdantCrystal,
            "glow_pillar_feature" => Def::GlowingPillars { radius: radius() },
            "hydralux_feature" => Def::Hydraluxes { radius: radius() },
            "lanceleaf_feature" => Def::Lanceleaves { radius: radius() },
            "menger_sponge_feature" => Def::MengerSponges { radius: radius() },
            "blue_vine_feature" => Def::BlueVines { radius: radius() },
            "filalux_feature" => Def::Filaluxes { radius: radius() },
            "end_lily_feature" => Def::EndLilies { radius: radius() },
            "end_lotus_feature" => Def::EndLotuses { radius: radius() },
            "end_lotus_leaf_feature" => Def::EndLotusLeaves { radius: radius() },
            "single_plant_feature" => Def::SinglePlants { plant: provider(0), radius: body.at(1).int(), terrain: body.at(2).boolean() },
            "underwater_plant_feature" => Def::UnderwaterPlants { plant: provider(0), radius: body.at(1).int(), chance: UNDERWATER_CHANCE },
            "charnia_feature" => Def::UnderwaterPlants { plant: provider(0), radius: body.at(1).int(), chance: CHARNIA_CHANCE },
            "single_inverted_scatter_feature" => Def::HangingPlants { plant: provider(0), radius: body.at(1).int() },
            "double_plant_feature" => Def::DoublePlants { small: provider(0), large: provider(1), radius: body.at(2).int() },
            "vine_feature" => Def::Vines { plant: provider(0), radius: body.at(1).int(), longest: body.at(2).int() },
            "wall_plant_feature" => Def::WallPlants { plant: provider(0), radius: body.at(1).int(), on_logs: false },
            "wall_plant_on_log_feature" => Def::WallPlants { plant: provider(0), radius: body.at(1).int(), on_logs: true },
            "bush_feature" => Def::Bush { leaves: provider(0), stem: provider(1) },
            "bush_with_outer_feature" => Def::BushWithOuter { leaves: provider(0), outer: provider(1), stem: provider(2) },
            "arch_feature" => Def::Arch { stone: provider(0) },
            "thin_arch_feature" => Def::ThinArch { stone: provider(0) },
            "ice_star" => Def::IceStar(IceStarDef {
                min_size: body.at(0).float(),
                max_size: body.at(1).float(),
                min_count: body.at(2).int(),
                max_count: body.at(3).int(),
            }),
            "ore_layer" => Def::OreLayer(OreLayerDef {
                state: state_id(body.at(0)).get(),
                radius: body.at(1).float(),
                min_y: body.at(2).int(),
                max_y: body.at(3).int(),
            }),
            "single_block_feature" => Def::SingleBlock(provider(0)),
            "stalactite_feature" => {
                Def::Stalactite(StalactiteDef { ceiling: body.at(0).boolean(), block: provider(1), allowed_ground: predicate(body.at(2)) })
            }
            "stalactite_cluster" => Def::StalactiteCluster(StalactiteClusterDef {
                radius: int_def(body.at(0)),
                density: float_def(body.at(1)),
                pair_chance: body.at(2).float(),
                floor: self.feature(body.at(3)),
                ceiling: self.feature(body.at(4)),
            }),
            "cave_surface_coat" => Def::CaveSurfaceCoat(CoatDef {
                replaceable: block_set(body.at(0)),
                protected: block_set(body.at(1)),
                min_y: body.at(2).int(),
                max_y: body.at(3).int(),
                shell_depth: body.at(4).int(),
            }),
            _ => unreachable!("every feature type of Better End is ported, but not {kind}"),
        }
    }
}
