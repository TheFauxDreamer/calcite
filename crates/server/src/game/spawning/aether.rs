//! The Aether's spawn rules (`AetherEntityTypes.registerSpawnPlacements`). The tables in `data/spawning.toml` name them
//! like vanilla's.

use std::sync::LazyLock;

use calcite_items::ItemStack;
use calcite_random::RandomSource;

use super::placement::in_block_tag;
use super::rules::{RuleContext, below, bright_enough, can_see_sky, dark_enough_in, is_block, is_spawner, mob_rule};
use super::space::{SpawnSpace, SpawnView};
use crate::game::entities::mob::SpawnReason;

const SWET_SPAWNABLE_ON: &str = "aether:swet_spawnable_on";
const COCKATRICE_SPAWNABLE_BLACKLIST: &str = "aether:cockatrice_spawnable_blacklist";
const AECHOR_PLANT_SPAWNABLE_ON: &str = "aether:aechor_plant_spawnable_on";
const AECHOR_PLANT_SPAWNABLE_DETERRENT: &str = "aether:aechor_plant_spawnable_deterrent";
const ENCHANTED_GRASS: &str = "aether:enchanted_grass";
const BLACK_BANNER: &str = "minecraft:black_banner";
const AERWHALE_ONE_IN: i32 = 40;
const ZEPHYR_ONE_IN: i32 = 11;
const COCKATRICE_ONE_IN: i32 = 3;
const AECHOR_PLANT_ONE_IN: i32 = 10;
const WHIRLWIND_MIN_BRIGHTNESS: i32 = 12;
const BANNER_RADIUS: i32 = 40;
const FLOWER_RADIUS: i32 = 10;
const ENCHANTED_FLOWER_RADIUS: i32 = 40;
/// `AetherItems.createSwetBannerItemStack`.
const SWET_BANNER: &str = r#"{id:"minecraft:black_banner",count:1,components:{
"minecraft:banner_patterns":[{pattern:"minecraft:stripe_downleft",color:"cyan"},{pattern:"minecraft:stripe_bottom",color:"cyan"},
{pattern:"minecraft:stripe_left",color:"cyan"},{pattern:"minecraft:half_horizontal",color:"black"},{pattern:"minecraft:straight_cross",color:"cyan"},
{pattern:"minecraft:border",color:"white"},{pattern:"minecraft:gradient_up",color:"light_blue"},{pattern:"minecraft:gradient",color:"light_blue"}],
"minecraft:tooltip_display":{hidden_components:["minecraft:banner_patterns"]},
"minecraft:item_name":{translate:"aether.block.aether.swet_banner",color:"gold"}}}"#;

/// `EntityUtil.wholeHitboxCanSeeSky`.
fn hitbox_sees_sky(level: &impl SpawnView, [x, y, z]: [i32; 3], radius: i32) -> bool {
    (-radius..=radius).all(|dx| (-radius..=radius).all(|dz| can_see_sky(level, [x + dx, y, z + dz])))
}

/// Natural spawning only passes one time in so many.
fn one_in<S: SpawnSpace>(context: &mut RuleContext<S>, bound: i32) -> bool {
    context.reason != SpawnReason::Natural || context.level.random().next_int_bounded(bound) == 0
}

/// `Aerwhale.checkAerwhaleSpawnRules`.
pub fn aerwhale<S: SpawnSpace>(context: &mut RuleContext<S>, kind: usize, pos: [i32; 3]) -> bool {
    let level = &*context.level;
    mob_rule(level, is_spawner(context.reason), kind, pos)
        && level.block(pos).fluid_state().is_empty()
        && bright_enough(level, pos)
        && hitbox_sees_sky(level, pos, 1)
        && one_in(context, AERWHALE_ONE_IN)
}

/// `Zephyr.checkZephyrSpawnRules`.
pub fn zephyr<S: SpawnSpace>(context: &mut RuleContext<S>, kind: usize, pos: [i32; 3]) -> bool {
    let level = &*context.level;
    mob_rule(level, is_spawner(context.reason), kind, pos) && hitbox_sees_sky(level, pos, 2) && !context.peaceful && one_in(context, ZEPHYR_ONE_IN)
}

/// `Cockatrice.checkCockatriceSpawnRules`, whose darkness test ignores thunder.
pub fn cockatrice<S: SpawnSpace>(context: &mut RuleContext<S>, kind: usize, pos: [i32; 3]) -> bool {
    mob_rule(&*context.level, is_spawner(context.reason), kind, pos)
        && dark_enough_in(context.level, pos, false)
        && !in_block_tag(COCKATRICE_SPAWNABLE_BLACKLIST, context.level.block(below(pos)))
        && !context.peaceful
        && one_in(context, COCKATRICE_ONE_IN)
}

/// `AbstractWhirlwind.checkWhirlwindSpawnRules`.
pub fn whirlwind<S: SpawnSpace>(context: &mut RuleContext<S>, kind: usize, pos: [i32; 3]) -> bool {
    let level = &*context.level;
    mob_rule(level, is_spawner(context.reason), kind, pos) && level.raw_brightness_at(pos, 0) > WHIRLWIND_MIN_BRIGHTNESS && !context.peaceful
}

/// Whether a kind of mob keeps away from armor stands in Swet Capes.
pub fn is_swet(kind: usize) -> bool {
    matches!(calcite_data::entity_types()[kind].name, "aether:blue_swet" | "aether:golden_swet")
}

/// `Swet.checkSwetSpawnRules`. The spawner itself looks for armor stands in a Swet Cape.
pub fn swet<S: SpawnSpace>(context: &mut RuleContext<S>, pos: [i32; 3]) -> bool {
    let level = &*context.level;
    in_block_tag(SWET_SPAWNABLE_ON, level.block(below(pos)))
        && bright_enough(level, pos)
        && !context.peaceful
        && (context.reason != SpawnReason::Natural || !near_swet_banner(level, pos))
}

fn near_swet_banner(level: &impl SpawnView, pos: [i32; 3]) -> bool {
    static BANNER: LazyLock<ItemStack> = LazyLock::new(|| {
        let tag = calcite_snbt::parse::<calcite_snbt::Problem>(&mut calcite_brigadier::StringReader::new(SWET_BANNER)).expect("the swet banner is valid SNBT");
        ItemStack::decode(&tag).expect("the swet banner decodes")
    });
    level
        .block_entities_near(pos, BANNER_RADIUS)
        .into_iter()
        .any(|at| is_block(level.block(at), BLACK_BANNER) && level.picked_item(at) == *BANNER)
}

/// `AechorPlant.checkAechorPlantSpawnRules`.
pub fn aechor_plant<S: SpawnSpace>(context: &mut RuleContext<S>, pos: [i32; 3]) -> bool {
    let level = &*context.level;
    in_block_tag(AECHOR_PLANT_SPAWNABLE_ON, level.block(below(pos)))
        && bright_enough(level, pos)
        && !context.peaceful
        && (context.reason != SpawnReason::Natural || (one_in(context, AECHOR_PLANT_ONE_IN) && !near_flowers(&*context.level, pos)))
}

/// `AechorPlant.inRadiusOfFlowers`: the Aether's flowers hold a block entity so this finds them, and one on enchanted
/// grass reaches further.
fn near_flowers(level: &impl SpawnView, pos: [i32; 3]) -> bool {
    level.block_entities_near(pos, ENCHANTED_FLOWER_RADIUS).into_iter().any(|at| {
        let near = (0..3).map(|axis| (at[axis] - pos[axis]).pow(2)).sum::<i32>() <= FLOWER_RADIUS * FLOWER_RADIUS;
        in_block_tag(AECHOR_PLANT_SPAWNABLE_DETERRENT, level.block(at)) && (near || in_block_tag(ENCHANTED_GRASS, level.block(below(at))))
    })
}
