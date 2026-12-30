//! Friends & Foes' `ServerWorldMixin`: after each block-ticking chunk's `tickChunk`, in a thunderstorm, another
//! one-in-100000 roll of the level's random for lightning there; with mobs on and a draw under the place's
//! difficulty, the strike is for show and leaves a zombie horse trap. Unlike vanilla's skeleton trap, a lightning
//! rod below doesn't stop it.

use calcite_data::entity_type_id;
use calcite_data::game_rule_ids::SPAWN_MOBS;
use calcite_random::RandomSource;

use super::natural::Spawning;
use super::rules::is_thundering;
use super::state::NearPlayers;
use super::thunder::ThunderRules;
use crate::game::Game;
use crate::game::entities::create_entity;
use crate::game::entities::mob::friendsandfoes::zombie_horse;
use crate::game::shared::next_id;
use crate::world::random_ticks::ChunkTickRules;
use crate::world::{Level, World};

const THUNDER_ONE_IN: i32 = 100_000;
const TRAP_SCALE: f64 = 0.01;
const ZOMBIE_HORSE: &str = "minecraft:zombie_horse";

fn storms(level: &Level) -> bool {
    level.weather.is_raining() && is_thundering(level)
}

impl Game {
    /// The level's block-ticking chunks, with F&F's roll after each where it is on.
    pub(in crate::game) fn tick_ticking_chunks(&mut self, level: usize, rules: &ChunkTickRules) {
        let trapping = crate::modded::friendsandfoes::present() && crate::modded::friendsandfoes::config::config().enable_zombie_horse_trap;
        let here = &mut self.shared.world.levels[level];
        // The roll waits for a thunderstorm; without one the chunks can be passed many at a time.
        if !(trapping && storms(here)) {
            here.tick_random_chunks(rules, None);
            return;
        }
        let players = NearPlayers::new(&self.shared.world.levels[level], &self.spawn_players(level));
        let difficulty = self.shared.difficulty();
        let spawn_mobs = self.shared.world.rules.boolean(SPAWN_MOBS);
        let (world, ids) = self.shared.world_and_ids();
        let respawn = world.spawn_within(level);
        let World { levels, clocks, .. } = world;
        let thunder = ThunderRules { difficulty, spawn_mobs, clocks };
        let entities = &mut self.entities[level];
        let mut spawned = Vec::new();
        let mut after = |here: &mut Level, chunk: (i32, i32)| {
            let mut spawning = Spawning { level: here, respawn, entities: &mut *entities, players: &players, difficulty, clocks, ids, spawned: Vec::new() };
            spawning.tick_fnf_zombie_trap(chunk, &thunder);
            spawned.append(&mut spawning.spawned);
        };
        levels[level].tick_random_chunks(rules, Some(&mut after));
        for id in spawned {
            self.start_tracking_entity(level, id, None);
        }
    }
}

impl Spawning<'_> {
    fn tick_fnf_zombie_trap(&mut self, (chunk_x, chunk_z): (i32, i32), rules: &ThunderRules) {
        let level = &mut *self.level;
        if !(storms(level) && level.random.next_int_bounded(THUNDER_ONE_IN) == 0) {
            return;
        }
        let start = level.block_random_pos([chunk_x << 4, 0, chunk_z << 4]);
        let pos = self.lightning_target(start);
        if !self.level.is_raining_at(pos) {
            return;
        }
        let trap = rules.spawn_mobs && self.level.random.next_double() < f64::from(self.effective_difficulty(pos, rules)) * TRAP_SCALE;
        if trap {
            self.spawn_zombie_horse_trap(pos);
        }
        self.spawn_bolt(pos, trap);
    }

    fn spawn_zombie_horse_trap(&mut self, [x, y, z]: [i32; 3]) {
        let Some(mut horse) = entity_type_id(ZOMBIE_HORSE).and_then(|kind| create_entity(kind, next_id(self.ids))) else {
            return;
        };
        zombie_horse::arm(&mut horse);
        horse.snap_to([f64::from(x), f64::from(y), f64::from(z)]);
        let id = horse.id;
        self.entities.insert(horse);
        self.spawned.push(id);
    }
}
