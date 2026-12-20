//! What the mod hooks need from inside the player: putting the client back in step after a mod refused an action it
//! may have predicted.

use crate::outbox::Outbox;

use super::PlayListener;
use crate::game::Shared;
use crate::world::blocks::Pos;

const FULL_CHAT: i32 = 0;

impl PlayListener {
    /// Acknowledges the action's sequence and sends the real blocks at `positions` with their block entities, as vanilla
    /// does when spawn protection refuses a break or a placement.
    pub(in crate::game) fn refuse_block_action(&mut self, sequence: Option<i32>, positions: &[Pos], commands: &Outbox, shared: &Shared) {
        if let Some(sequence) = sequence {
            self.interaction.ack(sequence);
        }
        let level = &shared.world.levels[self.level];
        for &pos in positions {
            self.resend_block(commands, level, pos);
            if let Some(packet) = crate::game::blocks::held_entity_packet(level, pos) {
                self.send_in_order(commands, packet);
            }
        }
        self.send_block_ack(commands);
    }

    /// Sends the whole inventory again, for when the client predicted using or placing an item that a mod refused.
    pub(in crate::game) fn resync_inventory(&mut self, commands: &Outbox, shared: &Shared) {
        self.send_all_inventory_data(commands, shared);
    }

    pub(in crate::game) fn acknowledge(&mut self, sequence: i32, commands: &Outbox) {
        self.interaction.ack(sequence);
        self.send_block_ack(commands);
    }

    pub(in crate::game) fn client_loaded(&self) -> bool {
        self.movement.client_loaded()
    }

    /// Whether the player's chat setting shows other players' messages, as vanilla checks before sending one.
    pub(in crate::game) fn sees_player_chat(&self) -> bool {
        self.information.chat_visibility == FULL_CHAT
    }
}
