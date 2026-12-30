use super::play::PlayListener;
use super::Game;
use crate::messages::{Command, ConnectionId};

impl Game {
    pub(super) fn broadcast_light_changes(&mut self, level: usize) {
        for chunk in self.shared.world.levels[level].take_light_holders() {
            let ticking = self.shared.world.levels[level].is_light_ticking(chunk.0, chunk.1);
            let players: Vec<ConnectionId> = self
                .in_game()
                .filter(|(_, player)| ticking && player.level_index() == level && on_tracked_border(player, chunk))
                .map(|(id, _)| id)
                .collect();
            let update = self.shared.world.levels[level].take_light_update(chunk, !players.is_empty());
            if let Some(packet) = update {
                for id in &players {
                    let _ = self.peers[id].commands.send(Command::SendShared(packet.clone()));
                }
            }
        }
    }
}

fn on_tracked_border(player: &PlayListener, (x, z): (i32, i32)) -> bool {
    player.tracks_chunk((x, z)) && (-1..=1).any(|dx| (-1..=1).any(|dz| (dx, dz) != (0, 0) && !player.tracks_chunk((x + dx, z + dz))))
}
