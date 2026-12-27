//! What The Aether does as its players go from one dimension to another (`DimensionHooks`), and how things fall out of
//! the Aether into the dimension below it (the mod's `EntityMixin`).

use calcite_data::tagged;
use calcite_world::HeightmapKind;

use super::Game;
use super::entities::mob::is_saddled;
use super::entities::{Arriving, Behavior, Crossing, Entity, projectile_owner};
use super::play::{Arrival, Relatives, Transition, respawn_data};
use crate::messages::ConnectionId;
use crate::modded::aether::config::config;
use crate::modded::aether::player::payload;
use crate::modded::aether::present;
use crate::modded::aether::time::set_fall_ticks;
use crate::world::blocks::Pos;
use crate::world::interaction::within_border;
use crate::world::portal_kind::OVERWORLD;

const AETHER: &str = "aether:the_aether";
const AETHER_DIRT: &str = "aether:aether_dirt";
const SPAWN_SEARCH: i32 = 750;
const SPAWN_STEP: usize = 5;
const SAFE_REACH: i32 = 2;
/// North, east, south and west.
const HORIZONTAL: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];
const FALL_TICKS: i32 = 500;
const BIOMES: &str = "minecraft:worldgen/biome";
const DISPLAY_TRAVEL_TEXT: &str = "aether:display_travel_text";

/// How something turned a number of degrees by an Aether portal comes out of it: `AetherPortalBlock` gives a rotation
/// and a motion of its own where the Nether's portals keep what the traveller has.
pub(super) fn through_portal([yaw, pitch]: [f32; 2], delta: [f64; 3], turn: f32) -> ([f32; 2], [f64; 3]) {
    let delta = if turn == 0.0 { delta } else { [delta[2], delta[1], -delta[0]] };
    ([yaw + turn, pitch], delta)
}

impl Game {
    /// `EntityEvents.BEFORE_DIMENSION_CHANGE` for a player: tells every client whether to show that someone ascends to
    /// or descends from the Aether.
    pub(super) fn aether_before_travel(&mut self, id: ConnectionId, to: usize) {
        if !present() {
            return;
        }
        let config = config();
        let Some(player) = self.player(id).filter(|player| player.level_index() != to) else {
            return;
        };
        if config.spawn_in_aether && player.aether().is_some_and(|aether| aether.can_spawn_in_aether) {
            return;
        }
        let levels = &self.shared.world.levels;
        let from = &levels[player.level_index()];
        let pos = player.position().map(|axis| axis.floor() as i32);
        if !from.biome_id(pos).is_some_and(|biome| tagged(BIOMES, DISPLAY_TRAVEL_TEXT, biome)) {
            return;
        }
        let (above, below) = (&config.portal_destination_dimension, &config.portal_return_dimension);
        let leaving = match (&from.name, &levels[to].name) {
            (from, to) if from == above && to == below => Some(true),
            (from, to) if from == below && to == above => Some(false),
            _ => None,
        };
        self.send_to_everyone(&payload("aether:travel_across_dimensions", &[u8::from(leaving.is_some())]));
        if let Some(leaving) = leaving {
            self.send_to_everyone(&payload("aether:leave_aether", &[u8::from(leaving)]));
        }
    }

    fn send_to_everyone(&self, packet: &[u8]) {
        let everyone: Vec<ConnectionId> = self.in_game().map(|(id, _)| id).collect();
        for id in everyone {
            self.send_aether(id, packet.to_vec());
        }
    }

    /// The level things fall out of and the one they fall into.
    fn aether_fall(&self) -> Option<(usize, usize)> {
        if !present() {
            return None;
        }
        let config = config();
        if config.disable_falling_to_overworld || config.portal_return_dimension == config.portal_destination_dimension {
            return None;
        }
        let world = &self.shared.world;
        Some((world.level_index(&config.portal_destination_dimension)?, world.level_index(&config.portal_return_dimension)?))
    }

    /// `EntityMixin.entityFell` for a player on foot. Whether the player fell.
    pub(super) fn player_falls_from_aether(&mut self, id: ConnectionId) -> bool {
        let Some((from, to)) = self.aether_fall() else {
            return false;
        };
        let bottom = f64::from(self.shared.world.levels[from].min_y());
        let Some(player) = self.player(id).filter(|player| player.level_index() == from && player.position()[1] <= bottom && player.vehicle().is_none()) else {
            return false;
        };
        let [x, _, z] = player.position();
        let height = player.dimensions(&self.shared).height;
        let y = f64::from((self.shared.world.levels[to].max_y() + 1) as f32 - height);
        let transition = Transition {
            level: to,
            position: [x, y, z],
            rotation: player.rotation(),
            relatives: Relatives::NONE,
            missing_respawn_block: false,
            delta: Some(if player.fall_flying() && super::aether_climb::flies_across() { player.own_known_movement() } else { player.own_motion() }),
            arrival: Arrival::Quiet,
        };
        if let Some(player) = self.player_mut(id) {
            player.set_portal_cooldown();
        }
        self.change_player_dimension(id, &transition, None);
        set_fall_ticks(FALL_TICKS);
        true
    }

    /// The rest of what falls: what carries something or is saddled, and what a player shot or dropped. Looked at as the
    /// entity's turn starts, where the mod does it at the end of `Entity.tick`. Whether it fell.
    pub(super) fn entity_falls_from_aether(&mut self, level: usize, id: i32) -> bool {
        let Some((from, to)) = self.aether_fall().filter(|(from, _)| *from == level) else {
            return false;
        };
        let bottom = f64::from(self.shared.world.levels[from].min_y());
        let falls = self.entities[from].get(id).is_some_and(|entity| !entity.removed && entity.body.position[1] <= bottom && entity.vehicle.is_none() && self.falls_from_aether(entity));
        if !falls {
            return false;
        }
        let top = (self.shared.world.levels[to].max_y() + 1) as f32;
        let Some(entity) = self.entities[from].get(id) else {
            return false;
        };
        let [x, _, z] = entity.body.position;
        let crossing = Crossing {
            level: to,
            position: [x, f64::from(top - entity.size().height), z],
            rotation: entity.body.rotation,
            relatives: Relatives::NONE,
            arriving: Arriving::Command,
            delta: Some(entity.body.delta),
        };
        self.fly_across(from, id, crossing);
        true
    }

    fn falls_from_aether(&self, entity: &Entity) -> bool {
        let is_player = |uuid: u128| self.in_game().any(|(_, player)| player.uuid() == uuid);
        if !entity.passengers.is_empty() {
            return true;
        }
        match &entity.behavior {
            Behavior::Mob(_) => is_saddled(entity),
            Behavior::Item(item) => item.dropped_by.is_some_and(|owner| item.thrower.is_some_and(is_player) || self.in_game().any(|(_, player)| player.entity_id() == owner)),
            _ => projectile_owner(entity).is_some_and(is_player),
        }
    }

    /// `DimensionHooks.startInAether`: with the config on, new players start in the Aether, and come back to life there.
    pub(super) fn start_in_aether(&mut self, id: ConnectionId) {
        if !present() || !config().spawn_in_aether {
            return;
        }
        let Some(to) = self.shared.world.level_index(AETHER) else {
            return;
        };
        let Some(player) = self.player(id).filter(|player| player.aether().is_some_and(|aether| aether.can_spawn_in_aether)) else {
            return;
        };
        if self.shared.world.levels[player.level_index()].name != OVERWORLD {
            return;
        }
        let rotation = player.rotation();
        let origin = player.position().map(|axis| axis.floor() as i32);
        let spot = self.initial_aether_spawn(to, origin);
        let transition = Transition {
            level: to,
            position: spot.map(|axis| f64::from(axis) + 0.5),
            rotation,
            relatives: Relatives::NONE,
            missing_respawn_block: false,
            delta: Some([0.0; 3]),
            arrival: Arrival::Quiet,
        };
        self.change_player_dimension(id, &transition, None);
        if let Some(player) = self.player_mut(id).filter(|player| player.level_index() == to) {
            player.set_respawn(&respawn_data(AETHER.to_owned(), spot, [rotation[0], 0.0]), true);
            if let Some(aether) = player.aether_mut() {
                aether.can_spawn_in_aether = false;
            }
        }
    }

    /// `checkPositionsForInitialSpawn`: the closest open Aether dirt along the four directions.
    fn initial_aether_spawn(&mut self, level: usize, origin: Pos) -> Pos {
        if self.safe_aether_dirt(level, origin) {
            return origin;
        }
        for distance in (0..=SPAWN_SEARCH).step_by(SPAWN_STEP) {
            for [dx, dz] in HORIZONTAL {
                let spot = [origin[0] + dx * distance, origin[1], origin[2] + dz * distance];
                if self.safe_around(level, spot) {
                    return spot;
                }
                let surface = [spot[0], self.shared.world.levels[level].height(HeightmapKind::MotionBlocking, spot[0], spot[2]), spot[2]];
                if self.safe_around(level, surface) {
                    return surface;
                }
            }
        }
        origin
    }

    fn safe_around(&mut self, level: usize, [x, y, z]: Pos) -> bool {
        self.safe_aether_dirt(level, [x, y - 1, z]) && HORIZONTAL.iter().all(|[dx, dz]| self.safe_aether_dirt(level, [x + dx * SAFE_REACH, y - 1, z + dz * SAFE_REACH]))
    }

    /// `isSafe`: Aether dirt inside the border with two blocks of air above.
    fn safe_aether_dirt(&mut self, level: usize, pos: Pos) -> bool {
        let [x, y, z] = pos;
        let world = &mut self.shared.world;
        within_border(&world.levels[level].border, pos)
            && world.block_state_loading(level, pos).is_in_tag(AETHER_DIRT)
            && [y + 1, y + 2].iter().all(|&above| world.block_state_loading(level, [x, above, z]).is_air())
    }
}
