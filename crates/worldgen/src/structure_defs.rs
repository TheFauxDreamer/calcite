use calcite_data::Spawner;
use calcite_nbt::Tag;

use crate::HeightmapKind;
use crate::biome::Biome;
use crate::definition::DefId;
use crate::feature::defs::{HeightDef, PlacedId, ProviderDef};
use crate::names::NameId;
use crate::template::TemplateId;

pub type PoolId = NameId;

pub enum BiomeSetDef {
    Tag(&'static str),
    List(&'static [Biome]),
}

const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";

impl BiomeSetDef {
    pub fn biomes(&self) -> Vec<Biome> {
        match self {
            BiomeSetDef::Tag(tag) => calcite_data::tags().get(BIOME_REGISTRY, tag).unwrap_or(&[]).iter().map(|&id| id as Biome).collect(),
            BiomeSetDef::List(biomes) => biomes.to_vec(),
        }
    }
}

pub struct StructureSetDef {
    pub name: &'static str,
    pub placement: PlacementDef,
    pub entries: &'static [SelectionDef],
}

pub struct SelectionDef {
    pub structure: u16,
    pub weight: i32,
}

pub struct PlacementDef {
    pub locate_offset: [i32; 3],
    pub reduction: ReductionMethod,
    pub frequency: f32,
    pub salt: i32,
    pub exclusion: Option<ExclusionDef>,
    pub kind: PlacementKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReductionMethod {
    Default,
    LegacyType1,
    LegacyType2,
    LegacyType3,
}

pub struct ExclusionDef {
    pub other_set: u16,
    pub chunk_count: i32,
}

pub enum PlacementKind {
    RandomSpread { spacing: i32, separation: i32, triangular: bool },
    ConcentricRings { distance: i32, spread: i32, count: i32, preferred_biomes: BiomeSetDef },
    DimensionOrigin,
}

pub struct SpawnOverrideDef {
    pub category: usize,
    pub pieces: bool,
    pub spawns: &'static [Spawner],
}

pub struct StructureDef {
    pub name: &'static str,
    pub biomes: BiomeSetDef,
    pub step: &'static str,
    pub terrain_adaptation: TerrainAdjustment,
    pub spawn_overrides: &'static [SpawnOverrideDef],
    pub kind: StructureKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TerrainAdjustment {
    None,
    Bury,
    BeardThin,
    BeardBox,
    Encapsulate,
}

pub enum StructureKind {
    Jigsaw(JigsawStructureDef),
    BuriedTreasure,
    DesertPyramid,
    EndCity,
    Fortress,
    Igloo,
    JungleTemple,
    WoodlandMansion,
    OceanMonument,
    Stronghold,
    SwampHut,
    Mineshaft { mesa: bool },
    NetherFossil { height: HeightDef },
    OceanRuin { warm: bool, large_probability: f32, cluster_probability: f32 },
    RuinedPortal { setups: &'static [PortalSetupDef] },
    Shipwreck { beached: bool },
    Aether(AetherStructure),
    BetterEnd(BetterEndStructure),
}

/// The Aether's structures, which it builds in code.
pub enum AetherStructure {
    BronzeDungeon(BronzeDungeonDef),
    SilverDungeon(SilverDungeonDef),
    GoldDungeon(GoldDungeonDef),
    LargeAercloud { blocks: SavedProvider, size: i32, range_y: i32 },
    RuinedPortal { setups: &'static [GlowstoneSetupDef] },
}

/// Better End's structures, which it builds in code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BetterEndStructure {
    EndBridge,
    EndLake,
    EndLakeNormal,
    EndLakeRare,
    EternalPortal,
    GiantIceStar,
    GiantMossyGlowshroom,
    Megalake,
    MegalakeSmall,
    Mountain,
    PaintedMountain,
    SmallIsland,
    SulphuricCave,
}

impl BetterEndStructure {
    /// In the order of their structure types in `codecs::structures`.
    pub const ALL: [BetterEndStructure; 13] = [
        BetterEndStructure::EndBridge,
        BetterEndStructure::EndLake,
        BetterEndStructure::EndLakeNormal,
        BetterEndStructure::EndLakeRare,
        BetterEndStructure::EternalPortal,
        BetterEndStructure::GiantIceStar,
        BetterEndStructure::GiantMossyGlowshroom,
        BetterEndStructure::Megalake,
        BetterEndStructure::MegalakeSmall,
        BetterEndStructure::Mountain,
        BetterEndStructure::PaintedMountain,
        BetterEndStructure::SmallIsland,
        BetterEndStructure::SulphuricCave,
    ];

    pub fn java_class(self) -> &'static str {
        match self {
            BetterEndStructure::EndBridge => "EndBridgeStructure",
            BetterEndStructure::EndLake => "EndLakeStructure",
            BetterEndStructure::EndLakeNormal => "EndLakeNormalStructure",
            BetterEndStructure::EndLakeRare => "EndLakeRareStructure",
            BetterEndStructure::EternalPortal => "EternalPortalStructure",
            BetterEndStructure::GiantIceStar => "GiantIceStarStructure",
            BetterEndStructure::GiantMossyGlowshroom => "GiantMossyGlowshroomStructure",
            BetterEndStructure::Megalake => "MegaLakeStructure",
            BetterEndStructure::MegalakeSmall => "MegaLakeSmallStructure",
            BetterEndStructure::Mountain => "MountainStructure",
            BetterEndStructure::PaintedMountain => "PaintedMountainStructure",
            BetterEndStructure::SmallIsland => "SmallIslandStructure",
            BetterEndStructure::SulphuricCave => "EndSulphuricCaveStructure",
        }
    }
}

/// A processor list and how a piece that uses it saves it.
#[derive(Clone, Copy, Debug)]
pub struct SavedProcessors {
    pub list: u16,
    pub tag: &'static Tag,
}

/// A block state provider and how a piece that uses it saves it.
#[derive(Clone, Copy)]
pub struct SavedProvider {
    pub provider: &'static ProviderDef,
    pub tag: &'static Tag,
}

pub struct BronzeDungeonDef {
    pub max_rooms: i32,
    pub above_bottom: i32,
    pub below_top: i32,
    pub rooms: SavedProcessors,
    pub tunnels: SavedProcessors,
    pub boss: SavedProcessors,
}

pub struct SilverDungeonDef {
    pub max_y: i32,
    pub below_terrain: i32,
    pub above_terrain: i32,
    pub min_y: i32,
    pub range_y: i32,
    pub rooms: SavedProcessors,
    pub floors: SavedProcessors,
    pub boss: SavedProcessors,
}

pub struct GoldDungeonDef {
    pub stub_count: i32,
    pub below_terrain: i32,
    pub min_y: i32,
    pub range_y: i32,
    pub island_foliage: PlacedId,
    pub stub_foliage: PlacedId,
    pub islands: SavedProcessors,
    pub tunnels: SavedProcessors,
    pub boss: SavedProcessors,
}

pub struct GlowstoneSetupDef {
    pub placement: PortalPlacement,
    pub air_pocket_probability: f32,
    pub mossiness: f32,
    pub overgrown: bool,
    pub vines: bool,
    pub replace_with_holystone: bool,
    pub weight: f32,
}

impl AetherStructure {
    pub fn java_class(&self) -> &'static str {
        match self {
            AetherStructure::BronzeDungeon(_) => "BronzeDungeonStructure",
            AetherStructure::SilverDungeon(_) => "SilverDungeonStructure",
            AetherStructure::GoldDungeon(_) => "GoldDungeonStructure",
            AetherStructure::LargeAercloud { .. } => "LargeAercloudStructure",
            AetherStructure::RuinedPortal { .. } => "GlowstoneRuinedPortalStructure",
        }
    }
}

impl StructureKind {
    /// The package of the class `java_class` names.
    pub fn java_package(&self) -> &'static str {
        match self {
            StructureKind::Jigsaw(JigsawStructureDef { modded: Some(_), .. }) => "com.faboslav.friendsandfoes.common.world.structures",
            StructureKind::BetterEnd(_) => "org.betterx.betterend.world.structures.features",
            StructureKind::Aether(_) => "com.aetherteam.aether.world.structure",
            _ => "net.minecraft.world.level.levelgen.structure.structures",
        }
    }

    pub fn java_class(&self) -> &'static str {
        match self {
            StructureKind::Jigsaw(jigsaw) => jigsaw.modded.map_or("JigsawStructure", ModdedJigsaw::java_class),
            StructureKind::BuriedTreasure => "BuriedTreasureStructure",
            StructureKind::DesertPyramid => "DesertPyramidStructure",
            StructureKind::EndCity => "EndCityStructure",
            StructureKind::Fortress => "NetherFortressStructure",
            StructureKind::Igloo => "IglooStructure",
            StructureKind::JungleTemple => "JungleTempleStructure",
            StructureKind::WoodlandMansion => "WoodlandMansionStructure",
            StructureKind::OceanMonument => "OceanMonumentStructure",
            StructureKind::Stronghold => "StrongholdStructure",
            StructureKind::SwampHut => "SwampHutStructure",
            StructureKind::Mineshaft { .. } => "MineshaftStructure",
            StructureKind::NetherFossil { .. } => "NetherFossilStructure",
            StructureKind::OceanRuin { .. } => "OceanRuinStructure",
            StructureKind::RuinedPortal { .. } => "RuinedPortalStructure",
            StructureKind::Shipwreck { .. } => "ShipwreckStructure",
            StructureKind::Aether(structure) => structure.java_class(),
            StructureKind::BetterEnd(structure) => structure.java_class(),
        }
    }
}

/// The mods' jigsaw structures, which place as vanilla's jigsaw does after their own checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModdedJigsaw {
    /// Friends & Foes' `CitadelStructure`, which also needs open air above its start.
    Citadel,
    IceologerCabin,
    IllusionerShack,
    IllusionerTrainingGrounds,
}

impl ModdedJigsaw {
    pub fn java_class(self) -> &'static str {
        match self {
            ModdedJigsaw::Citadel => "CitadelStructure",
            ModdedJigsaw::IceologerCabin => "IceologerCabinStructure",
            ModdedJigsaw::IllusionerShack => "IllusionerShackStructure",
            ModdedJigsaw::IllusionerTrainingGrounds => "IllusionerTrainingGroundsStructure",
        }
    }
}

pub struct JigsawStructureDef {
    pub start_pool: PoolId,
    pub start_jigsaw_name: Option<NameId>,
    pub max_depth: i32,
    pub start_height: HeightDef,
    pub use_expansion_hack: bool,
    pub project_start_to_heightmap: Option<HeightmapKind>,
    pub max_distance: [i32; 2],
    pub pool_aliases: &'static [AliasDef],
    pub dimension_padding: Option<[i32; 2]>,
    pub apply_waterlogging: bool,
    pub modded: Option<ModdedJigsaw>,
}

pub enum AliasDef {
    Direct { alias: PoolId, target: PoolId },
    Random { alias: PoolId, targets: &'static [(PoolId, i32)] },
    RandomGroup { groups: &'static [(&'static [AliasDef], i32)] },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PortalPlacement {
    OnLandSurface,
    PartlyBuried,
    OnOceanFloor,
    InMountain,
    Underground,
    InNether,
}

pub struct PortalSetupDef {
    pub placement: PortalPlacement,
    pub air_pocket_probability: f32,
    pub mossiness: f32,
    pub overgrown: bool,
    pub vines: bool,
    pub can_be_cold: bool,
    pub replace_with_blackstone: bool,
    pub weight: f32,
}

pub struct PoolDef {
    pub fallback: PoolId,
    pub elements: &'static [ElementDef],
    pub templates: &'static [u16],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Projection {
    TerrainMatching,
    Rigid,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Corners {
    Top,
    Bottom,
    All,
}

#[derive(Debug)]
pub struct DensityPredicate {
    pub function: DefId,
    pub acceptable: [f64; 2],
    pub padding: i32,
    pub corners: Corners,
    pub required: [i32; 2],
}

#[derive(Debug)]
pub struct CornerConstraint {
    pub tag: &'static Tag,
    pub predicates: Option<&'static [DensityPredicate]>,
}

#[derive(Debug)]
pub enum ElementDef {
    Empty,
    Single {
        template: TemplateId,
        legacy: bool,
        /// World Weaver's `SingleEndPoolElement`, which is left out where there is no room for it.
        end: bool,
        projection: Projection,
        processors: u16,
        processors_tag: &'static Tag,
        override_waterlogging: Option<bool>,
        corner_constraint: Option<&'static CornerConstraint>,
    },
    Feature { feature: PlacedId, feature_tag: &'static Tag, projection: Projection, corner_constraint: Option<&'static CornerConstraint> },
    List { elements: &'static [ElementDef], projection: Projection, corner_constraint: Option<&'static CornerConstraint> },
}

impl ElementDef {
    pub fn corner_constraint(&self) -> Option<&'static CornerConstraint> {
        match self {
            ElementDef::Empty => None,
            ElementDef::Single { corner_constraint, .. } | ElementDef::Feature { corner_constraint, .. } | ElementDef::List { corner_constraint, .. } => *corner_constraint,
        }
    }
}
