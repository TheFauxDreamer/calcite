use std::cell::Cell;

use calcite_data::{entity_type_id, poi_types, tags};
use calcite_lighting::LightLayer;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_world::{Clocks, HeightmapKind, Occupancy};

use super::placement::{is_spawn_position_ok, is_valid_empty_spawn_block, is_valid_spawn};
use super::tuning::tuning;
use crate::game::entities::mob::{self, Circumstances, Hazard, NoHost, SpawnReason, Spot, finalize_spawn_in, lead_patrol};
use crate::game::entities::{Behavior, Entities, create_entity};
use crate::game::shared::next_id;
use crate::physics::Aabb;
use crate::world::Level;

const POI_TYPES: &str = "minecraft:point_of_interest_type";
const VILLAGE: &str = "minecraft:village";
const HOME: &str = "minecraft:home";
const VILLAGE_SECTIONS: i32 = 1;
const PEACEFUL: u8 = 0;

pub struct CustomSpawners {
    phantoms: i32,
    patrols: i32,
    cats: i32,
    pub(super) trader: super::trader::TraderSpawner,
    pub(super) siege: super::siege::VillageSiege,
    pub(super) modded: super::modded::IllagerSpawners,
}

impl CustomSpawners {
    pub fn new() -> CustomSpawners {
        CustomSpawners {
            phantoms: 0,
            patrols: 0,
            cats: 0,
            trader: super::trader::TraderSpawner::new(),
            siege: super::siege::VillageSiege::default(),
            modded: super::modded::IllagerSpawners::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Watcher {
    pub block: [i32; 3],
    pub spectator: bool,
    pub alive: bool,
    pub rest: i32,
}

pub struct CustomRules<'a> {
    pub difficulty: u8,
    pub spawn_enemies: bool,
    pub spawn_phantoms: bool,
    pub spawn_patrols: bool,
    pub clocks: &'a Clocks,
}

pub struct CustomWorld<'a> {
    pub level: &'a mut Level,
    pub entities: &'a mut Entities,
    pub watchers: &'a [Watcher],
    pub ids: &'a Cell<i32>,
    pub rules: CustomRules<'a>,
    pub spawned: Vec<i32>,
}

pub(super) fn has_chunks_around(level: &Level, [x, _, z]: [i32; 3], reach: i32) -> bool {
    ((x - reach) >> 4..=(x + reach) >> 4).all(|chunk_x| ((z - reach) >> 4..=(z + reach) >> 4).all(|chunk_z| level.loaded_chunk(chunk_x, chunk_z).is_some()))
}

pub(crate) fn is_village_poi(kind: u16) -> bool {
    tags().get(POI_TYPES, VILLAGE).is_some_and(|village| village.contains(&u32::from(kind)))
}

pub(crate) fn close_to_village(level: &Level, [x, y, z]: [i32; 3], sections: i32) -> bool {
    level.poi.borrow().sections_to_village((x >> 4, y >> 4, z >> 4), &is_village_poi) <= sections
}

pub(crate) fn is_village(level: &Level, block: [i32; 3]) -> bool {
    close_to_village(level, block, VILLAGE_SECTIONS)
}

fn in_structure(level: &Level, pos: [i32; 3], entry: &str) -> bool {
    level.has_structure_piece_of(pos, &[entry])
}

fn far_offset(random: &mut LegacyRandom, distance: i32, spread: i32) -> i32 {
    let distance = distance + random.next_int_bounded(spread);
    if random.next_boolean() { -distance } else { distance }
}

impl CustomSpawners {
    pub fn tick(&mut self, world: &mut CustomWorld) {
        self.tick_phantoms(world);
        self.tick_patrols(world);
        self.tick_cats(world);
    }

    fn tick_phantoms(&mut self, world: &mut CustomWorld) {
        if !world.rules.spawn_enemies || !world.rules.spawn_phantoms {
            return;
        }
        let custom = &tuning().custom;
        self.phantoms -= 1;
        if self.phantoms > 0 {
            return;
        }
        let here = &mut *world.level;
        self.phantoms += (custom.phantom_delay + here.random.next_int_bounded(custom.phantom_delay)) * custom.ticks_per_second;
        if here.sky_darken < custom.phantom_darkness && here.dimension_type.has_skylight {
            return;
        }
        for watcher in world.watchers.iter().filter(|watcher| !watcher.spectator) {
            world.try_phantoms(watcher);
        }
    }

    fn tick_patrols(&mut self, world: &mut CustomWorld) {
        if !world.rules.spawn_enemies || !world.rules.spawn_patrols {
            return;
        }
        let custom = &tuning().custom;
        self.patrols -= 1;
        if self.patrols > 0 {
            return;
        }
        let here = &mut *world.level;
        self.patrols += custom.patrol_delay + here.random.next_int_bounded(custom.patrol_delay_spread);
        if here.is_dark_outside() || here.dimension_type.has_fixed_time {
            return;
        }
        if here.random.next_int_bounded(custom.patrol_one_in) != 0 || world.watchers.is_empty() {
            return;
        }
        let watcher = world.watchers[here.random.next_int_bounded(world.watchers.len() as i32) as usize];
        if watcher.spectator || close_to_village(here, watcher.block, custom.village_sections) {
            return;
        }
        let x = far_offset(&mut here.random, custom.patrol_distance, custom.patrol_distance);
        let z = far_offset(&mut here.random, custom.patrol_distance, custom.patrol_distance);
        world.place_patrol([watcher.block[0] + x, watcher.block[1], watcher.block[2] + z]);
    }

    fn tick_cats(&mut self, world: &mut CustomWorld) {
        let custom = &tuning().custom;
        self.cats -= 1;
        if self.cats > 0 {
            return;
        }
        self.cats = custom.cat_delay;
        let alive: Vec<&Watcher> = world.watchers.iter().filter(|watcher| watcher.alive).collect();
        if alive.is_empty() {
            return;
        }
        let here = &mut *world.level;
        let watcher = alive[here.random.next_int_bounded(alive.len() as i32) as usize];
        let x = far_offset(&mut here.random, custom.cat_distance, custom.cat_distance_spread);
        let z = far_offset(&mut here.random, custom.cat_distance, custom.cat_distance_spread);
        let spawn = [watcher.block[0] + x, watcher.block[1], watcher.block[2] + z];
        let Some(cat) = entity_type_id(&custom.cat) else {
            return;
        };
        if !has_chunks_around(here, spawn, custom.loaded_reach) || !is_spawn_position_ok(here, cat, spawn) {
            return;
        }
        if close_to_village(here, spawn, custom.village_sections) {
            let homes = poi_types().iter().position(|kind| kind.name == HOME).map(|index| index as u16);
            let housed = here.poi.borrow_mut().count_in_range(&|kind| Some(kind) == homes, spawn, custom.cat_village_radius, Occupancy::IsOccupied) > custom.cat_village_homes;
            if housed && world.cats_around(cat, spawn, custom.cat_village_radius) < custom.cat_village_cats {
                world.spawn_cat(cat, spawn, false);
            }
        } else if in_structure(here, spawn, &custom.cat_huts) && world.cats_around(cat, spawn, custom.cat_hut_radius) == 0 {
            world.spawn_cat(cat, spawn, true);
        }
    }
}

impl CustomWorld<'_> {
    pub(super) fn effective_difficulty(&self, pos: [i32; 3]) -> f32 {
        self.level.effective_difficulty(self.rules.difficulty, self.rules.clocks, pos)
    }

    fn try_phantoms(&mut self, watcher: &Watcher) {
        let custom = &tuning().custom;
        let pos = watcher.block;
        let sky = self.level.dimension_type.has_skylight;
        if sky && !(pos[1] >= self.level.sea_level && self.level.brightness(LightLayer::Sky, pos) >= custom.full_sky) {
            return;
        }
        let effective = self.effective_difficulty(pos);
        let here = &mut *self.level;
        if effective <= here.random.next_float() * custom.phantom_difficulty_roll {
            return;
        }
        if here.random.next_int_bounded(watcher.rest.max(1)) < custom.phantom_rest_ticks {
            return;
        }
        let up = custom.phantom_height + here.random.next_int_bounded(custom.phantom_height_spread);
        let east = -custom.phantom_reach + here.random.next_int_bounded(custom.phantom_reach * 2 + 1);
        let south = -custom.phantom_reach + here.random.next_int_bounded(custom.phantom_reach * 2 + 1);
        let spawn = [pos[0] + east, pos[1] + up, pos[2] + south];
        let Some(phantom) = entity_type_id(&custom.phantom) else {
            return;
        };
        if !is_valid_empty_spawn_block(&*here, spawn, phantom) {
            return;
        }
        let count = 1 + here.random.next_int_bounded(i32::from(self.rules.difficulty) + 1);
        let hazard = Hazard { difficulty: self.rules.difficulty, effective };
        let mut group = None;
        for _ in 0..count {
            let Some(mut entity) = create_entity(phantom, next_id(self.ids)) else {
                continue;
            };
            entity.snap_to([f64::from(spawn[0]) + 0.5, f64::from(spawn[1]), f64::from(spawn[2]) + 0.5]);
            let biome = self.level.biome_id(spawn);
            let (spot, random) = Spot::at(self.level, spawn);
            let circumstances = Circumstances { biome, reason: SpawnReason::Natural, hazard, spot };
            finalize_spawn_in(&mut entity, &circumstances, random, &mut group, &mut NoHost);
            self.spawned.push(entity.id);
            self.entities.insert(entity);
        }
    }

    fn place_patrol(&mut self, mut spawn: [i32; 3]) {
        let custom = &tuning().custom;
        if !has_chunks_around(self.level, spawn, custom.loaded_reach) {
            return;
        }
        if !self.level.block_flag(calcite_data::env_ids::CAN_PILLAGER_PATROL_SPAWN, spawn) {
            return;
        }
        let group = self.effective_difficulty(spawn).ceil() as i32 + 1;
        let mut swapped = false;
        for index in 0..group {
            spawn[1] = self.level.height(HeightmapKind::MotionBlockingNoLeaves, spawn[0], spawn[2]);
            if !self.spawn_patrol_member(spawn, index == 0, &mut swapped) && index == 0 {
                break;
            }
            let random = &mut self.level.random;
            spawn[0] += random.next_int_bounded(custom.patrol_spread) - random.next_int_bounded(custom.patrol_spread);
            spawn[2] += random.next_int_bounded(custom.patrol_spread) - random.next_int_bounded(custom.patrol_spread);
        }
    }

    fn spawn_patrol_member(&mut self, pos: [i32; 3], leader: bool, swapped: &mut bool) -> bool {
        let custom = &tuning().custom;
        let Some(pillager) = entity_type_id(&custom.pillager) else {
            return false;
        };
        let here = &mut *self.level;
        if !is_valid_empty_spawn_block(&*here, pos, pillager) || here.brightness(LightLayer::Block, pos) > tuning().light.patrol_max_block_light {
            return false;
        }
        if self.rules.difficulty == PEACEFUL || !is_valid_spawn(&*here, [pos[0], pos[1] - 1, pos[2]], pillager) {
            return false;
        }
        let Some(mut entity) = create_entity(pillager, next_id(self.ids)) else {
            return false;
        };
        if let Some(kind) = super::modded::patrol_swap(&*self.level, pos, swapped)
            && let Some(swap) = create_entity(kind, next_id(self.ids))
        {
            entity = swap;
        }
        if leader {
            lead_patrol(&mut entity);
        }
        entity.snap_to(pos.map(f64::from));
        let hazard = Hazard { difficulty: self.rules.difficulty, effective: self.effective_difficulty(pos) };
        let biome = self.level.biome_id(pos);
        let (spot, random) = Spot::at(self.level, pos);
        finalize_spawn_in(&mut entity, &Circumstances { biome, reason: SpawnReason::Patrol, hazard, spot }, random, &mut None, &mut NoHost);
        self.spawned.push(entity.id);
        self.entities.insert(entity);
        true
    }

    fn cats_around(&self, cat: usize, [x, y, z]: [i32; 3], radius: i32) -> usize {
        let height = f64::from(tuning().custom.cat_search_height);
        let block = Aabb::new([f64::from(x), f64::from(y), f64::from(z)], [f64::from(x + 1), f64::from(y + 1), f64::from(z + 1)]);
        let area = block.inflate([f64::from(radius), height, f64::from(radius)]);
        let entities = self.entities.search(&area).into_iter().filter_map(|id| self.entities.get(id));
        entities.filter(|entity| entity.kind == cat && entity.bounding_box().intersects(&area)).count()
    }

    fn spawn_cat(&mut self, cat: usize, [x, y, z]: [i32; 3], persistent: bool) {
        let Some(mut entity) = create_entity(cat, next_id(self.ids)) else {
            return;
        };
        let origin = entity.body.block_position();
        let hazard = Hazard { difficulty: self.rules.difficulty, effective: self.effective_difficulty([x, y, z]) };
        let biome = self.level.biome_id(origin);
        let (spot, random) = Spot::at(self.level, origin);
        finalize_spawn_in(&mut entity, &Circumstances { biome, reason: SpawnReason::Natural, hazard, spot }, random, &mut None, &mut NoHost);
        if let Behavior::Mob(state) = &mut entity.behavior {
            state.persistence_required |= persistent;
        }
        entity.snap_to([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]);
        mob::face(&mut entity, 0.0);
        self.spawned.push(entity.id);
        self.entities.insert(entity);
    }
}
