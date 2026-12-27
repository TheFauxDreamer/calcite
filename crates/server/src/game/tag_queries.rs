use calcite_nbt::Tag;
use calcite_protocol::play;

use super::{Game, send};
use crate::messages::ConnectionId;

impl Game {
    pub(super) fn query_block_entity_tag(&mut self, id: ConnectionId, transaction: i32, pos: [i32; 3]) {
        if !self.is_game_master(id) {
            return;
        }
        let Some(level) = self.player(id).map(|player| player.level_index()) else {
            return;
        };
        let tag = self.shared.world.levels[level].block_entity(pos).map(|entity| Tag::Compound(entity.save_without_metadata()));
        send(&self.peers[&id].commands, play::tag_query(transaction, tag.as_ref()));
    }

    pub(super) fn query_entity_tag(&mut self, id: ConnectionId, transaction: i32, entity: i32) {
        if !self.is_game_master(id) {
            return;
        }
        let Some(level) = self.player(id).map(|player| player.level_index()) else {
            return;
        };
        let tag = match self.entities[level].player_connection(entity) {
            Some(connection) => self.player(connection).map(|player| player.saved_data(&self.shared, &self.attached(player))),
            None => self.entities[level].save_without_id(entity).map(|data| self.saved_on_bearer(level, entity, data)),
        };
        if let Some(tag) = tag {
            send(&self.peers[&id].commands, play::tag_query(transaction, Some(&Tag::Compound(tag))));
        }
    }
}
