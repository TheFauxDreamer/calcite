//! Better End's spawn rules (`EndEntities.register`), put together there with BCLib's `SpawnRuleBuilder`. The tables in
//! `data/spawning.toml` name them like vanilla's.

use calcite_random::RandomSource;
use calcite_worldgen::biome::biome_names;

use super::placement::{in_block_tag, is_valid_spawn};
use super::rules::{RuleContext, below, is_block};
use super::space::{SpawnSpace, SpawnView};
use crate::physics::Aabb;

const END_STONES: &str = "wunder:surfaces/end/stones";
const WATER: &str = "minecraft:water";
/// The land biomes `EndSlimeEntity.canSpawn` compares keys with. Chorus Forest and the Megalakes are meant to have
/// rules too, but the mod compares those with the wrong class, so they never match.
const SLIME_BIOMES: [&str; 2] = ["betterend:foggy_mushroomland", "betterend:amber_land"];
const SLIME_BIOME_ONE_IN: i32 = 8;
const SLIME_WATER_ONE_IN: i32 = 4;
const WATER_REACH: i32 = 32;
const WATER_REACH_Y: i32 = 8;
const FLYING_CLEARANCE: i32 = 2;
const HOSTILE_MAX_BRIGHTNESS: i32 = 7;
/// How many of its kind a mob tolerates, and how far to each side they count.
const FLYING_NEARBY: (usize, i32) = (4, 32);
const SLIME_NEARBY: (usize, i32) = (6, 32);
const WALKER_NEARBY: (usize, i32) = (8, 64);
const SWIMMING_NEARBY: (usize, i32) = (16, 16);

/// The name of a biome by its id in the registry.
pub fn biome_name(id: u32) -> Option<&'static str> {
    biome_names().get(id as usize).copied()
}

/// `maxNearby`: counted over the level's whole height. A chunk being generated knows of no entities.
fn few_nearby<S: SpawnSpace>(context: &RuleContext<S>, kind: usize, pos: [i32; 3], (most, side): (usize, i32)) -> bool {
    let Some(entities) = context.entities else {
        return true;
    };
    let area = Aabb::of_block(pos).inflate([side, context.level.dimension().height, side].map(f64::from));
    entities.search(&area).into_iter().filter(|&id| entities.get(id).is_some_and(|entity| entity.kind == kind)).count() < most
}

/// Dragonflies and silk moths: with air down to two blocks below.
pub fn flying<S: SpawnSpace>(context: &RuleContext<S>, kind: usize, pos @ [x, y, z]: [i32; 3]) -> bool {
    let level = &*context.level;
    y >= level.min_y() + FLYING_CLEARANCE
        && (y - FLYING_CLEARANCE..=y).all(|height| level.block([x, height, z]).is_air())
        && few_nearby(context, kind, pos, FLYING_NEARBY)
}

/// End fish and cubozoas.
pub fn swimming<S: SpawnSpace>(context: &RuleContext<S>, kind: usize, pos: [i32; 3]) -> bool {
    few_nearby(context, kind, pos, SWIMMING_NEARBY)
}

pub fn shadow_walker<S: SpawnSpace>(context: &RuleContext<S>, kind: usize, pos: [i32; 3]) -> bool {
    let level = &*context.level;
    !context.peaceful
        && is_valid_spawn(level, below(pos), kind)
        && level.max_local_raw_brightness(pos) <= HOSTILE_MAX_BRIGHTNESS
        && few_nearby(context, kind, pos, WALKER_NEARBY)
}

/// The builder's rules, then `EndSlimeEntity.canSpawn`.
pub fn end_slime<S: SpawnSpace>(context: &mut RuleContext<S>, kind: usize, pos: [i32; 3]) -> bool {
    if context.peaceful || !is_valid_spawn(&*context.level, below(pos), kind) || !few_nearby(context, kind, pos, SLIME_NEARBY) {
        return false;
    }
    let level = &mut *context.level;
    if !in_block_tag(END_STONES, level.block(below(pos))) {
        return false;
    }
    let biome = level.biome_id(pos).and_then(biome_name);
    if biome.is_some_and(|name| SLIME_BIOMES.contains(&name)) {
        return level.random().next_int_bounded(SLIME_BIOME_ONE_IN) == 0;
    }
    level.random().next_int_bounded(SLIME_WATER_ONE_IN) == 0 && water_near(level, pos)
}

fn water_near(level: &impl SpawnView, [x, y, z]: [i32; 3]) -> bool {
    let around = |center: i32, reach: i32| center - reach..=center + reach;
    around(x, WATER_REACH).any(|x| around(z, WATER_REACH).any(|z| around(y, WATER_REACH_Y).any(|y| is_block(level.block([x, y, z]), WATER))))
}
