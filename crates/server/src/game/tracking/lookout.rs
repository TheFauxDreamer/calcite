use std::sync::Arc;

use calcite_data::game_rule_ids::LOCATOR_BAR;

use super::mob_waypoints::{entity_emblem, entity_source, transmitter_level};
use super::player_of;
use super::waypoints::{Transmitter, Waypoints};
use crate::config::Tracking;
use crate::game::Game;
use crate::game::peers::Peers;
use crate::game::play::{Emblem, Leaver, WaypointReceiver, WaypointSource};
use crate::messages::{Command, ConnectionId, SharedPacket};

const LONGEST_SHARED_FLUSH: u64 = 50_000_000;

pub enum Lens {
    Current,
    Moved(ConnectionId, [f64; 3]),
    Leaving(Transmitter, Leaver),
}

pub struct Lookout<'a> {
    peers: &'a Peers,
    lens: Lens,
    entity: &'a dyn Fn(i32) -> Option<WaypointSource>,
    emblem: &'a dyn Fn(Transmitter) -> Option<Emblem>,
    with_tick: bool,
    pub tuning: &'a Tracking,
    pub locator_bar: bool,
}

impl Lookout<'_> {
    #[inline]
    pub fn source(&self, waypoint: Transmitter, seat: &mut usize) -> Option<WaypointSource> {
        if let Lens::Leaving(leaving, leaver) = &self.lens
            && *leaving == waypoint
        {
            return Some(leaver.source.clone());
        }
        let id = match waypoint {
            Transmitter::Player(id) => id,
            Transmitter::Entity(id) => return (self.entity)(id),
        };
        let mut source = self.peers.card_near(seat, id)?.waypoint_source();
        if let Some(position) = self.moved_to(id) {
            source.position = position;
        }
        Some(source)
    }

    #[inline]
    pub fn receiver(&self, id: ConnectionId, seat: &mut usize) -> Option<WaypointReceiver> {
        if let Lens::Leaving(Transmitter::Player(leaving), leaver) = &self.lens
            && *leaving == id
        {
            return leaver.receiver;
        }
        let mut receiver = self.peers.card_near(seat, id)?.waypoint_receiver();
        if let Some(position) = self.moved_to(id) {
            receiver.position = position;
        }
        Some(receiver)
    }

    #[inline]
    pub fn turn(&self, id: ConnectionId, seat: &mut usize) -> u32 {
        if matches!(self.lens, Lens::Leaving(..)) {
            return 0;
        }
        let Some(card) = self.peers.card_near(seat, id) else {
            return 0;
        };
        match self.moved_to(id) {
            Some(position) if !card.shares_block(position) => 0,
            _ => card.turn,
        }
    }

    #[inline]
    fn moved_to(&self, id: ConnectionId) -> Option<[f64; 3]> {
        match &self.lens {
            Lens::Moved(mover, position) if *mover == id => Some(*position),
            _ => None,
        }
    }

    pub fn emblem(&self, waypoint: Transmitter) -> Option<Emblem> {
        match &self.lens {
            Lens::Leaving(leaving, leaver) if *leaving == waypoint => Some(leaver.emblem.clone()),
            _ => (self.emblem)(waypoint),
        }
    }

    pub fn send(&self, id: ConnectionId, packet: Arc<SharedPacket>) {
        if let Some(peer) = self.peers.get(&id) {
            let command = Command::SendShared(packet);
            if self.with_tick {
                peer.commands.send_with_tick(command);
            } else {
                let _ = peer.commands.send(command);
            }
        }
    }
}

impl Game {
    pub(super) fn with_waypoints(&mut self, level: usize, lens: Lens, act: impl FnOnce(&mut Waypoints, &Lookout)) {
        self.peers.deal();
        let Game { sights, peers, scoreboard, shared, entities, .. } = self;
        let style = &shared.settings.tracking.waypoint_style;
        let entity = |id: i32| entity_source(&entities[transmitter_level(entities, level, id)], id, peers);
        let emblem = |waypoint: Transmitter| match waypoint {
            Transmitter::Player(id) => Some(player_of(peers, id)?.emblem(scoreboard, style)),
            Transmitter::Entity(id) => entity_emblem(&entities[transmitter_level(entities, level, id)], id, (scoreboard, &shared.world.loot.scores), style),
        };
        let lookout = Lookout {
            peers,
            lens,
            entity: &entity,
            emblem: &emblem,
            with_tick: shared.host.is_none() && shared.tick_rate.nanos_per_tick() <= LONGEST_SHARED_FLUSH,
            tuning: &shared.settings.tracking,
            locator_bar: shared.world.rules.boolean(LOCATOR_BAR),
        };
        act(&mut sights[level].waypoints, &lookout);
    }
}
