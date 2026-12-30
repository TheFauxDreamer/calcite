use calcite_data::{Spawner, entity_types, spawn_type};
use calcite_random::{LegacyRandom, RandomSource};
use calcite_world::HeightmapKind;

use super::mobs::{Picked, can_spawn_at, random_spawn_at};
use super::natural::{Budget, Spawning, despawn_distance_sqr, max_cluster_size, max_group_size_reached};
use super::rules::{RuleContext, check_spawn_rules, keeps_under_surface, sample};
use super::seen::Seen;
use super::state::{ChunkPos, SpawnState};
use super::tuning::tuning;
use crate::game::entities::mob::friendsandfoes::illusioner_swap;
use crate::game::entities::mob::{SpawnGroup, SpawnReason, add_follower, finalize_spawn_in, fish_of};
use crate::game::entities::{Behavior, StoreHost, create_entity};
use crate::game::shared::next_id;
use crate::world::Ground;

const FULL_TURN: f32 = 360.0;
const PEACEFUL: u8 = 0;
const MISC: &str = "misc";

struct Pack {
    picked: Picked,
    picked_at: [i32; 3],
    kind: usize,
    reach_sqr: f64,
    summons: bool,
    hopeless: Option<ChunkPos>,
}

impl Pack {
    fn new(picked: Picked, picked_at: [i32; 3]) -> Pack {
        let kind = usize::from(picked.spawner.entity_type);
        let definition = &entity_types()[kind];
        let reach_sqr = if spawn_type(kind).far_from_player { None } else { despawn_distance_sqr(kind) };
        Pack {
            picked,
            picked_at,
            kind,
            reach_sqr: reach_sqr.unwrap_or(f64::INFINITY),
            summons: definition.category != MISC && definition.summon,
            hopeless: None,
        }
    }

    fn spawner(&self) -> &Spawner {
        &self.picked.spawner
    }
}

impl Spawning<'_> {
    pub fn spawn_for_chunk(&mut self, state: &mut SpawnState, ground: &Ground, categories: &[usize]) {
        for &category in categories {
            if state.can_spawn_local(self.players, category, ground.pos) {
                self.spawn_category_on(state, category, ground);
            }
        }
    }

    fn spawn_category_on(&mut self, budget: &mut dyn Budget, category: usize, ground: &Ground) {
        let start = self.random_pos_within(ground);
        if start[1] > self.level.min_y() {
            self.spawn_packs(budget, category, ground, start);
        }
    }

    #[cfg(test)]
    pub fn spawn_category_for_chunk(&mut self, budget: &mut dyn Budget, category: usize, chunk: ChunkPos) {
        let ground = self.level.fresh_ground(chunk);
        self.spawn_category_on(budget, category, &ground);
    }

    #[cfg(test)]
    pub fn spawn_category_for_position(&mut self, budget: &mut dyn Budget, category: usize, chunk: ChunkPos, start: [i32; 3]) {
        let ground = self.level.fresh_ground(chunk);
        self.spawn_packs(budget, category, &ground, start);
    }

    fn random_pos_within(&mut self, ground: &Ground) -> [i32; 3] {
        let level = &mut *self.level;
        let random: &mut LegacyRandom = &mut level.random;
        let x = (ground.pos.0 << 4) + random.next_int_bounded(16);
        let z = (ground.pos.1 << 4) + random.next_int_bounded(16);
        let top = ground.surface().unwrap_or_else(|| level.height(HeightmapKind::WorldSurface, x, z));
        let (min_y, lowest) = (level.min_y(), level.lowest_land());
        let mut y = level.random.next_int_between_inclusive(lowest, top.max(lowest));
        // The Aether's `NaturalSpawnerMixin`: the bottom of its land spawns nothing, as the bottom of a dimension does.
        if y == lowest {
            y = min_y;
        }
        [x, y, z]
    }

    fn right_distance(&self, home: &Ground, near: &Ground, [x, y, z]: [i32; 3], player_distance_sqr: f64) -> bool {
        let natural = &tuning().natural;
        if player_distance_sqr <= natural.min_player_distance_sqr {
            return false;
        }
        if let Some([spawn_x, spawn_y, spawn_z]) = self.respawn {
            let center = [f64::from(spawn_x) + 0.5, f64::from(spawn_y) + 0.5, f64::from(spawn_z) + 0.5];
            let [dx, dy, dz] = [center[0] - (f64::from(x) + 0.5), center[1] - f64::from(y), center[2] - (f64::from(z) + 0.5)];
            if dx * dx + dy * dy + dz * dz < natural.min_spawn_point_distance * natural.min_spawn_point_distance {
                return false;
            }
        }
        near.pos == home.pos || near.can_spawn_entities()
    }

    fn valid_for_type(&mut self, category: usize, pack: &mut Pack, near: &Ground, pos: [i32; 3]) -> bool {
        let kind = pack.kind;
        if !pack.summons {
            return false;
        }
        let mut seen = Seen { level: &mut *self.level, ground: near };
        let even = seen.is_even(pos[1]);
        if pack.picked_at != pos && !can_spawn_at(&seen, category, &pack.picked, pos) {
            return false;
        }
        if !seen.is_position_ok(kind, pos) || even && keeps_under_surface(kind) {
            pack.hopeless = even.then_some(near.pos);
            return false;
        }
        let mut context = RuleContext { level: &mut seen, players: self.players.all(), entities: Some(&*self.entities), peaceful: self.difficulty == PEACEFUL, reason: SpawnReason::Natural };
        if check_spawn_rules(&mut context, kind, pos) != Some(true) || super::aether::is_swet(kind) && self.near_swet_cape(pos) {
            return false;
        }
        self.room_for(kind, pos)
    }

    fn spawn_packs(&mut self, budget: &mut dyn Budget, category: usize, home: &Ground, start: [i32; 3]) {
        let y = start[1];
        if home.conducts(y).unwrap_or_else(|| self.level.conducts_redstone(start)) {
            return;
        }
        let mut cluster_size = 0;
        let mut near = *home;
        let natural = &tuning().natural;
        let spread = &natural.pack_spread;
        for _ in 0..natural.packs {
            let [mut x, _, mut z] = start;
            let mut pack: Option<Pack> = None;
            let mut group: Option<SpawnGroup> = None;
            let mut max = (self.level.random.next_float() * 4.0).ceil() as i32;
            let mut group_size = 0;
            let mut attempt = 0;
            while attempt < max {
                attempt += 1;
                let random: &mut LegacyRandom = &mut self.level.random;
                x += spread.draw(random) - spread.draw(random);
                z += spread.draw(random) - spread.draw(random);
                if !near.holds(x, z) {
                    near = if home.holds(x, z) { *home } else { self.level.ground_at((x >> 4, z >> 4)) };
                }
                if pack.as_ref().is_some_and(|pack| pack.hopeless == Some(near.pos)) && self.level.chunk_reads.latest_is(near.pos) {
                    continue;
                }
                let pos = [x, y, z];
                let center = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
                let Some(distance) = self.players.nearest_sqr(center) else {
                    continue;
                };
                if !self.right_distance(home, &near, pos, distance) {
                    continue;
                }
                let pack = match &mut pack {
                    Some(pack) => pack,
                    None => {
                        let Some(picked) = random_spawn_at(&mut Seen { level: &mut *self.level, ground: &near }, category, pos) else {
                            break;
                        };
                        let pack = pack.insert(Pack::new(picked, pos));
                        max = sample(pack.spawner().count, &mut *self.level.random);
                        pack
                    }
                };
                let kind = pack.kind;
                if distance > pack.reach_sqr || !self.valid_for_type(category, pack, &near, pos) || !budget.can_spawn(self.level, kind, pos) {
                    continue;
                }
                let Some(mut entity) = create_entity(kind, next_id(self.ids)).filter(|entity| matches!(entity.behavior, Behavior::Mob(_))) else {
                    return;
                };
                let yaw = self.level.random.next_float() * FULL_TURN;
                entity.body.position = center;
                entity.body.rotation = [yaw, 0.0];
                if illusioner_swap::replaces(kind) && self.swap_illusioner(&mut entity) {
                    continue;
                }
                if !self.valid_for_mob(&entity, distance) {
                    continue;
                }
                let ids = self.ids;
                let (spawn, random, store) = self.circumstances(&entity);
                let mut host = StoreHost { store, ids, jockey: None };
                finalize_spawn_in(&mut entity, &spawn, random, &mut group, &mut host);
                let jockey = host.jockey;
                if let Some(leader) = fish_of(&entity).and_then(|fish| fish.leader).and_then(|leader| self.entities.get_mut(leader)) {
                    add_follower(leader);
                }
                cluster_size += 1;
                group_size += 1;
                let Behavior::Mob(mob) = &entity.behavior else {
                    unreachable!("natural spawns are mobs");
                };
                let (cluster_limit, group_full) = (max_cluster_size(&mob.kind), max_group_size_reached(&mob.kind, group_size));
                let id = entity.id;
                self.add_seated(entity, jockey);
                let block = self.entities.get(id).map_or(pos, |entity| entity.body.block_position());
                budget.after_spawn(self.level, self.players, kind, block);
                if cluster_size >= cluster_limit {
                    return;
                }
                if group_full {
                    break;
                }
            }
        }
    }
}
