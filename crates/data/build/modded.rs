//! What ported mods' own classes do, for the build's checks that refuse code no port covers. Each entry names the mod
//! code and says how the port covers it; the checks in the other build files read these tables.

/// Mob effect methods a mod overrides with what the vanilla class already does, by effect id.
pub const EFFECT_METHODS_AS_VANILLA: [(&str, &str); 4] = [
    // Better End: the End Veil acts through the enderman's own Mixin.
    ("betterend:end_veil", "shouldApplyEffectTickThisTick"),
    // Friends & Foes: ReachStatusEffect and PenguinsGlideStatusEffect return false, as MobEffect does. The glide
    // effects act through F&F's LivingEntity Mixin instead.
    ("friendsandfoes:reach", "shouldApplyEffectTickThisTick"),
    ("friendsandfoes:glide", "shouldApplyEffectTickThisTick"),
    ("friendsandfoes:penguins_glide", "shouldApplyEffectTickThisTick"),
];

/// Rules for mods' classes, as `(hook, class, rule)`: what the build's class tables (`unmapped::mapped`) give a mod's
/// class, where vanilla's tables have no row for it.
const RULES: &[(&str, &str, &str)] = &[
    // Friends & Foes' crab egg stacks and places as the turtle egg does, with its own placing, stepping, breaking and
    // hatching. Its fallOn takes a float where 26.4's takes a double, so it overrides nothing.
    ("canBeReplaced", "CrabEggBlock", "TurtleEgg"),
    ("getStateForPlacement", "CrabEggBlock", "TurtleEgg"),
    ("onPlace", "CrabEggBlock", "CrabEgg"),
    ("playerDestroy", "CrabEggBlock", "CrabEgg"),
    ("randomTick", "CrabEggBlock", "CrabEgg"),
    ("stepOn", "CrabEggBlock", "CrabEgg"),
    // Its penguin egg hatches on scheduled ticks, as the sniffer egg does.
    ("onPlace", "PenguinEggBlock", "PenguinEgg"),
    // Its copper buttons oxidise as vanilla copper does, through their own next-stage table.
    ("randomTick", "OxidizableButtonBlock", "Weathering"),
    ("useWithoutItem", "CopperButtonBlock", "CopperButton"),
    ("useWithoutItem", "OxidizableButtonBlock", "CopperButton"),
    // Simple Backpacks: using a backpack opens it.
    ("Item.use", "BackpackItem", "Backpack"),
    // Immersive Aircraft: using an aircraft places it.
    ("Item.use", "VehicleItem", "Aircraft"),
    // The Aether's chests are copies of vanilla's without the double chest, and its doorways and pillars only turn.
    ("getStateForPlacement", "ChestMimicBlock", "FacingAwayWaterlogged"),
    ("getStateForPlacement", "TreasureChestBlock", "FacingAwayWaterlogged"),
    ("getStateForPlacement", "TreasureDoorwayBlock", "FacingAway"),
    ("getStateForPlacement", "FacingPillarBlock", "FacingClicked"),
    ("the shape", "ChestMimicBlock", "Waterlogged"),
    ("the shape", "TreasureChestBlock", "Waterlogged"),
    ("affectNeighborsAfterRemoval", "TreasureChestBlock", "Container"),
    ("affectNeighborsAfterRemoval", "IncubatorBlock", "Container"),
    // Its gravitite floats: the falling block's schedule, with a tick of its own.
    ("onPlace", "FloatingBlock", "Falling"),
    ("the shape", "FloatingBlock", "Floating"),
    // Its portal breaks as the Nether's does, inside a frame of its own.
    ("the shape", "AetherPortalBlock", "NetherPortal"),
    // The item the extractor asked these for, which is none.
    ("getCloneItemStack", "AetherPortalBlock", "Item"),
    ("getCloneItemStack", "UnstableObsidianBlock", "Item"),
    // Landing on an aercloud does nothing.
    ("fallOn", "AercloudBlock", "Nothing"),
    // The Aether's blocks with code of their own, in the server's world/modded/aether.rs and game/inside/blocks.rs.
    ("canBeReplaced", "DoorwayBlock", "Doorway"),
    ("entityInside", "AercloudBlock", "Aercloud"),
    ("entityInside", "AetherPortalBlock", "AetherPortal"),
    ("entityInside", "BerryBushBlock", "AetherBerryBush"),
    ("entityInside", "BerryBushStemBlock", "AetherBerryBush"),
    ("entityInside", "BlueAercloudBlock", "BlueAercloud"),
    ("getCloneItemStack", "TreasureChestBlock", "TreasureChest"),
    ("neighborChanged", "UnstableObsidianBlock", ""),
    ("performBonemeal", "AetherGrassBlock", "AetherGrass"),
    ("performBonemeal", "BerryBushStemBlock", "BerryBushStem"),
    ("performBonemeal", "EnchantedAetherGrassBlock", "AetherGrass"),
    ("playerDestroy", "BerryBushBlock", "AetherBerryBush"),
    ("randomTick", "AetherGrassBlock", "AetherGrass"),
    ("randomTick", "BerryBushStemBlock", "BerryBushStem"),
    ("randomTick", "EnchantedAetherGrassBlock", "EnchantedAetherGrass"),
    ("randomTick", "UnstableObsidianBlock", "UnstableObsidian"),
    ("spawnAfterBreak", "ChestMimicBlock", "ChestMimic"),
    ("stepOn", "TrappedBlock", "Trapped"),
    ("useItemOn", "TreasureChestBlock", "TreasureChest"),
    ("useWithoutItem", "BerryBushBlock", "AetherBerryBush"),
    ("useWithoutItem", "ChestMimicBlock", "ChestMimic"),
    ("useWithoutItem", "CrystalFruitLeavesBlock", "CrystalFruitLeaves"),
    ("useWithoutItem", "DoorwayBlock", "AetherDoorway"),
    ("useWithoutItem", "IncubatorBlock", "Incubator"),
    ("useWithoutItem", "SunAltarBlock", "SunAltar"),
    ("useWithoutItem", "TreasureChestBlock", "TreasureChest"),
    // Items that only render differently, and the Skyroot powder snow bucket, place their block as vanilla's do.
    ("the item placement", "EntityBlockItem", "Block"),
    ("the item placement", "SkyrootSolidBucketItem", "Block"),
    // The Aether's items with code of their own, in the server's game/play/aether_items.rs. Its Skyroot buckets are
    // vanilla's but for what they fill with and empty into.
    ("Item.use", "AccessoryItem", "AetherAccessory"),
    ("Item.use", "AmbrosiumShardItem", "AetherAmbrosium"),
    ("Item.use", "GummySwetItem", "AetherGummySwet"),
    ("Item.use", "LifeShardItem", "AetherLifeShard"),
    ("Item.use", "MoaEggItem", "AetherMoaEgg"),
    ("Item.use", "ParachuteItem", "AetherParachute"),
    ("Item.use", "LoreBookItem", "AetherLoreBook"),
    ("Item.use", "CloudStaffItem", "AetherCloudStaff"),
    ("Item.use", "DartShooterItem", "AetherDartShooter"),
    ("Item.use", "HammerOfKingbdogzItem", "AetherHammer"),
    ("Item.use", "LightningKnifeItem", "AetherLightningKnife"),
    ("Item.use", "SkyrootBucketItem", "Bucket"),
    ("Item.use", "SkyrootMobBucketItem", "Bucket"),
    ("Item.useOn", "AetherPortalItem", "AetherPortalFrame"),
    ("Item.useOn", "AmbrosiumShardItem", "AetherAmbrosium"),
    ("Item.useOn", "GravititeAxeItem", "AetherGravititeTool"),
    ("Item.useOn", "GravititeHoeItem", "AetherGravititeTool"),
    ("Item.useOn", "GravititePickaxeItem", "AetherGravititeTool"),
    ("Item.useOn", "GravititeShovelItem", "AetherGravititeTool"),
    ("Item.useOn", "MoaEggItem", "AetherMoaEgg"),
    ("Item.useOn", "SkyrootSolidBucketItem", "SolidBucket"),
    ("Item.useOn", "SliderSpawnEggItem", "AetherSliderSpawnEgg"),
    ("Item.useOn", "SwetBallItem", "AetherSwetBall"),
    ("the bucket", "SkyrootBucketItem", "Plain"),
    ("the bucket", "SkyrootMobBucketItem", "Mob"),
    // Better End's classes that do what a vanilla class does.
    ("canBeReplaced", "CrystalMossCoverBlock", "Multiface"),
    // Only the unbreakable ones refuse to drop, and no explosion breaks those.
    ("dropFromExplosion", "EternalPedestal", "Plain"),
    ("dropFromExplosion", "RunedFlavolite", "Plain"),
    ("fallOn", "HydraluxPetalBlock", "Nothing"),
    ("getCloneItemStack", "EndLilyBlock", "Item"),
    ("getCloneItemStack", "EndLotusLeafBlock", "Item"),
    ("getCloneItemStack", "SpaceMarkerBlock", "Item"),
    ("getCloneItemStack", "TerrainMarkerBlock", "Item"),
    ("getStateForPlacement", "AbstractChair", "FacingAway"),
    ("getStateForPlacement", "EndStoneSmelter", "FacingAway"),
    ("getStateForPlacement", "HydrothermalVentBlock", "Waterlogged"),
    ("getStateForPlacement", "SilkMothHiveBlock", "FacingAway"),
    ("getStateForPlacement", "SilkMothNestBlock", "FacingAway"),
    ("getName", "SpaceMarkerItem", "Marker"),
    ("getName", "TerrainMarkerItem", "Marker"),
    ("randomTick", "org.betterx.betterend.blocks.EndPortalBlock", "None"),
    ("the bucket", "EndBucketItem", "Mob"),
    ("the item placement", "SpaceMarkerItem", "GameMaster"),
    ("the item placement", "TerrainMarkerItem", "GameMaster"),
    // These act on the client alone.
    ("destroy", "BrimstoneBlock", "Plain"),
    ("setPlacedBy", "BrimstoneBlock", "Nothing"),
    ("setPlacedBy", "InfusionPedestal", "Nothing"),
    ("setPlacedBy", "PedestalBlock", "Nothing"),
];

/// Better End's classes, and its libraries', whose code is in the server's `modded` modules, by hook. Each hook's rule enum
/// has a `BetterEnd` variant that names the class.
const BETTER_END: &[(&str, &[&str])] = &[
    ("affectNeighborsAfterRemoval", &["RunedFlavolite"]),
    ("entityInside", &["MurkweedBlock", "NeedlegrassBlock", "NeonCactusPlantBlock"]),
    ("getDrops", &["BaseFurnaceBlock", "EndStoneSmelter", "EternalPedestal", "FlowerPotBlock", "LeveledAnvilBlock", "PedestalBlock"]),
    ("getStateForPlacement", &[
        "BaseAttachedBlock", "BaseWallPlantBlock", "CaveMossBlock", "EndLanternBlock", "EndLotusStemBlock", "EndPathBlock", "FurBlock",
        "HelixTreeLeavesBlock", "JellyshroomCapBlock", "LargeAmaranitaBlock", "MossyGlowshroomCapBlock", "NeonCactusPlantBlock",
        "PedestalBlock", "SmaragdantCrystalShardBlock", "StalactiteBlock", "SulphurCrystalBlock", "UmbrellaTreeMembraneBlock",
    ]),
    ("onPlace", &["AbstractChair", "MengerSpongeBlock", "MengerSpongeWetBlock"]),
    ("performBonemeal", &[
        "AbstractVineBlock", "BaseDoublePlantBlock", "BasePlantBlock", "BasePlantWithAgeBlock", "CavePumpkinVineBlock", "CrystalMossCoverBlock",
        "FeatureSaplingBlock", "PottableCropBlock", "SmallAmaranitaBlock", "SmallJellyshroomBlock", "TwistedUmbrellaMossBlock",
        "TwistedUmbrellaMossTallBlock", "UmbrellaMossBlock", "UmbrellaMossTallBlock", "UnderwaterPlantBlock", "UnderwaterPlantWithAgeBlock",
    ]),
    ("playerDestroy", &["EmeraldIceBlock", "UpDownPlantBlock"]),
    ("playerWillDestroy", &["BaseChair", "MengerSpongeWetBlock", "RespawnObeliskBlock", "SilkMothNestBlock"]),
    ("randomTick", &[
        "AbstractVineBlock", "AncientEmeraldIceBlock", "BasePlantWithAgeBlock", "BaseTerrainBlock", "BrimstoneBlock",
        "BuddingSmaragdantCrystalBlock", "CaveMossBlock", "EmeraldIceBlock", "FeatureSaplingBlock", "MossyDragonBoneBlock", "MossyObsidian",
        "NeonCactusPlantBlock", "PottableCropBlock", "SilkMothHiveBlock", "SilkMothNestBlock", "UmbrellaTreeClusterEmptyBlock",
        "UnderwaterPlantWithAgeBlock",
    ]),
    ("setPlacedBy", &["BaseChair", "BaseDoublePlantBlock", "HydrothermalVentBlock", "RespawnObeliskBlock", "StalactiteBlock"]),
    ("stepOn", &["AncientEmeraldIceBlock"]),
    ("the item placement", &["BaseAnvilItem"]),
    ("the shape", &["HydrothermalVentBlock", "NeonCactusPlantBlock", "UnderwaterPlantBlock", "EndLilyBlock"]),
    ("useItemOn", &[
        "FlowerPotBlock", "InfusionPedestal", "PallidiumBlock", "PedestalBlock", "RespawnObeliskBlock", "SilkMothHiveBlock",
        "SilkMothNestBlock", "UmbrellaTreeClusterBlock",
    ]),
    ("useWithoutItem", &["AbstractChair", "BaseChair", "BaseTerrainBlock", "CaveMossBlock", "EndStoneSmelter", "UmbrellaTreeClusterBlock"]),
];

/// Better End classes whose shape update needs nothing beyond `feature::betterend` in the world generator crate.
const BETTER_END_SHAPES: &[&str] = &[
    "AbstractVineBlock", "BaseAttachedBlock", "BaseChair", "BaseDoublePlantBlock", "BasePlantBlock", "BaseWallPlantBlock", "BlueVineLanternBlock",
    "CavePumpkinVineBlock", "CrystalMossCoverBlock", "EndLanternBlock", "EndLotusStemBlock", "EternalPedestal", "FeatureSaplingBlock", "FurBlock",
    "GlowingPillarLuminophorBlock", "LanceleafBlock", "LargeAmaranitaBlock", "LumecornBlock", "MengerSpongeBlock", "PedestalBlock",
    "RespawnObeliskBlock", "SilkMothNestBlock", "StalactiteBlock", "UpDownPlantBlock", "VentBubbleColumnBlock", "org.betterx.betterend.blocks.EndPortalBlock",
];

/// Hooks of a mod still being ported, as `(hook, class, stand-in)`: until its row in `RULES` or a table of its own
/// lands, the class does what the vanilla stand-in does. The build warns while any row is used; a finished port has none.
const PENDING: &[(&str, &str, &str)] = &[
    // Better End's guidebook, rituals and End portals are milestone 7 of docs/BETTER-END-PLAN.md.
    ("Item.use", "GuideBookItem", "Item"),
    ("destroy", "PedestalBlock", "Block"),
    ("entityInside", "org.betterx.betterend.blocks.EndPortalBlock", "BlockBehaviour"),
];

pub fn pending(hook: &str, class: &str) -> Option<&'static str> {
    PENDING.iter().find(|(known, name, _)| *known == hook && *name == class).map(|(_, _, stand_in)| *stand_in)
}

pub fn rule(hook: &str, class: &str) -> Option<&'static str> {
    if let Some((_, _, rule)) = RULES.iter().find(|(known, name, _)| *known == hook && *name == class) {
        return Some(rule);
    }
    if hook == "the shape" && BETTER_END_SHAPES.contains(&class) {
        return Some("Keep");
    }
    let short = class.strip_prefix("org.betterx.betterend.blocks.").unwrap_or(class);
    let ported = BETTER_END.iter().any(|(known, classes)| *known == hook && classes.contains(&short));
    ported.then(|| &*Box::leak(format!("BetterEnd(BetterEndBlock::{short})").into_boxed_str()))
}
