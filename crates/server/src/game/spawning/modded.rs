//! Spawn rules mods register for their mobs (`SpawnPlacements.register`), where no vanilla predicate fits. The tables
//! in `data/spawning.toml` name them like vanilla's.

use calcite_random::RandomSource;

use super::placement::in_block_tag;
use super::rules::{RuleContext, above, below, bright_enough, can_see_sky, can_see_sky_from_below_water, is_block, is_spawner};
use super::space::{SpawnSpace, SpawnView};
use crate::game::entities::mob::SpawnReason;

const CRABS_SPAWNABLE_ON: &str = "friendsandfoes:crabs_spawnable_on";
const CRAB_BURROW_SPOT_BLOCKS: &str = "friendsandfoes:crab_burrow_spot_blocks";
const GLARES_SPAWNABLE_ON: &str = "friendsandfoes:glares_spawnable_on";
const GRASS_BLOCK: &str = "minecraft:grass_block";
const PLANKS: &str = "minecraft:planks";
const MINESHAFTS: &str = "#minecraft:mineshaft";
/// Glares and rascals keep below this height, whatever the sea level.
const GLARE_MAX_Y: i32 = 63;
const RASCAL_MAX_Y: i32 = 63;
const GLARE_MIN_BRIGHTNESS: i32 = 5;
const BARNACLE_DEPTH: i32 = 5;
const BARNACLE_OPEN_ONE_IN: i32 = 16;

/// Friends & Foes' `CrabEntity.canSpawn`: on its spawn blocks, which must also be ones its eggs hatch on, in light.
pub fn crab(level: &impl SpawnView, pos: [i32; 3]) -> bool {
    let ground = level.block(below(pos));
    in_block_tag(CRABS_SPAWNABLE_ON, ground) && in_block_tag(CRAB_BURROW_SPOT_BLOCKS, ground) && bright_enough(level, pos)
}

/// Friends & Foes' `MoobloomEntity.canSpawn`: on a grass block itself, not the animals' tag, in light.
pub fn moobloom(level: &impl SpawnView, pos: [i32; 3]) -> bool {
    is_block(level.block(below(pos)), GRASS_BLOCK) && bright_enough(level, pos)
}

/// Friends & Foes' `GlareEntity.canSpawn`: below height 63, under cover, on its blocks, with some light.
pub fn glare(level: &impl SpawnView, pos: [i32; 3]) -> bool {
    pos[1] < GLARE_MAX_Y
        && in_block_tag(GLARES_SPAWNABLE_ON, level.block(below(pos)))
        && !can_see_sky(level, pos)
        && level.raw_brightness_at(pos, 0) > GLARE_MIN_BRIGHTNESS
}

/// Friends & Foes' `BarnacleEntity.canSpawn`: over water; from a spawner, anywhere; otherwise in water at night, deep
/// below sea level, and under cover or one time in 16.
pub fn barnacle<S: SpawnSpace>(context: &mut RuleContext<S>, pos: [i32; 3]) -> bool {
    if context.peaceful || !context.level.block(below(pos)).fluid().is_water() {
        return false;
    }
    if is_spawner(context.reason) {
        return true;
    }
    let level = &mut *context.level;
    level.block(pos).fluid().is_water()
        && level.dark_outside()
        && pos[1] < level.sea_level() - BARNACLE_DEPTH
        && (level.random().next_int_bounded(BARNACLE_OPEN_ONE_IN) == 0 || !can_see_sky_from_below_water(level, pos))
}

/// Friends & Foes' `RascalEntity.canSpawn`: anywhere but by natural spawning, which needs a dim, covered spot below
/// height 63 beside planks, inside a mineshaft's pieces.
pub fn rascal(level: &impl SpawnView, reason: SpawnReason, pos: [i32; 3]) -> bool {
    if reason != SpawnReason::Natural {
        return true;
    }
    let [x, y, z] = pos;
    let beside_planks = [below(pos), above(pos), [x, y, z - 1], [x - 1, y, z], [x, y, z + 1], [x + 1, y, z]]
        .into_iter()
        .any(|side| in_block_tag(PLANKS, level.block(side)));
    y <= RASCAL_MAX_Y
        && !can_see_sky(level, pos)
        && level.raw_brightness_at(pos, 0) != 0
        && beside_planks
        && level.has_structure_piece_of(pos, &[MINESHAFTS])
}

/// Friends & Foes' `IceologerSpawner` and `IllusionerSpawner`, which it adds to the overworld's custom spawners after
/// vanilla's, in that order. Each is a lone patrolling illager that tries every 12000 to 12999 ticks, in daylight from
/// the fifth day, half the time, beside a random player away from villages, in biomes tagged for it.
#[derive(Default)]
pub struct IllagerSpawners {
    iceologer: i32,
    illusioner: i32,
}

const ILLAGER_DELAY: i32 = 12000;
const ILLAGER_DELAY_SPREAD: i32 = 1000;
const ILLAGER_FIRST_DAY: i64 = 5;
const ILLAGER_DISTANCE: i32 = 24;
const ILLAGER_REACH: i32 = 10;
const ILLAGER_VILLAGE_SECTIONS: i32 = 2;
const DAY_TICKS: i64 = 24000;

struct Illager {
    kind: &'static str,
    biomes: &'static str,
}

const ICEOLOGER: Illager = Illager { kind: "friendsandfoes:iceologer", biomes: "friendsandfoes:has_iceologer" };
const ILLUSIONER: Illager = Illager { kind: "friendsandfoes:illusioner", biomes: "friendsandfoes:has_illusioner" };

/// F&F's `PatrolSpawnerMixin`: in a patrol, the first member that stands in a biome for F&F's illusioner, or else for its
/// iceologer, is one in place of the pillager just made, once a tick.
pub(super) fn patrol_swap(level: &crate::world::Level, pos: [i32; 3], swapped: &mut bool) -> Option<usize> {
    if *swapped || !crate::modded::friendsandfoes::present() {
        return None;
    }
    let config = crate::modded::friendsandfoes::config::config();
    let kind = if super::rules::in_biome_tag(level, ILLUSIONER.biomes, pos) && config.enable_illusioner && config.enable_illusioner_spawn {
        ILLUSIONER.kind
    } else if super::rules::in_biome_tag(level, ICEOLOGER.biomes, pos) && config.enable_iceologer && config.enable_iceologer_spawn {
        ICEOLOGER.kind
    } else {
        return None;
    };
    *swapped = true;
    calcite_data::entity_type_id(kind)
}

impl IllagerSpawners {
    pub fn tick(&mut self, world: &mut super::custom::CustomWorld) {
        if !crate::modded::friendsandfoes::present() {
            return;
        }
        let config = crate::modded::friendsandfoes::config::config();
        tick_illager(&mut self.iceologer, world, &ICEOLOGER, config.enable_iceologer_spawn);
        tick_illager(&mut self.illusioner, world, &ILLUSIONER, config.enable_illusioner && config.enable_illusioner_spawn);
    }
}

fn tick_illager(cooldown: &mut i32, world: &mut super::custom::CustomWorld, illager: &Illager, enabled: bool) {
    if !world.rules.spawn_enemies || !enabled {
        return;
    }
    let here = &mut *world.level;
    *cooldown -= 1;
    if *cooldown > 0 {
        return;
    }
    *cooldown += ILLAGER_DELAY + here.random.next_int_bounded(ILLAGER_DELAY_SPREAD);
    let day = here.game_time() / DAY_TICKS;
    if day < ILLAGER_FIRST_DAY || here.is_dark_outside() || here.random.next_int_bounded(2) != 0 {
        return;
    }
    if world.watchers.is_empty() {
        return;
    }
    let watcher = world.watchers[here.random.next_int_bounded(world.watchers.len() as i32) as usize];
    if watcher.spectator || super::custom::close_to_village(here, watcher.block, ILLAGER_VILLAGE_SECTIONS) {
        return;
    }
    let mut offset = || {
        let distance = ILLAGER_DISTANCE + here.random.next_int_bounded(ILLAGER_DISTANCE);
        if here.random.next_boolean() { -distance } else { distance }
    };
    let (x, z) = (offset(), offset());
    let [bx, by, bz] = watcher.block;
    let mut pos = [bx + x, by, bz + z];
    if !super::custom::has_chunks_around(here, pos, ILLAGER_REACH) || !super::rules::in_biome_tag(&*here, illager.biomes, pos) {
        return;
    }
    pos[1] = here.height(calcite_world::HeightmapKind::MotionBlockingNoLeaves, pos[0], pos[2]);
    world.spawn_lone_illager(illager.kind, pos);
}

impl super::custom::CustomWorld<'_> {
    /// The end of `IllagerSpawner.tick`: on a free spot dim enough for a patrol, a patrolling illager that leads no one but
    /// heads somewhere all the same, as F&F calls `findPatrolTarget` on it.
    fn spawn_lone_illager(&mut self, kind: &str, pos: [i32; 3]) {
        let Some(kind) = calcite_data::entity_type_id(kind) else {
            return;
        };
        let here = &*self.level;
        if !super::placement::is_valid_empty_spawn_block(here, pos, kind)
            || here.brightness(calcite_lighting::LightLayer::Block, pos) > super::tuning::tuning().light.patrol_max_block_light
        {
            return;
        }
        if self.rules.difficulty == 0 || !super::placement::is_valid_spawn(here, [pos[0], pos[1] - 1, pos[2]], kind) {
            return;
        }
        let Some(mut entity) = crate::game::entities::create_entity(kind, crate::game::shared::next_id(self.ids)) else {
            return;
        };
        crate::game::entities::mob::find_patrol_target(&mut entity);
        entity.snap_to(pos.map(f64::from));
        let hazard = crate::game::entities::mob::Hazard { difficulty: self.rules.difficulty, effective: self.effective_difficulty(pos) };
        let biome = self.level.biome_id(pos);
        let (spot, random) = crate::game::entities::mob::Spot::at(self.level, pos);
        let circumstances = crate::game::entities::mob::Circumstances { biome, reason: SpawnReason::Patrol, hazard, spot };
        crate::game::entities::mob::finalize_spawn_in(&mut entity, &circumstances, random, &mut None, &mut crate::game::entities::mob::NoHost);
        self.spawned.push(entity.id);
        self.entities.insert(entity);
    }
}
