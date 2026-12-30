
use calcite_data::{entity_types, env_ids, mob_categories, mob_category};

use super::tuning::tuning;
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::pos_hash::PosMap;

pub type ChunkPos = (i32, i32);

#[derive(Clone, Copy)]
pub struct SpawnPlayer {
    pub connection: Option<ConnectionId>,
    pub position: [f64; 3],
    pub area: Aabb,
    pub spectator: bool,
    pub creative: bool,
    pub alive: bool,
}

const ZONE_SHIFT: i32 = 3;
const LANES: usize = 4;

struct Near {
    x: f64,
    z: f64,
    player: usize,
}

#[derive(Default)]
struct Positions {
    lanes: Vec<[[f64; LANES]; 3]>,
}

impl Positions {
    fn of(players: &[SpawnPlayer]) -> Positions {
        let mut lanes: Vec<[[f64; LANES]; 3]> = Vec::with_capacity(players.len().div_ceil(LANES));
        for (at, player) in players.iter().filter(|player| !player.spectator).enumerate() {
            if at % LANES == 0 {
                lanes.push([[f64::INFINITY; LANES]; 3]);
            }
            for (axis, position) in lanes[at / LANES].iter_mut().zip(player.position) {
                axis[at % LANES] = position;
            }
        }
        Positions { lanes }
    }

    fn nearest_sqr(&self, [x, y, z]: [f64; 3]) -> f64 {
        let mut nearest = [f64::INFINITY; LANES];
        for [xs, ys, zs] in &self.lanes {
            for lane in 0..LANES {
                let [dx, dy, dz] = [xs[lane] - x, ys[lane] - y, zs[lane] - z];
                let distance = dx * dx + dy * dy + dz * dz;
                nearest[lane] = if distance < nearest[lane] { distance } else { nearest[lane] };
            }
        }
        nearest.into_iter().fold(f64::INFINITY, |least, each| if each < least { each } else { least })
    }
}

pub struct NearPlayers {
    chunk_count: i32,
    players: Vec<SpawnPlayer>,
    positions: Positions,
    zones: PosMap<ChunkPos, Vec<Near>>,
}

impl NearPlayers {
    pub fn new(level: &Level, players: &[SpawnPlayer]) -> NearPlayers {
        NearPlayers::with(level.chunk_map.spawn_candidate_count() as i32, players.to_vec())
    }

    #[cfg(test)]
    pub fn only(players: Vec<SpawnPlayer>) -> NearPlayers {
        NearPlayers::with(0, players)
    }

    fn with(chunk_count: i32, players: Vec<SpawnPlayer>) -> NearPlayers {
        let reach_chunks = (tuning().natural.spawn_block_distance_sqr.sqrt() / 16.0).ceil() as i32;
        let span = (reach_chunks + (1 << ZONE_SHIFT) - 1) >> ZONE_SHIFT;
        let mut zones: PosMap<ChunkPos, Vec<Near>> = PosMap::default();
        for (index, player) in players.iter().enumerate().filter(|(_, player)| !player.spectator) {
            let [x, _, z] = player.position;
            let [zone_x, zone_z] = [x, z].map(|axis| (calcite_java::mth::floor(axis) >> 4) >> ZONE_SHIFT);
            for near_x in zone_x - span..=zone_x + span {
                for near_z in zone_z - span..=zone_z + span {
                    zones.entry((near_x, near_z)).or_default().push(Near { x, z, player: index });
                }
            }
        }
        let positions = Positions::of(&players);
        NearPlayers { chunk_count, players, positions, zones }
    }

    fn close(&self, (x, z): ChunkPos) -> impl Iterator<Item = usize> + '_ {
        let limit = tuning().natural.spawn_block_distance_sqr;
        let [center_x, center_z] = [x, z].map(|axis| f64::from((axis << 4) + 8));
        self.zones.get(&(x >> ZONE_SHIFT, z >> ZONE_SHIFT)).into_iter().flatten().filter_map(move |near| {
            let (dx, dz) = (center_x - near.x, center_z - near.z);
            (dx * dx + dz * dz < limit).then_some(near.player)
        })
    }

    pub fn all(&self) -> &[SpawnPlayer] {
        &self.players
    }

    pub fn chunk_count(&self) -> i32 {
        self.chunk_count
    }

    pub fn nearest_sqr(&self, position: [f64; 3]) -> Option<f64> {
        (!self.positions.lanes.is_empty()).then(|| self.positions.nearest_sqr(position))
    }

    pub fn close_for_spawning(&self, players_nearby: Option<bool>, chunk: ChunkPos) -> bool {
        players_nearby.unwrap_or_else(|| self.any_close(chunk))
    }

    pub fn any_close(&self, chunk: ChunkPos) -> bool {
        self.close(chunk).next().is_some()
    }
}

struct LocalCaps {
    categories: usize,
    counts: Vec<i32>,
    any_full: Vec<bool>,
    full: Vec<usize>,
    watching: usize,
}

impl LocalCaps {
    fn new(players: &NearPlayers) -> LocalCaps {
        let categories = mob_categories().len();
        let any_full = mob_categories().iter().map(|category| category.max <= 0).collect();
        let watching = players.all().iter().filter(|player| !player.spectator).count();
        LocalCaps { categories, counts: vec![0; players.all().len() * categories], any_full, full: vec![0; categories], watching }
    }

    fn add(&mut self, level: &Level, players: &NearPlayers, chunk: ChunkPos, category: usize) {
        if !level.chunk_map.is_spawn_candidate(chunk) {
            return;
        }
        let max = mob_categories()[category].max;
        for player in players.close(chunk) {
            let count = &mut self.counts[player * self.categories + category];
            *count += 1;
            self.any_full[category] |= *count >= max;
            self.full[category] += usize::from(*count == max);
        }
    }

    fn can_spawn(&self, players: &NearPlayers, candidate: ChunkPos, category: usize) -> bool {
        if !self.any_full[category] {
            return true;
        }
        if self.full[category] == self.watching {
            return false;
        }
        let max = mob_categories()[category].max;
        players.close(candidate).any(|player| self.counts[player * self.categories + category] < max)
    }
}

pub struct SpawnState {
    chunk_count: i32,
    counts: Vec<i32>,
    charges: Vec<([i32; 3], f64)>,
    caps: LocalCaps,
    last_checked: Option<([i32; 3], usize)>,
    last_charge: f64,
}

pub struct Counted {
    pub kind: usize,
    pub category: usize,
    pub block: [i32; 3],
    pub mob: bool,
}

pub fn spawn_charge(level: &Level, kind: usize, block: [i32; 3]) -> Option<(f64, f64)> {
    if !level.environment.may_cost_spawn(kind) {
        return None;
    }
    let spawns = level.block_attribute(env_ids::NATURAL_MOB_SPAWNS, block);
    let cost = spawns.spawns().cost(kind as u16)?;
    Some((cost.charge, cost.energy_budget))
}

impl SpawnState {
    pub fn new(level: &Level, players: &NearPlayers, counted: impl Iterator<Item = Counted>) -> SpawnState {
        let mut state = SpawnState {
            chunk_count: players.chunk_count(),
            counts: vec![0; mob_categories().len()],
            charges: Vec::new(),
            caps: LocalCaps::new(players),
            last_checked: None,
            last_charge: 0.0,
        };
        for entity in counted {
            let chunk = (entity.block[0] >> 4, entity.block[2] >> 4);
            if !level.chunk_map.is_full(chunk) || level.loaded_chunk(chunk.0, chunk.1).is_none() {
                continue;
            }
            if let Some((charge, _)) = spawn_charge(level, entity.kind, entity.block) {
                state.add_charge(entity.block, charge);
            }
            if entity.mob {
                state.caps.add(level, players, chunk, entity.category);
            }
            state.counts[entity.category] += 1;
        }
        state
    }

    fn add_charge(&mut self, block: [i32; 3], charge: f64) {
        if charge != 0.0 {
            self.charges.push((block, charge));
        }
    }

    fn energy_change(&self, [x, y, z]: [i32; 3], charge: f64) -> f64 {
        if charge == 0.0 {
            return 0.0;
        }
        let mut change = 0.0;
        for &([px, py, pz], point) in &self.charges {
            let [dx, dy, dz] = [f64::from(px - x), f64::from(py - y), f64::from(pz - z)];
            let distance = dx * dx + dy * dy + dz * dz;
            change += if distance == 0.0 { f64::INFINITY } else { point / distance.sqrt() };
        }
        change * charge
    }

    pub fn can_spawn_global(&self, category: usize) -> bool {
        let max = mob_categories()[category].max * self.chunk_count / tuning().natural.cap_chunk_area;
        self.counts[category] < max
    }

    pub fn can_spawn_local(&self, players: &NearPlayers, category: usize, candidate: ChunkPos) -> bool {
        self.caps.can_spawn(players, candidate, category)
    }

    pub fn can_spawn(&mut self, level: &Level, kind: usize, block: [i32; 3]) -> bool {
        self.last_checked = Some((block, kind));
        let Some((charge, budget)) = spawn_charge(level, kind, block) else {
            self.last_charge = 0.0;
            return true;
        };
        self.last_charge = charge;
        self.energy_change(block, charge) <= budget
    }

    pub fn after_spawn(&mut self, level: &Level, players: &NearPlayers, kind: usize, block: [i32; 3]) {
        let category = mob_category(entity_types()[kind].category).expect("every entity type has a category");
        let charge = if self.last_checked == Some((block, kind)) {
            self.last_charge
        } else {
            spawn_charge(level, kind, block).map_or(0.0, |(charge, _)| charge)
        };
        self.add_charge(block, charge);
        self.counts[category] += 1;
        self.caps.add(level, players, (block[0] >> 4, block[2] >> 4), category);
    }
}
