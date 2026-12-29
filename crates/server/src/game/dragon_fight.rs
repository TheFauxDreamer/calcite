use calcite_ai::PlayerGlimpse;
use calcite_data::damage_type_ids::{EXPLOSION, PLAYER_EXPLOSION};
use calcite_data::entity_type_id;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_java::uuid::uuid_to_string;
use calcite_random::RandomSource;
use calcite_worldgen::feature::defs::SpikeDef;
use calcite_worldgen::feature::spikes_for;

use super::Game;
use super::commands::Target;
use super::component;
use super::entities::mob::dragon::{self, Arena, FightView, Sighting};
use super::entities::{Behavior, CrystalLoss, create_entity, mob};
use super::play::DamageSource;
use crate::log;
use crate::messages::ConnectionId;
use crate::modded::betterend::config::changed as config;
use crate::physics::Aabb;
use crate::world::blocks::named;
use crate::world::boss_event::Outbox;
use crate::world::dragon_fight::{DragonFight, PLAYER_SCAN_INTERVAL, RespawnStage, watches};

const DRAGON_SEARCH_TICKS: i32 = 1200;
const CRYSTAL_SCAN_TICKS: i32 = 100;
const DRAGON_SPAWN: [f64; 3] = [0.0, 128.0, 0.0];
const SPAWN_BLOCK: [i32; 3] = [0, 128, 0];
const FULL_TURN: f32 = 360.0;
const LOWEST_Y: f64 = -2032.0;
const HIGHEST_Y: f64 = 2031.0;
const CRYSTAL_HIT: f32 = 10.0;
const PEACEFUL: u8 = 0;
const RESPAWN_REACH: i32 = 3;
const STANDING_REACH: i32 = 4;
const HORIZONTAL: [[i32; 3]; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];

pub fn spike_top(spike: &SpikeDef) -> Aabb {
    let (x, z, radius) = (f64::from(spike.x), f64::from(spike.z), f64::from(spike.radius));
    Aabb::new([x - radius, LOWEST_Y, z - radius], [x + radius, HIGHEST_Y, z + radius])
}

impl Game {
    fn fight(&self, level: usize) -> Option<&DragonFight> {
        self.shared.world.levels[level].dragon_fight.as_ref()
    }

    pub(super) fn fight_mut(&mut self, level: usize) -> Option<&mut DragonFight> {
        self.shared.world.levels[level].dragon_fight.as_mut()
    }

    pub(in crate::game) fn fight_view(&self, level: usize) -> Option<FightView> {
        self.fight(level).map(|fight| FightView { dragon: fight.dragon_uuid, crystals: fight.alive_crystals, previously_killed: fight.previously_killed })
    }

    pub(super) fn tick_dragon_fight(&mut self, level: usize) {
        let mut out = Outbox::new();
        let Some(fight) = self.fight_mut(level) else {
            return;
        };
        let visible = !fight.dragon_killed;
        fight.bar.set_visible(visible, &mut out);
        fight.since_player_scan += 1;
        if fight.since_player_scan >= PLAYER_SCAN_INTERVAL {
            self.update_fight_players(level, &mut out);
            if let Some(fight) = self.fight_mut(level) {
                fight.since_player_scan = 0;
            }
        }
        self.deliver_boss_bar_packets(out);
        let watched = self.fight(level).is_some_and(|fight| !fight.bar.viewers().is_empty());
        self.shared.world.levels[level].hold_dragon_arena(watched);
        if !watched {
            return;
        }
        let loaded = self.entities[level].entities_loaded();
        if !self.shared.world.levels[level].is_arena_loaded(|chunk| loaded.contains(&chunk)) {
            return;
        }
        if self.fight(level).is_some_and(|fight| fight.needs_state_scanning) {
            self.scan_fight_state(level);
            if let Some(fight) = self.fight_mut(level) {
                fight.needs_state_scanning = false;
                fight.dirty = true;
            }
        }
        if let Some(stage) = self.fight(level).and_then(|fight| fight.respawn_stage) {
            let crystals = self.respawn_crystals(level);
            if crystals.is_empty() {
                self.abort_respawn(level);
                return;
            }
            let Some(fight) = self.fight_mut(level) else {
                return;
            };
            let time = fight.respawn_time;
            fight.respawn_time += 1;
            self.tick_respawn_stage(level, stage, &crystals, time);
            if let Some(fight) = self.fight_mut(level) {
                fight.dirty = true;
            }
        }
        if self.fight(level).is_some_and(|fight| fight.dragon_killed) {
            return;
        }
        let search = self.fight_mut(level).is_some_and(|fight| {
            fight.dragon_uuid.is_none() || {
                fight.since_dragon_seen += 1;
                fight.since_dragon_seen >= DRAGON_SEARCH_TICKS
            }
        });
        if search {
            self.find_or_create_dragon(level);
            if let Some(fight) = self.fight_mut(level) {
                fight.since_dragon_seen = 0;
            }
        }
        let scan = self.fight_mut(level).is_some_and(|fight| {
            fight.since_crystals_scanned += 1;
            fight.since_crystals_scanned >= CRYSTAL_SCAN_TICKS
        });
        if scan {
            self.update_crystal_count(level);
        }
    }

    fn update_fight_players(&mut self, level: usize, out: &mut Outbox) {
        let valid: Vec<ConnectionId> = self
            .level_players(level)
            .into_iter()
            .filter(|connection| self.player(*connection).is_some_and(|player| player.is_alive() && watches(player.position())))
            .collect();
        let Some(fight) = self.fight_mut(level) else {
            return;
        };
        for connection in &valid {
            fight.bar.add_player(*connection, out);
        }
        for connection in fight.bar.viewers().to_vec() {
            if !valid.contains(&connection) {
                fight.bar.remove_player(connection, out);
            }
        }
    }

    fn living_dragons(&self, level: usize) -> Vec<(i32, u128)> {
        self.entities[level].members_in_order().filter(|entity| dragon::is_dragon(entity) && mob::health(&entity.data) > 0.0).map(|entity| (entity.id, entity.uuid)).collect()
    }

    fn scan_fight_state(&mut self, level: usize) {
        self.shared.world.load_arena_for_portal_scan(level);
        let active = self.shared.world.levels[level].scan_portal_state();
        self.send_level_events(level);
        let dragons = self.living_dragons(level);
        let mut discarded = None;
        let Some(fight) = self.fight_mut(level) else {
            return;
        };
        match dragons.first() {
            None => fight.dragon_killed = true,
            Some(&(id, uuid)) => {
                fight.dragon_uuid = Some(uuid);
                fight.dragon_killed = false;
                if !active {
                    fight.dragon_uuid = None;
                    discarded = Some(id);
                }
            }
        }
        if !fight.previously_killed && fight.dragon_killed {
            fight.dragon_killed = false;
        }
        fight.dirty = true;
        if let Some(&(id, _)) = dragons.first() {
            let described = self.entities[level].get(id).map(|entity| mob::describe(entity, &mob::Place { world: &self.shared.world, level, store: None })).unwrap_or_default();
            log::info(&format!("Found that there's a dragon still alive ({described})"));
        }
        if let Some(id) = discarded {
            log::info("But we didn't have a portal, let's remove it.");
            self.discard_entity(level, id);
        }
    }

    fn find_or_create_dragon(&mut self, level: usize) {
        match self.living_dragons(level).first() {
            None => {
                self.create_new_dragon(level);
            }
            Some(&(_, uuid)) => {
                if let Some(fight) = self.fight_mut(level) {
                    fight.dragon_uuid = Some(uuid);
                    fight.dirty = true;
                }
            }
        }
    }

    pub(in crate::game) fn create_new_dragon(&mut self, level: usize) -> Option<i32> {
        self.shared.world.levels[level].load_chunk_at(SPAWN_BLOCK);
        let kind = entity_type_id(dragon::ENDER_DRAGON)?;
        let mut entity = create_entity(kind, self.shared.next_entity_id())?;
        for _ in 0..dragon::PART_COUNT {
            self.shared.next_entity_id();
        }
        dragon::begin_fight(&mut entity);
        let yaw = self.shared.world.levels[level].random.next_float() * FULL_TURN;
        entity.snap_to(DRAGON_SPAWN);
        entity.body.rotation = [yaw, 0.0];
        let (id, uuid) = (entity.id, entity.uuid);
        self.spawn_entity(level, entity);
        if let Some(fight) = self.fight_mut(level) {
            fight.dragon_uuid = Some(uuid);
            fight.dirty = true;
        }
        Some(id)
    }

    fn crystals_in(&self, level: usize, area: &Aabb) -> Vec<i32> {
        self.entities[level].search(area).into_iter().filter(|id| self.entities[level].get(*id).is_some_and(|entity| matches!(entity.behavior, Behavior::Crystal))).collect()
    }

    pub(in crate::game) fn spike_crystals(&self, level: usize) -> Vec<Vec<i32>> {
        spikes_for(self.shared.world.levels[level].world_seed).iter().map(|spike| self.crystals_in(level, &spike_top(spike))).collect()
    }

    fn update_crystal_count(&mut self, level: usize) {
        let alive = self.spike_crystals(level).iter().map(Vec::len).sum::<usize>() as i32;
        if let Some(fight) = self.fight_mut(level) {
            fight.since_crystals_scanned = 0;
            fight.alive_crystals = alive;
        }
    }

    pub(super) fn dragon_seen(&mut self, level: usize, sighting: &Sighting) {
        let mut out = Outbox::new();
        let team = self.scoreboard.team_of(&uuid_to_string(sighting.uuid));
        let name = sighting.title.as_ref().map(|title| component::encode(&title.display(team)));
        let Some(fight) = self.fight_mut(level).filter(|fight| fight.dragon_uuid == Some(sighting.uuid)) else {
            return;
        };
        fight.bar.set_progress(sighting.progress, &mut out);
        fight.since_dragon_seen = 0;
        if let Some(name) = name {
            fight.bar.set_name(name, &mut out);
        }
        self.deliver_boss_bar_packets(out);
    }

    pub(super) fn dragon_killed(&mut self, level: usize, uuid: u128) {
        let mut out = Outbox::new();
        let Some(fight) = self.fight_mut(level).filter(|fight| fight.dragon_uuid == Some(uuid)) else {
            return;
        };
        fight.bar.set_progress(0.0, &mut out);
        fight.bar.set_visible(false, &mut out);
        let first = !fight.previously_killed;
        self.deliver_boss_bar_packets(out);
        let place = &mut self.shared.world.levels[level];
        place.spawn_exit_portal(true);
        place.spawn_new_gateway();
        if first {
            place.place_dragon_egg();
        }
        if let Some(fight) = self.fight_mut(level) {
            fight.previously_killed = true;
            fight.dragon_killed = true;
            fight.dirty = true;
        }
        self.send_level_events(level);
    }

    pub(in crate::game) fn crystal_destroyed(&mut self, level: usize, loss: &CrystalLoss) {
        let Some(fight) = self.fight(level) else {
            return;
        };
        if fight.respawn_stage.is_some() && fight.respawn_crystals.contains(&loss.uuid) {
            self.abort_respawn(level);
            return;
        }
        let dragon_uuid = fight.dragon_uuid;
        self.update_crystal_count(level);
        let Some(id) = dragon_uuid.and_then(|uuid| self.entities[level].entity_with_uuid(uuid)) else {
            return;
        };
        if self.entities[level].get(id).is_some_and(dragon::is_dragon) {
            self.dragon_feels_crystal(level, id, loss);
        }
    }

    fn crystal_player(&self, loss: &CrystalLoss, players: &[PlayerGlimpse]) -> Option<PlayerGlimpse> {
        if let Some(uuid) = loss.player {
            return players.iter().find(|player| player.uuid == uuid).copied();
        }
        if self.shared.difficulty() == PEACEFUL {
            return None;
        }
        let origin = loss.block.map(f64::from);
        let mut best: Option<(f64, PlayerGlimpse)> = None;
        for player in players.iter().filter(|player| player.seen_by_anyone && !player.invulnerable) {
            let distance = player.glimpse.distance_to_sqr(origin);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, *player));
            }
        }
        best.map(|(_, player)| player)
    }

    fn dragon_feels_crystal(&mut self, level: usize, id: i32, loss: &CrystalLoss) {
        let players = self.player_glimpses(level);
        let player = self.crystal_player(loss, &players);
        let causing = player.and_then(|player| self.culprit_of(level, player.uuid));
        let kind = if causing.is_some() { PLAYER_EXPLOSION.get() } else { EXPLOSION.get() };
        let source = DamageSource { kind, causing, direct: Some(loss.culprit.clone()), position: None, projectile_motion: None, burning_arrow: None };
        let fight = self.fight_view(level);
        let griefing = self.shared.world.rules.boolean(MOB_GRIEFING);
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        let mut effects = Vec::new();
        {
            let arena = Arena { level: &self.shared.world.levels[level], store: &self.entities[level], players: &players, teams: &self.shared.world.loot.scores, griefing, fight };
            let place = mob::Place { world: &self.shared.world, level, store: None };
            dragon::crystal_destroyed(&mut entity, (loss.id, CRYSTAL_HIT), &source, player, (&arena, &place), &mut effects);
        }
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, id, position, effects);
    }

    pub(in crate::game) fn try_respawn_dragon(&mut self, level: usize) {
        let Some(fight) = self.fight(level).filter(|fight| fight.dragon_killed && fight.respawn_stage.is_none()) else {
            return;
        };
        if config().is_some_and(|config| config.replace_portal && config.dragon_fights) {
            self.respawn_dragon_by_standing_crystals(level);
            return;
        }
        let location = match fight.exit_portal {
            Some(location) => location,
            None => {
                let place = &mut self.shared.world.levels[level];
                if place.locate_exit_portal().is_none() {
                    place.spawn_exit_portal(true);
                }
                self.send_level_events(level);
                let Some(location) = self.fight(level).and_then(|fight| fight.exit_portal) else {
                    return;
                };
                location
            }
        };
        let center = [location[0], location[1] + 1, location[2]];
        let mut crystals = Vec::new();
        for [dx, _, dz] in HORIZONTAL {
            let [x, y, z] = [center[0] + dx * RESPAWN_REACH, center[1], center[2] + dz * RESPAWN_REACH].map(f64::from);
            let found = self.crystals_in(level, &Aabb::new([x, y, z], [x + 1.0, y + 1.0, z + 1.0]));
            if found.is_empty() {
                return;
            }
            crystals.extend(found);
        }
        self.respawn_dragon(level, &crystals);
    }

    /// `EndDragonFightMixin.be_tryRespawnDragon`: a crystal on bedrock on each side of the middle, at any height.
    fn respawn_dragon_by_standing_crystals(&mut self, level: usize) {
        if self.fight(level).is_some_and(|fight| fight.exit_portal.is_none()) {
            let place = &mut self.shared.world.levels[level];
            if place.locate_exit_portal().is_none() {
                place.spawn_exit_portal(true);
            }
            self.send_level_events(level);
        }
        let mut crystals = Vec::new();
        for [dx, _, dz] in HORIZONTAL {
            let [x, z] = [dx * STANDING_REACH, dz * STANDING_REACH].map(f64::from);
            let mut found = self.crystals_in(level, &Aabb::new([x - 0.5, -254.5, z - 0.5], [x + 1.5, 255.5, z + 1.5]));
            found.retain(|&crystal| self.entities[level].get(crystal).is_some_and(|entity| {
                let [x, y, z] = entity.body.position.map(|value| value.floor() as i32);
                self.shared.world.levels[level].block([x, y - 1, z]).block() == named("minecraft:bedrock")
            }));
            if found.is_empty() {
                return;
            }
            crystals.extend(found);
        }
        self.respawn_dragon(level, &crystals);
    }

    fn respawn_dragon(&mut self, level: usize, crystals: &[i32]) {
        if !self.fight(level).is_some_and(|fight| fight.dragon_killed && fight.respawn_stage.is_none()) {
            return;
        }
        let place = &mut self.shared.world.levels[level];
        while let Some(portal) = place.locate_exit_portal() {
            place.clear_exit_portal(portal);
        }
        if let Some(fight) = place.dragon_fight.as_mut() {
            fight.respawn_stage = Some(RespawnStage::Start);
            fight.respawn_time = 0;
        }
        place.spawn_exit_portal(false);
        let uuids = crystals.iter().filter_map(|id| self.entities[level].get(*id).map(|entity| entity.uuid)).collect();
        if let Some(fight) = self.fight_mut(level) {
            fight.respawn_crystals = uuids;
            fight.dirty = true;
        }
        self.send_level_events(level);
    }

    fn respawn_crystals(&self, level: usize) -> Vec<i32> {
        let Some(fight) = self.fight(level) else {
            return Vec::new();
        };
        fight
            .respawn_crystals
            .iter()
            .filter_map(|uuid| self.entities[level].entity_with_uuid(*uuid))
            .filter(|id| self.entities[level].get(*id).is_some_and(|entity| matches!(entity.behavior, Behavior::Crystal)))
            .collect()
    }

    pub(in crate::game) fn abort_respawn(&mut self, level: usize) {
        if let Some(fight) = self.fight_mut(level) {
            fight.respawn_stage = None;
            fight.respawn_time = 0;
        }
        self.reset_spike_crystals(level);
        self.shared.world.levels[level].spawn_exit_portal(true);
        if let Some(fight) = self.fight_mut(level) {
            fight.dirty = true;
        }
        self.send_level_events(level);
    }

    pub(in crate::game) fn reset_spike_crystals(&mut self, level: usize) {
        for id in self.spike_crystals(level).into_iter().flatten() {
            if let Some(crystal) = self.entities[level].get_mut(id) {
                crystal.invulnerable = false;
            }
            self.aim_crystal(level, id, None);
        }
    }

    pub(in crate::game) fn set_respawn_stage(&mut self, level: usize, stage: RespawnStage) {
        let Some(fight) = self.fight_mut(level) else {
            return;
        };
        fight.respawn_time = 0;
        if stage != RespawnStage::End {
            fight.respawn_stage = Some(stage);
            fight.dirty = true;
            return;
        }
        fight.respawn_stage = None;
        fight.dragon_killed = false;
        let viewers = fight.bar.viewers().to_vec();
        let dragon = self.create_new_dragon(level);
        if let Some(facts) = dragon.and_then(|id| self.loot_facts(Target::Entity(level, id))) {
            for viewer in viewers {
                self.trigger_summoned(viewer, facts.clone());
            }
        }
        if let Some(fight) = self.fight_mut(level) {
            fight.dirty = true;
        }
    }
}
