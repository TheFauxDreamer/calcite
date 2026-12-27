//! What ported mods' own classes do, for the build's checks that refuse code no port covers. Each entry names the mod
//! code and says how the port covers it; the checks in the other build files read these tables.

/// Mob effect methods a mod overrides with what the vanilla class already does, by effect id.
pub const EFFECT_METHODS_AS_VANILLA: [(&str, &str); 3] = [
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
];

/// Hooks of a mod still being ported, as `(hook, class, stand-in)`: until its row in `RULES` or a table of its own
/// lands, the class does what the vanilla stand-in does. The build warns while any row is used; a finished port has none.
const PENDING: &[(&str, &str, &str)] = &[];

pub fn pending(hook: &str, class: &str) -> Option<&'static str> {
    PENDING.iter().find(|(known, name, _)| *known == hook && *name == class).map(|(_, _, stand_in)| *stand_in)
}

pub fn rule(hook: &str, class: &str) -> Option<&'static str> {
    RULES.iter().find(|(known, name, _)| *known == hook && *name == class).map(|(_, _, rule)| *rule)
}
