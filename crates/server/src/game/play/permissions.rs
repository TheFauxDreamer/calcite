use crate::outbox::Outbox;
use calcite_data::command_tree;
use calcite_protocol::play;


use super::PlayListener;
use crate::game::commands::enabled_features;
use crate::game::send;

const PERMISSION_EVENT_BASE: u8 = 24;

pub fn send_permission_level(commands: &Outbox, entity_id: i32, level: u8, player: (u128, &str)) {
    send(commands, play::entity_event(entity_id, PERMISSION_EVENT_BASE + level));
    send(commands, play::commands(&crate::game::mods::command_tree(command_tree(level, enabled_features()), level, player)));
}

impl PlayListener {
    pub fn send_permission_level(&self, commands: &Outbox, level: u8) {
        send_permission_level(commands, self.entity_id, level, (self.profile.id, &self.profile.name));
    }
}
