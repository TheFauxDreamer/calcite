use super::commands::Target;
use super::entities::{boat, mob};
use super::play::{Arena, Scores};
use super::{Game, Listener};
use crate::messages::ConnectionId;

impl Game {
    pub(super) fn trigger_tame_animal(&mut self, level: usize, id: i32, owner: u128) {
        let Some(origin) = self.player_by_profile(owner) else {
            return;
        };
        let Some(entity) = self.loot_facts(Target::Entity(level, id)) else {
            return;
        };
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            let mut arena = Arena { commands: &peer.commands, shared: &self.shared, scores: &mut scores };
            player.trigger_tame_animal(entity, &mut arena);
        }
        self.flush_signals(origin);
        self.broadcast_from(origin, &others);
    }

    /// Friends & Foes' criteria a mob of the mod fires for a player: a rascal's reward, or a glare tamed.
    pub(super) fn trigger_fnf_criterion(&mut self, level: usize, id: i32, player: u128, criterion: &mob::FnfCriterion) {
        let Some(origin) = self.player_by_profile(player) else {
            return;
        };
        let Some(entity) = self.loot_facts(Target::Entity(level, id)) else {
            return;
        };
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            let mut arena = Arena { commands: &peer.commands, shared: &self.shared, scores: &mut scores };
            match criterion {
                mob::FnfCriterion::HideAndSeek(reward) => player.trigger_hide_and_seek(reward, entity, &mut arena),
                mob::FnfCriterion::TameGlare => player.trigger_tame_glare(entity, &mut arena),
            }
        }
        self.flush_signals(origin);
        self.broadcast_from(origin, &others);
    }

    pub(super) fn trigger_sheared_equipment(&mut self, level: usize, id: i32, shearer: u128, stack: &calcite_items::ItemStack) {
        let Some(origin) = self.player_by_profile(shearer) else {
            return;
        };
        let Some(wearer) = self.loot_facts(Target::Entity(level, id)) else {
            return;
        };
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            let mut arena = Arena { commands: &peer.commands, shared: &self.shared, scores: &mut scores };
            player.trigger_sheared_equipment(stack, &wearer, &mut arena);
        }
        self.flush_signals(origin);
        self.broadcast_from(origin, &others);
    }

    pub(super) fn start_riding_jump(&mut self, level: usize, origin: ConnectionId, amount: i32) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let (rider, vehicle) = (player.entity_id(), player.vehicle());
        let game_time = self.shared.world.levels[level].game_time();
        let Some(entity) = vehicle.and_then(|vehicle| self.entities[level].get_mut(vehicle)) else {
            return;
        };
        if mob::saddle_controller(entity, |id| id == rider) != Some(rider) {
            return;
        }
        let (id, position) = (entity.id, entity.body.position);
        let effects = mob::start_jump(entity, amount, game_time);
        self.apply_entity_effects(level, id, position, effects);
    }

    pub(super) fn open_vehicle_inventory(&mut self, level: usize, origin: ConnectionId) {
        let Some(vehicle) = self.player(origin).and_then(|player| player.vehicle()) else {
            return;
        };
        let opens = self.entities[level].get(vehicle).is_some_and(|entity| mob::equine::equine(entity).is_some() && mob::equine::is_tamed(entity) || mob::nautilus::is_nautilus(entity));
        if opens {
            self.open_mount_inventory(level, vehicle, origin);
        } else if self.entities[level].get(vehicle).and_then(boat::state).is_some_and(|boat| boat.chest) {
            self.open_chest_vehicle(level, vehicle, origin);
        }
    }
}
