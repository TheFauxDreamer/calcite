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
];

pub fn rule(hook: &str, class: &str) -> Option<&'static str> {
    RULES.iter().find(|(known, name, _)| *known == hook && *name == class).map(|(_, _, rule)| *rule)
}
