use std::cell::Cell;

use calcite_data::{entity_types, mob_categories, mob_category, spawn_type};
use calcite_physics::entity_can_stand_on;
use calcite_world::Clocks;

use super::obstruction::{Obstacles, check_spawn_obstruction};
use super::state::{NearPlayers, SpawnPlayer, SpawnState};
use super::tuning::tuning;
use crate::game::entities::mob::aether::worn::in_swet_cape;
use crate::game::entities::mob::friendsandfoes::illusioner_swap;
use crate::game::entities::mob::{
    CAMEL_HUSK, Circumstances, EQUINE_MAX_CLUSTER_SIZE, HAPPY_GHAST_MAX_CLUSTER_SIZE, Hazard, Jockey, MobKind, SpawnReason, Spot, finalize_spawn_in, remove_when_far_away, walk_target,
};
use crate::game::entities::{Behavior, Entities, Entity, StoreHost, seat};
use crate::game::entity_collisions::no_hard_collision;
use crate::game::shared::next_id;
use crate::physics::{Aabb, Dimensions, Fluids, no_collision_in, no_collision_in_for};
use crate::world::Level;
use crate::world::level_random::LevelRandom;

const HUSK: &str = "minecraft:husk";
const SWET_CAPE_RADIUS: f64 = 40.0;

pub struct Spawning<'a> {
    pub level: &'a mut Level,
    pub respawn: Option<[i32; 3]>,
    pub entities: &'a mut Entities,
    pub players: &'a NearPlayers,
    pub difficulty: u8,
    pub clocks: &'a Clocks,
    pub ids: &'a Cell<i32>,
    pub spawned: Vec<i32>,
}

impl Spawning<'_> {
    fn add(&mut self, entity: Entity) {
        self.spawned.push(entity.id);
        self.entities.insert(entity);
    }

    pub(super) fn add_seated(&mut self, mut entity: Entity, jockey: Option<Jockey>) {
        let seated = seat(&mut *self.entities, &mut entity, jockey);
        for mount in seated.before {
            self.add(mount);
        }
        self.add(entity);
        if let Some(rider) = seated.after {
            self.add(rider);
        }
    }

    pub(super) fn room_for(&self, kind: usize, block: [i32; 3]) -> bool {
        let area = spawn_box(kind, [f64::from(block[0]) + 0.5, f64::from(block[1]), f64::from(block[2]) + 0.5]);
        no_collision_among(self.level, self.entities, area)
    }

    /// F&F's `SpawnHelperMixin`: its illusioner spawns in a vanilla one's place, which is then not added.
    pub(super) fn swap_illusioner(&mut self, original: &mut Entity) -> bool {
        let Some(mut swap) = illusioner_swap::replacement(original, next_id(self.ids)) else {
            return false;
        };
        let ids = self.ids;
        let (spawn, random, store) = self.circumstances(&swap);
        let mut host = StoreHost { store, ids, jockey: None };
        finalize_spawn_in(&mut swap, &spawn, random, &mut None, &mut host);
        self.add(swap);
        true
    }

    /// `Swet.inRadiusOfSwetCape`: armor stands in one keep swets away.
    pub(super) fn near_swet_cape(&self, pos: [i32; 3]) -> bool {
        let area = Aabb::of_block(pos).inflate([SWET_CAPE_RADIUS - 0.5; 3]);
        self.entities.search(&area).into_iter().filter_map(|id| self.entities.get(id)).any(|entity| {
            matches!(&entity.behavior, Behavior::Mob(mob) if matches!(mob.kind, MobKind::ArmorStand(_)) && in_swet_cape(mob))
        })
    }

    pub(super) fn circumstances(&mut self, entity: &Entity) -> (Circumstances<'_>, &mut LevelRandom, &Entities) {
        let block = entity.body.position.map(|value| value.floor() as i32);
        let hazard = Hazard { difficulty: self.difficulty, effective: self.level.effective_difficulty(self.difficulty, self.clocks, block) };
        let camel_husk_room = entity.definition().name == HUSK && calcite_data::entity_type_id(CAMEL_HUSK).is_some_and(|kind| self.room_for(kind, block));
        let biome = self.level.biome_id(block);
        let (mut spot, random) = Spot::at(self.level, block);
        spot.camel_husk_room = camel_husk_room;
        (Circumstances { biome, reason: SpawnReason::Natural, hazard, spot }, random, &*self.entities)
    }
}

impl Obstacles for Spawning<'_> {
    type View = Level;

    fn view(&self) -> &Level {
        self.level
    }

    fn unobstructed(&self, area: &Aabb) -> bool {
        unobstructed_among(self.entities, self.players.all(), area)
    }

    fn no_collision_for(&self, entity: &Entity, area: Aabb) -> bool {
        no_collision_in_for(self.level, area, &entity.collision_context())
    }

    fn can_stand_on(&self, entity: &Entity, block: [i32; 3]) -> bool {
        entity_can_stand_on(self.level.block(block), &*self.level, block, &entity.collision_context())
    }
}

pub fn no_collision_among(level: &Level, entities: &Entities, area: Aabb) -> bool {
    no_hard_collision(entities, &area, None) && no_collision_in(level, area, Fluids::Pass)
}

pub fn unobstructed_among(entities: &Entities, players: &[SpawnPlayer], area: &Aabb) -> bool {
    let entities = entities.search(area).into_iter().filter_map(|id| entities.get(id)).filter(|other| other.blocks_building()).map(Entity::bounding_box);
    let players = players.iter().filter(|player| !player.spectator).map(|player| player.area);
    entities.chain(players).all(|blocker: Aabb| !blocker.intersects(area))
}

pub trait Budget {
    fn can_spawn(&mut self, level: &Level, kind: usize, block: [i32; 3]) -> bool;
    fn after_spawn(&mut self, level: &Level, players: &NearPlayers, kind: usize, block: [i32; 3]);
}

impl Budget for SpawnState {
    fn can_spawn(&mut self, level: &Level, kind: usize, block: [i32; 3]) -> bool {
        SpawnState::can_spawn(self, level, kind, block)
    }

    fn after_spawn(&mut self, level: &Level, players: &NearPlayers, kind: usize, block: [i32; 3]) {
        SpawnState::after_spawn(self, level, players, kind, block);
    }
}

pub(super) fn spawn_box(kind: usize, [x, y, z]: [f64; 3]) -> Aabb {
    let definition = &entity_types()[kind];
    let scale = spawn_type(kind).scale;
    Dimensions { width: scale * definition.width, height: scale * definition.height, eye_height: 0.0 }.area([x, y, z])
}

pub(super) fn despawn_distance_sqr(kind: usize) -> Option<f64> {
    let category = mob_category(entity_types()[kind].category)?;
    let distance = f64::from(mob_categories()[category].despawn_distance);
    Some(distance * distance)
}

pub(super) fn max_cluster_size(kind: &MobKind) -> i32 {
    match kind {
        MobKind::Fauna(fauna) => fauna.max_cluster_size(),
        MobKind::Nether(nether) => nether.max_cluster_size(),
        MobKind::Aquatic(crate::game::entities::mob::Aquatic::Fish(fish)) => Some(fish.max_school_size()),
        MobKind::Equine(_) => Some(EQUINE_MAX_CLUSTER_SIZE),
        MobKind::HappyGhast(_) => Some(HAPPY_GHAST_MAX_CLUSTER_SIZE),
        MobKind::Raider(raider) => raider.max_cluster_size(),
        MobKind::Fnf(fnf) => fnf.max_cluster_size(),
        MobKind::Aether(aether) => aether.max_cluster_size(),
        _ => None,
    }
    .unwrap_or(tuning().natural.max_cluster_size)
}

pub(super) fn max_group_size_reached(kind: &MobKind, _size: i32) -> bool {
    matches!(kind, MobKind::Aquatic(crate::game::entities::mob::Aquatic::Fish(fish)) if !fish.school)
}

impl Spawning<'_> {
    pub(super) fn valid_for_mob(&self, entity: &Entity, player_distance_sqr: f64) -> bool {
        let Behavior::Mob(mob) = &entity.behavior else {
            return false;
        };
        if despawn_distance_sqr(entity.kind).is_some_and(|limit| player_distance_sqr > limit) && remove_when_far_away(&mob.kind, (&entity.data, entity.tick_count), player_distance_sqr) {
            return false;
        }
        let block = entity.body.position.map(|value| value.floor() as i32);
        walk_target(&mob.kind)(self.level, block) >= 0.0 && check_spawn_obstruction(entity, self)
    }
}
