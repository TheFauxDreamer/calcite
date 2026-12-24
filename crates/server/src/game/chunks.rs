use super::play::PlayListener;
use super::{Game, Listener};
use crate::messages::ConnectionId;
use crate::world::chunk_map::PlayerId;

impl Game {
    pub(super) fn update_chunks(&mut self) {
        let loaded = self.shared.world.receive_background();
        self.add_loaded_entities(loaded);
        self.release_staged_tickets();
    }

    pub(super) fn release_staged_tickets(&mut self) {
        self.shared.world.release_player_tickets();
        self.shared.world.update_chunk_maps();
        self.mark_ready_chunks();
        self.note_all_entity_visibility();
    }

    pub(super) fn poll_chunk_task(&mut self) -> bool {
        let Some(loaded) = self.shared.world.poll_background() else {
            return false;
        };
        self.add_loaded_entities(loaded);
        self.shared.world.update_chunk_maps();
        self.mark_ready_chunks();
        self.note_all_entity_visibility();
        self.mods_chunks_loaded();
        self.mods_chunk_events();
        true
    }

    pub(super) fn poll_chunk_report(&mut self) -> bool {
        let ran = self.shared.world.levels.iter_mut().any(|level| level.chunk_map.run_report());
        if ran {
            self.note_all_entity_visibility();
        }
        ran
    }

    pub(in crate::game) fn run_chunk_reports(&mut self) {
        while self.poll_chunk_report() {}
    }

    pub(super) fn poll_light(&mut self) -> bool {
        if !self.shared.world.has_light_work() {
            return false;
        }
        self.shared.world.update_light();
        self.shared.world.update_chunk_maps();
        self.mark_ready_chunks();
        self.note_all_entity_visibility();
        true
    }

    pub(super) fn tick_chunk_source(&mut self, level: usize, runs: bool) {
        self.shared.world.tick_chunk_map(level, runs);
        self.mark_ready_chunks();
    }

    pub(super) fn move_chunk_tickets(&mut self, id: ConnectionId) {
        let Some(player) = self.player(id) else {
            return;
        };
        let (chunk, ignored) = player.chunk_map_entry(&self.shared);
        let (level, entity) = (player.level_index(), player.entity_id());
        self.shared.world.levels[level].chunk_map.move_player(entity as PlayerId, chunk, ignored);
    }

    pub(super) fn leave_chunk_map(&mut self, player: &PlayListener) {
        let chunk_map = &mut self.shared.world.levels[player.level_index()].chunk_map;
        chunk_map.remove_player(player.entity_id() as PlayerId);
    }

    pub(in crate::game) fn mark_ready_chunks(&mut self) {
        if !self.chunks_ticked {
            return;
        }
        for level in 0..self.shared.world.levels.len() {
            let ready = self.shared.world.levels[level].chunk_map.take_ready();
            if ready.is_empty() {
                continue;
            }
            let game_time = self.shared.world.data.game_time;
            for &chunk in &ready {
                self.shared.world.levels[level].post_process_generation(chunk, game_time);
            }
            let world_level = &self.shared.world.levels[level];
            self.debug.chunks_ready(level, &ready, &|chunk| world_level.has_structure_starts(chunk));
            for id in &self.joined {
                if let Some(peer) = self.peers.get_mut(id)
                    && let Listener::Play(player) = &mut peer.listener
                    && player.level_index() == level
                {
                    for &chunk in &ready {
                        player.chunk_ready(chunk);
                    }
                }
            }
        }
    }
}
