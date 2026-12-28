use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::Path;

use calcite_vanilla::Vanilla;

const EXTRACTOR: &str = "build/BlockTraits.java";
const SURVIVE_CLASSES: [&str; 64] = [
    "BlockBehaviour",
    "SnowLayerBlock",
    "VegetationBlock",
    "CropBlock",
    "DoublePlantBlock",
    "PitcherCropBlock",
    "ChorusPlantBlock",
    "ChorusFlowerBlock",
    "FrogspawnBlock",
    "SmallDripleafBlock",
    "TallSeagrassBlock",
    "MushroomBlock",
    "LeafLitterBlock",
    "CarpetBlock",
    "SeaPickleBlock",
    "MangrovePropaguleBlock",
    "SugarCaneBlock",
    "CactusBlock",
    "GrowingPlantBlock",
    "SporeBlossomBlock",
    "BigDripleafBlock",
    "BigDripleafStemBlock",
    "SoulFireBlock",
    "BambooStalkBlock",
    "BambooSaplingBlock",
    "MossyCarpetBlock",
    "BaseCoralPlantTypeBlock",
    "BaseCoralWallFanBlock",
    "FireBlock",
    "CocoaBlock",
    "ShelfMushroomBlock",
    "VineBlock",
    "HangingRootsBlock",
    "MultifaceBlock",
    "BaseTorchBlock",
    "WallTorchBlock",
    "RedstoneWallTorchBlock",
    "LadderBlock",
    "WallSignBlock",
    "WallBannerBlock",
    "StandingSignBlock",
    "BannerBlock",
    "DoorBlock",
    "SpeleothemBlock",
    "FarmlandBlock",
    "FaceAttachedHorizontalDirectionalBlock",
    "LanternBlock",
    "AbstractCrystalClusterBlock",
    "TripWireHookBlock",
    "CakeBlock",
    "CandleCakeBlock",
    "CeilingHangingSignBlock",
    "CandleBlock",
    "BasePressurePlateBlock",
    "GrindstoneBlock",
    "BellBlock",
    "PistonHeadBlock",
    "BubbleColumnBlock",
    "HangingMossBlock",
    "BaseRailBlock",
    "PathBlock",
    "DiodeBlock",
    "RedstoneWireBlock",
    "ScaffoldingBlock",
];
/// Better End's own survival rules, `feature::betterend::survive`.
const BETTEREND_SURVIVE: [&str; 32] = [
    "AbstractVineBlock",
    "BaseAttachedBlock",
    "BaseChair",
    "BaseDoublePlantBlock",
    "BasePlantBlock",
    "BaseWallPlantBlock",
    "BlueVineLanternBlock",
    "BulbVineBlock",
    "BulbVineSeedBlock",
    "CavePumpkinVineBlock",
    "EndLanternBlock",
    "EndLilyBlock",
    "EndLotusLeafBlock",
    "EndUnderwaterWallPlantBlock",
    "FeatureSaplingBlock",
    "GlowingPillarLuminophorBlock",
    "HydraluxBlock",
    "HydrothermalVentBlock",
    "LanceleafBlock",
    "LargeAmaranitaBlock",
    "LumecornBlock",
    "MossyDragonBoneBlock",
    "MossyObsidian",
    "NeonCactusPlantBlock",
    "RespawnObeliskBlock",
    "SmallJellyshroomBlock",
    "SmaragdantCrystalShardBlock",
    "StalactiteBlock",
    "SulphurCrystalBlock",
    "UnderwaterPlantBlock",
    "UpDownPlantBlock",
    "VentBubbleColumnBlock",
];
const SHAPE_CLASSES: [(&str, &str); 144] = [
    ("SlabBlock", "Waterlogged"),
    ("TrapDoorBlock", "Waterlogged"),
    ("EnderChestBlock", "Waterlogged"),
    ("SignBlock", "Waterlogged"),
    ("BarrierBlock", "Waterlogged"),
    ("LightBlock", "Waterlogged"),
    ("MangroveRootsBlock", "Waterlogged"),
    ("WaterloggedTransparentBlock", "Waterlogged"),
    ("SmallDripleafBlock", "Waterlogged"),
    ("ChainBlock", "Waterlogged"),
    ("CandleBlock", "Waterlogged"),
    ("ShelfBlock", "Waterlogged"),
    ("LightningRodBlock", "Waterlogged"),
    ("CopperGolemStatueBlock", "Waterlogged"),
    ("HeavyCoreBlock", "Waterlogged"),
    ("ConduitBlock", "Waterlogged"),
    ("DecoratedPotBlock", "Waterlogged"),
    ("DriedGhastBlock", "Waterlogged"),
    ("SculkSensorBlock", "Waterlogged"),
    ("SculkShriekerBlock", "Waterlogged"),
    ("BaseRailBlock", "Waterlogged"),
    ("LeavesBlock", "Leaves"),
    ("FarmlandBlock", "Farmland"),
    ("CampfireBlock", "Campfire"),
    ("SnowyBlock", "Snowy"),
    ("LiquidBlock", "Liquid"),
    ("VegetationBlock", "Survives"),
    ("SnowLayerBlock", "Survives"),
    ("CarpetBlock", "Survives"),
    ("DoublePlantBlock", "DoublePlant"),
    ("VineBlock", "Vine"),
    ("CocoaBlock", "Cocoa"),
    ("ShelfMushroomBlock", "ShelfMushroom"),
    ("FallingBlock", "Falling"),
    ("BrushableBlock", "Brushable"),
    ("CreakingHeartBlock", "CreakingHeart"),
    ("SugarCaneBlock", "TickUnlessSurvives"),
    ("CactusBlock", "TickUnlessSurvives"),
    ("MangrovePropaguleBlock", "MangrovePropagule"),
    ("HangingRootsBlock", "HangingRoots"),
    ("HangingMossBlock", "HangingMoss"),
    ("BeehiveBlock", "Beehive"),
    ("JukeboxBlock", "Jukebox"),
    ("BambooStalkBlock", "BambooStalk"),
    ("MossyCarpetBlock", "MossyCarpet"),
    ("HugeMushroomBlock", "HugeMushroom"),
    ("SeagrassBlock", "Seagrass"),
    ("SeaPickleBlock", "SeaPickle"),
    ("SporeBlossomBlock", "SporeBlossom"),
    ("BigDripleafStemBlock", "BigDripleafStem"),
    ("MultifaceBlock", "Multiface"),
    ("SpeleothemBlock", "Speleothem"),
    ("PotentSulfurBlock", "PotentSulfur"),
    ("PathBlock", "Path"),
    ("StairBlock", "Stairs"),
    ("FenceBlock", "Fence"),
    ("IronBarsBlock", "IronBars"),
    ("WallBlock", "Wall"),
    ("ChestBlock", "Chest"),
    ("DoorBlock", "Door"),
    ("AbstractBedBlock", "Bed"),
    ("BaseTorchBlock", "StandsOnBelow"),
    ("StandingSignBlock", "StandsOnBelow"),
    ("BannerBlock", "StandsOnBelow"),
    ("FlowerPotBlock", "StandsOnBelow"),
    ("CakeBlock", "StandsOnBelow"),
    ("CandleCakeBlock", "StandsOnBelow"),
    ("WallTorchBlock", "WallTorch"),
    ("RedstoneWallTorchBlock", "WallTorch"),
    ("WallSignBlock", "HangsOnWall"),
    ("WallBannerBlock", "HangsOnWall"),
    ("TripWireHookBlock", "HangsOnWall"),
    ("LadderBlock", "Ladder"),
    ("FaceAttachedHorizontalDirectionalBlock", "FaceAttached"),
    ("FenceGateBlock", "FenceGate"),
    ("CeilingHangingSignBlock", "CeilingHangingSign"),
    ("WallHangingSignBlock", "WallHangingSign"),
    ("LanternBlock", "Lantern"),
    ("AbstractCrystalClusterBlock", "Amethyst"),
    ("AttachedStemBlock", "AttachedStem"),
    ("BambooSaplingBlock", "BambooSapling"),
    ("GrowingPlantHeadBlock", "PlantHead"),
    ("GrowingPlantBodyBlock", "PlantBody"),
    ("ChorusPlantBlock", "ChorusPlant"),
    ("ChorusFlowerBlock", "ChorusFlower"),
    ("FrogspawnBlock", "Frogspawn"),
    ("BigDripleafBlock", "BigDripleaf"),
    ("PitcherCropBlock", "PitcherCrop"),
    ("BasePressurePlateBlock", "PressurePlate"),
    ("ComparatorBlock", "Comparator"),
    ("ObserverBlock", "Observer"),
    ("ScaffoldingBlock", "Scaffolding"),
    ("BubbleColumnBlock", "BubbleColumn"),
    ("ConcretePowderBlock", "ConcretePowder"),
    ("NoteBlock", "NoteBlock"),
    ("TripWireBlock", "Tripwire"),
    ("CoralBlock", "Coral"),
    ("CoralPlantBlock", "LivingCoralPlant"),
    ("CoralFanBlock", "LivingCoralPlant"),
    ("CoralWallFanBlock", "LivingCoralWallFan"),
    ("BaseCoralPlantTypeBlock", "CoralPlant"),
    ("BaseCoralWallFanBlock", "CoralWallFan"),
    ("FireBlock", "Fire"),
    ("SoulFireBlock", "SoulFire"),
    ("CopperChestBlock", "CopperChest"),
    ("BellBlock", "Bell"),
    ("PistonHeadBlock", "PistonHead"),
    ("NetherPortalBlock", "NetherPortal"),
    ("RepeaterBlock", "Repeater"),
    ("RedstoneWireBlock", "RedstoneWire"),
    // The Aether's.
    ("AetherPortalBlock", "NetherPortal"),
    ("ChestMimicBlock", "Waterlogged"),
    ("FloatingBlock", "Falling"),
    ("TreasureChestBlock", "Waterlogged"),
    // Better End's, and its libraries'.
    ("AbstractVineBlock", "BetterEnd(BetterEnd::Vine)"),
    ("BaseAttachedBlock", "Survives"),
    ("BaseChair", "BetterEnd(BetterEnd::Chair)"),
    ("BaseDoublePlantBlock", "BetterEnd(BetterEnd::DoublePlant)"),
    ("BasePlantBlock", "Survives"),
    ("BaseWallPlantBlock", "Survives"),
    ("BlueVineLanternBlock", "Survives"),
    ("CavePumpkinVineBlock", "BetterEnd(BetterEnd::CavePumpkinVine)"),
    ("CrystalMossCoverBlock", "Waterlogged"),
    ("EndLanternBlock", "BetterEnd(BetterEnd::Lantern)"),
    ("EndLilyBlock", "BetterEnd(BetterEnd::Lily)"),
    ("EndLotusStemBlock", "Waterlogged"),
    ("org.betterx.betterend.blocks.EndPortalBlock", "BetterEnd(BetterEnd::Portal)"),
    ("EternalPedestal", "BetterEnd(BetterEnd::EternalPedestal)"),
    ("FeatureSaplingBlock", "Survives"),
    ("FurBlock", "BetterEnd(BetterEnd::Fur)"),
    ("GlowingPillarLuminophorBlock", "Survives"),
    ("HydrothermalVentBlock", "BetterEnd(BetterEnd::Vent)"),
    ("LanceleafBlock", "Survives"),
    ("LargeAmaranitaBlock", "BetterEnd(BetterEnd::LargeAmaranita)"),
    ("LumecornBlock", "Survives"),
    ("MengerSpongeBlock", "BetterEnd(BetterEnd::MengerSponge)"),
    ("NeonCactusPlantBlock", "BetterEnd(BetterEnd::NeonCactus)"),
    ("PedestalBlock", "BetterEnd(BetterEnd::Pedestal)"),
    ("RespawnObeliskBlock", "BetterEnd(BetterEnd::Obelisk)"),
    ("SilkMothNestBlock", "BetterEnd(BetterEnd::SilkMothNest)"),
    ("StalactiteBlock", "BetterEnd(BetterEnd::Stalactite)"),
    ("UnderwaterPlantBlock", "TickUnlessSurvives"),
    ("UpDownPlantBlock", "Survives"),
    ("VentBubbleColumnBlock", "BetterEnd(BetterEnd::VentBubbles)"),
];
/// The WunderLib traits this build reads nothing from: what they change is the client's, or comes from another extractor.
const OTHER_TRAITS: [&str; 6] =
    ["wunder:chest_renderer", "wunder:description", "wunder:flammable", "wunder:stripable", "wunder:tint", "wunder:valid_block_entity"];

pub fn generate(manifest_dir: &Path, vanilla: &Vanilla, out_dir: &Path) {
    let extracted = out_dir.join("block_traits.txt");
    crate::java::run(manifest_dir, vanilla, EXTRACTOR, out_dir, &[&extracted]);
    let text = fs::read_to_string(&extracted).expect("the extractor wrote its output");
    let mut out = String::new();
    let mut survive = Vec::new();
    let mut states = Vec::new();
    let mut fire = Vec::new();
    let mut unmapped = BTreeSet::new();
    let mut grounds = BTreeMap::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        match fields[..] {
            ["trait", block, "wunder:survives_on", predicate] => {
                grounds.insert(block.to_owned(), ground(predicate));
            }
            ["trait", _, other, ..] if OTHER_TRAITS.contains(&other) => {}
            ["block", block, class, place_on, tag, double, shape] => {
                let double_plant = double == "1";
                let survive_class = if BETTEREND_SURVIVE.contains(&class) { format!("BetterEnd(BetterEndSurvive::{class})") } else { class.to_owned() };
                if !SURVIVE_CLASSES.contains(&class) && !BETTEREND_SURVIVE.contains(&class) {
                    unmapped.insert(format!("canSurvive from {class}"));
                }
                let ground = grounds.get(block).map_or("None", String::as_str);
                let shape: Vec<String> = if shape == "-" { Vec::new() } else { shape.split(',').map(|class| shape_class(class, &mut unmapped)).collect() };
                survive.push(format!(
                    "SurviveRule {{ survive: SurviveClass::{survive_class}, ground: {ground}, place_on: {place_on:?}, support: {tag:?}, double_plant: {double_plant}, shape: &[{}] }}",
                    shape.join(",")
                ));
            }
            ["fire", ignite, burn, lava] => {
                let odds = |text: &str| text.parse::<u8>().expect("fire odds are a byte");
                fire.push(format!("({}, {}, {})", odds(ignite), odds(burn), lava == "1"));
            }
            ["state", flags, fluid, amount] => {
                let flags: u32 = flags.parse().expect("flags are a number");
                let fluid: u32 = fluid.parse().expect("the fluid is a number");
                let amount: u32 = amount.parse().expect("the amount is a number");
                assert!(fluid < 3 && amount <= 8 && flags & 0xFB0 == 0, "an extracted state is out of range");
                states.push(flags | fluid << 4 | amount << 8);
            }
            _ => panic!("{EXTRACTOR} wrote the unexpected line {line}"),
        }
    }
    let unmapped: Vec<String> = unmapped.into_iter().collect();
    assert!(unmapped.is_empty(), "these hooks come from classes no rule maps, so their behaviour is not ported:
{}", unmapped.join("
"));
    writeln!(out, "pub static STATE_TRAITS: [u32; {}] = {:?};", states.len(), states).unwrap();
    writeln!(out, "pub static BLOCK_SURVIVE: [SurviveRule; {}] = [{}];", survive.len(), survive.join(",")).unwrap();
    assert_eq!(fire.len(), survive.len(), "{EXTRACTOR} writes fire odds for every block");
    writeln!(out, "pub static BLOCK_FIRE: [(u8, u8, bool); {}] = [{}];", fire.len(), fire.join(",")).unwrap();
    fs::write(out_dir.join("traits.rs"), out).expect("cannot write traits.rs");
}

/// The ground of WunderLib's `survives_on` trait, a block predicate it writes without spaces.
fn ground(predicate: &str) -> String {
    let inner = predicate
        .strip_prefix("{\"predicate\":{")
        .and_then(|rest| rest.strip_suffix("}}"))
        .unwrap_or_else(|| panic!("{predicate} isn't a survives_on trait"));
    let (value, kind) = inner.rsplit_once("\"type\":").expect("a predicate names its type");
    let value = value.strip_suffix(',').unwrap_or(value);
    match kind {
        "\"minecraft:matching_block_tag\"" => format!("Some(Ground::Tag({}))", value.strip_prefix("\"tag\":").expect("a tag predicate names its tag")),
        "\"minecraft:matching_blocks\"" => {
            let blocks = value.strip_prefix("\"blocks\":").expect("a block predicate names its blocks");
            assert!(!blocks.contains('#'), "{predicate} mixes tags and blocks");
            let list = if blocks.starts_with('[') { blocks.to_owned() } else { format!("[{blocks}]") };
            format!("Some(Ground::Blocks(&{list}))")
        }
        "\"wunder:decoration_support\"" => "Some(Ground::Decoration)".to_owned(),
        _ => panic!("the survives_on predicate {predicate} isn't one this reads"),
    }
}

fn shape_class(class: &str, unmapped: &mut BTreeSet<String>) -> String {
    match SHAPE_CLASSES.iter().find(|(name, _)| *name == class) {
        Some((_, variant)) => format!("ShapeClass::{variant}"),
        None => {
            unmapped.insert(format!("updateShape from {class}"));
            String::new()
        }
    }
}
