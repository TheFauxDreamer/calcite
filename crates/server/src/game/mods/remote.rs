//! [`Remote`]: what threads a mod starts may do while the server thread is busy. Payloads and overlay lines go straight
//! to the player's outbox, which any thread may fill, as Netty sends from any thread; chat lines go through the game's
//! events, since whether a player gets them depends on the game.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, OnceLock, PoisonError, RwLock};

use calcite_data::game_rule_ids::SEND_COMMAND_FEEDBACK;
use calcite_data::packets::play::clientbound;
use calcite_mod_api::{LogLevel, PlayerId, Remote, Text};
use calcite_nbt::Tag;
use calcite_protocol::PacketWriter;

use super::super::{Game, SystemChat, send};
use super::{MAX_CHANNEL, text_tag};
use crate::log;
use crate::messages::{Event, EventSender};
use crate::outbox::Outbox;

/// The outboxes of the players in the game, by UUID.
static PEERS: LazyLock<RwLock<HashMap<u128, Outbox>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static REMOTE: OnceLock<Arc<HostRemote>> = OnceLock::new();

struct HostRemote {
    events: EventSender,
}

/// The one [`Remote`] of this server.
pub(super) fn remote(events: &EventSender) -> Arc<dyn Remote> {
    REMOTE.get_or_init(|| Arc::new(HostRemote { events: events.clone() })).clone()
}

/// A player joined: remote sends reach them from now on.
pub(super) fn add(player: u128, commands: &Outbox) {
    PEERS.write().unwrap_or_else(PoisonError::into_inner).insert(player, commands.clone());
}

/// A player is leaving: remote sends no longer reach them.
pub(super) fn remove(player: u128) {
    PEERS.write().unwrap_or_else(PoisonError::into_inner).remove(&player);
}

fn outbox(player: PlayerId) -> Option<Outbox> {
    PEERS.read().unwrap_or_else(PoisonError::into_inner).get(&player.0).cloned()
}

impl Remote for HostRemote {
    fn send_payload(&self, to: PlayerId, channel: &str, data: &[u8]) {
        let Some(commands) = outbox(to) else {
            return;
        };
        let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
        if packet.utf(channel, MAX_CHANNEL).is_ok() {
            send(&commands, packet.bytes(data).finish());
        }
    }

    fn send_action_bar(&self, to: PlayerId, text: &Text) {
        if let Some(commands) = outbox(to) {
            let _ = commands.send(SystemChat::new(&text_tag(text), true).command(true));
        }
    }

    fn send_message(&self, to: PlayerId, text: &Text, feedback: bool) {
        let _ = self.events.send(Event::ModMessage { player: to.0, message: text_tag(text), feedback });
    }

    fn log(&self, thread: &str, level: LogLevel, message: &str) {
        match level {
            LogLevel::Info => log::info_from(thread, message),
            LogLevel::Warn => log::warn_from(thread, message),
            LogLevel::Error => log::error_from(thread, message),
        }
    }
}

impl Game {
    /// A chat line a mod's thread sent: to the player if they show chat, and for command feedback only while
    /// `sendCommandFeedback` is on.
    pub(in crate::game) fn mod_message(&mut self, player: u128, message: &Tag, feedback: bool) {
        if feedback && !self.shared.world.rules.boolean(SEND_COMMAND_FEEDBACK) {
            return;
        }
        if let Some(connection) = self.mod_connection(PlayerId(player)) {
            self.tell_player(connection, message);
        }
    }
}
