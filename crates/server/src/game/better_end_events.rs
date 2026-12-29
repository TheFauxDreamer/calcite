//! What Better End's rituals tell players, and what they do in other levels.

use calcite_protocol::play::{self, Particles};

use super::play::{PlayListener, Resonance, Scores};
use super::{Game, Listener, Shared};
use super::sounds::{NEUTRAL, SoundEvent};
use crate::messages::ConnectionId;
use crate::modded::aether::player::payload;
use crate::outbox::Outbox;
use crate::world::interaction::block_center;
use crate::world::modded::betterend::{EndEvent, axis_name};

const INFUSION_REACH: f64 = 16.0;
const RITUAL_UPDATE: &str = "minecraft:betterend_ritual_update";
const ACTIVE: u8 = 1;
const WILL_ACTIVATE: u8 = 2;

impl Game {
    pub(super) fn end_event(&mut self, level: usize, event: EndEvent) {
        match event {
            EndEvent::Particles { particle, position, spread, speed, count } => {
                let packet = play::level_particles(&Particles { particle: &particle, override_limiter: false, position, spread, speed, count, always_show: false });
                self.send_block_particles(level, position, &packet);
            }
            EndEvent::Sound { name, pos, volume } => self.play_sound(level, &SoundEvent { name, source: NEUTRAL }, block_center(pos), volume, 1.0),
            EndEvent::Infused(pos) => {
                let near = |player: &PlayListener| {
                    let distance: f64 = player.position().iter().zip(pos).map(|(own, block)| (own - f64::from(block)).powi(2)).sum();
                    player.level_index() == level && distance.sqrt() < INFUSION_REACH
                };
                let players: Vec<ConnectionId> = self.in_game().filter(|(_, player)| near(player)).map(|(id, _)| id).collect();
                for player in players {
                    self.player_suffers(player, PlayListener::trigger_infusion_finished);
                }
            }
            EndEvent::Ritual { center, axis, active, will_activate } => {
                let mut data = play::pack_position(center).to_be_bytes().to_vec();
                data.push(1);
                data.extend_from_slice(axis_name(axis).as_bytes());
                data.push(if active { ACTIVE } else { 0 } | if will_activate { WILL_ACTIVATE } else { 0 });
                let packet = payload(RITUAL_UPDATE, &data);
                let watchers: Vec<&Outbox> = self.in_game().filter(|(_, player)| player.level_index() == level).map(|(id, _)| &self.peers[&id].commands).collect();
                for commands in watchers {
                    super::send(commands, packet.clone());
                }
            }
            EndEvent::PortalOn(player) => {
                if let Some(player) = self.player_by_uuid(player) {
                    self.player_suffers(player, PlayListener::trigger_portal_on);
                }
            }
            EndEvent::FrameBroken(pos) => {
                self.shared.world.eternal_frame_broken(level, pos);
                for level in 0..self.shared.world.levels.len() {
                    self.send_level_events(level);
                }
            }
        }
    }
}

impl Game {
    /// What is left of `ServerPlayerGameModeMixin.be_resonanceDestroyBlock` once the first block and its drops are out.
    pub(super) fn resonate(&mut self, id: ConnectionId, resonance: &Resonance) {
        for &pos in &resonance.others {
            self.breaking(id, |player, commands, shared, scores| player.resonate(pos, &resonance.tool, commands, shared, scores));
        }
        self.breaking(id, |player, commands, shared, scores| player.end_resonance(resonance.adjusted, commands, shared, scores));
    }

    fn breaking(&mut self, id: ConnectionId, act: impl FnOnce(&mut PlayListener, &Outbox, &mut Shared, &mut Scores)) {
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            act(player, &peer.commands, &mut self.shared, &mut scores);
        }
        self.flush_signals(id);
        self.broadcast_from(id, &others);
    }
}
