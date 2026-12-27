//! Immersive Aircraft's aircraft, where they meet the players: boarding, repairs, fuel, messages and weapons.

mod firing;
mod messages;
mod ticking;
mod using;

use super::play::PlayListener;
use super::{Game, Listener, send};

impl Game {
    /// Sends a packet to the players of a level that `wanted` picks.
    fn send_to_level(&self, level: usize, packet: &[u8], wanted: impl Fn(&PlayListener) -> bool) {
        for id in &self.joined {
            if let Some(peer) = self.peers.get(id)
                && let Listener::Play(player) = &peer.listener
                && player.level_index() == level
                && wanted(player)
            {
                send(&peer.commands, packet.to_vec());
            }
        }
    }
}
