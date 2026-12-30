mod connection;
mod entity;
mod icons;
mod lookout;
mod mob_waypoints;
mod parcels;
mod postings;
mod roster;
mod settled;
mod sight;
mod signals;
mod viewers;
mod waypoint_row;
mod waypoints;

use std::sync::Arc;

use calcite_world::pos_hash::PosMap;
use calcite_java::mth::floor;
use calcite_protocol::play;

use super::component::PLAYER_ENTITY;
use super::entities::{Entities, Entity, NO_SLOT};
use super::play::{Grounds, Leaver, PlayListener, Scores};
use super::{Game, Listener, Peer, send};
use crate::messages::{Command, ConnectionId};
use entity::{Audience, Pace, Synced};
pub use parcels::Parcels;
use roster::{Roster, Row, Tracked};
use lookout::Lens;
use waypoints::Waypoints;

pub(in crate::game) use waypoints::Transmitter;

pub use entity::{Riding, Subject};

const BLOCKS_PER_CHUNK: i32 = 16;
const SECTION_SHIFT: i32 = 4;
const ENTITY_TYPES: &str = "minecraft:entity_type";

pub struct Sightlines {
    roster: Roster,
    waypoints: Waypoints,
    player_type: i32,
}

impl Sightlines {
    pub fn new() -> Sightlines {
        let player_type = calcite_data::registry(ENTITY_TYPES)
            .and_then(|registry| registry.id_of(PLAYER_ENTITY))
            .expect("vanilla registers the player entity type");
        Sightlines { roster: Roster::default(), waypoints: Waypoints::default(), player_type: player_type as i32 }
    }

    pub fn trackers(&self, id: i32) -> &[ConnectionId] {
        self.roster.get(id).map_or(&[], |tracked| &tracked.seen_by)
    }

    pub fn untrack(&mut self, id: i32) -> Vec<ConnectionId> {
        self.roster.untrack(id).map(|tracked| tracked.seen_by).unwrap_or_default()
    }

    pub fn unpairing(&self, id: i32, viewer: ConnectionId) -> Vec<Vec<u8>> {
        unpairing(id, self.roster.get(id).and_then(|tracked| tracked.boss_bar.as_deref()), viewer)
    }
}

/// The bar over a boss, which goes when the boss is out of sight.
#[derive(Clone)]
enum Bar {
    Wither(u128),
    Aether(super::entities::mob::aether::boss::Bar),
}

impl Bar {
    fn of(entity: &Entity) -> Option<Bar> {
        super::entities::mob::boss_bar(entity).map(Bar::Wither).or_else(|| super::entities::mob::aether::boss::bar(entity).map(Bar::Aether))
    }

    fn forget(&self, viewer: ConnectionId) {
        if let Bar::Aether(bar) = self {
            bar.forget(viewer);
        }
    }
}

fn unpairing(id: i32, boss_bar: Option<&Bar>, viewer: ConnectionId) -> Vec<Vec<u8>> {
    let mut packets = match boss_bar {
        Some(Bar::Wither(bar)) => vec![play::remove_boss_bar(*bar)],
        Some(Bar::Aether(bar)) => bar.unseen(id, viewer),
        None => Vec::new(),
    };
    packets.push(play::remove_entities(&[id]));
    packets
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Player(ConnectionId),
    Entity,
}

impl Game {
    pub(super) fn start_tracking(&mut self, id: ConnectionId) {
        let Some(player) = self.player(id) else {
            return;
        };
        let level = player.level_index();
        let live = player.live();
        let tracked = Tracked {
            kind: self.sights[level].player_type,
            interval: self.shared.settings.play.player_update_interval as i32,
            track_delta: false,
            seen_by: Vec::new(),
            synced: Box::new(Synced::new(&live, player.tracked_data())),
            boss_bar: None,
        };
        let range = self.shared.settings.tracking.player_range_chunks * BLOCKS_PER_CHUNK;
        self.entities[level].add_player(live.id, live.uuid, id, live.position);
        let roster = &mut self.sights[level].roster;
        roster.track(Row::new(live.id, Owner::Player(id), NO_SLOT, range, live.position), tracked);
        roster.viewers.find_or_add(id);
        for viewer in self.level_players(level) {
            self.look_at(level, live.id, viewer);
        }
        let order = self.sights[level].roster.lend_order();
        for &seat in &order {
            if self.sights[level].roster.row(seat).id != live.id {
                self.look(level, seat, id);
            }
        }
        self.sights[level].roster.give_back(order);
        let Some((transmit_range, receive_range)) = self.player(id).map(|player| (player.transmit_range(), player.receive_range())) else {
            return;
        };
        if receive_range > 0.0 {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.add_player(lookout, id));
        }
        if transmit_range > 0.0 {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.track_waypoint(lookout, Transmitter::Player(id)));
        }
    }

    pub(super) fn forget_seen(&mut self, id: ConnectionId, level: usize) {
        let Some(peer) = self.peers.get(&id) else {
            return;
        };
        let roster = &mut self.sights[level].roster;
        for (entity, boss_bar) in roster.blind(id) {
            for packet in unpairing(entity, boss_bar.as_ref(), id) {
                send(&peer.commands, packet);
            }
        }
    }

    pub(super) fn stop_tracking(&mut self, id: ConnectionId, player: &PlayListener) {
        let living = crate::game::entities::mob::player_living(&self.player_glimpse(player));
        self.entities[player.level_index()].depart_player(player.entity_id(), living);
        let leaver = player.leaver(&self.scoreboard, &self.shared.settings.tracking.waypoint_style);
        self.untrack(id, player.level_index(), player.entity_id(), leaver);
    }

    pub(super) fn untrack(&mut self, id: ConnectionId, level: usize, entity: i32, leaver: Leaver) {
        self.untrack_entity(id, level, entity);
        self.leave_waypoints(id, level, leaver);
    }

    pub(super) fn untrack_entity(&mut self, id: ConnectionId, level: usize, entity: i32) {
        self.entities[level].forget_rider(entity);
        self.entities[level].remove_player(entity);
        let roster = &mut self.sights[level].roster;
        roster.blind(id);
        roster.boss_bars().for_each(|bar| bar.forget(id));
        if let Some(tracked) = roster.untrack(entity) {
            let removed = play::remove_entities(&[entity]);
            for viewer in tracked.seen_by {
                if let Some(peer) = self.peers.get(&viewer) {
                    send(&peer.commands, removed.clone());
                }
            }
        }
    }

    pub(super) fn leave_waypoints(&mut self, id: ConnectionId, level: usize, leaver: Leaver) {
        self.with_waypoints(level, Lens::Leaving(Transmitter::Player(id), leaver), |waypoints, lookout| {
            waypoints.remove_player(lookout, id);
        });
    }

    pub(super) fn update_player_waypoint(&mut self, name: &str) {
        let Some(id) = self.player_by_name(name) else {
            return;
        };
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.remake_connections(lookout, Transmitter::Player(id)));
    }

    pub(super) fn update_team_waypoints(&mut self, members: &[String]) {
        for level in 0..self.sights.len() {
            for member in members {
                if let Some(id) = self.player_by_name(member) {
                    self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.remake_connections(lookout, Transmitter::Player(id)));
                }
            }
        }
    }

    pub(super) fn start_tracking_entity(&mut self, level: usize, id: i32, seen: Option<ConnectionId>) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let definition = entity.definition();
        let range = definition.tracking_range * BLOCKS_PER_CHUNK;
        if range == 0 {
            return;
        }
        let live = entity.live();
        let tracked = Tracked {
            kind: entity.kind as i32,
            interval: definition.update_interval,
            track_delta: definition.track_deltas,
            seen_by: seen.into_iter().collect(),
            synced: Box::new(Synced::new(&live, entity.data.pairing(id))),
            boss_bar: Bar::of(entity).map(Box::new),
        };
        let row = Row::new(id, Owner::Entity, entity.slot, range, live.position);
        self.sights[level].roster.track(row, tracked);
        for viewer in self.level_players(level) {
            self.look_at(level, id, viewer);
        }
    }

    pub(super) fn send_to_entity_trackers(&self, level: usize, id: i32, packet: &[u8]) {
        let packet = crate::messages::SharedPacket::new(packet);
        for viewer in self.sights[level].trackers(id) {
            send_shared(&self.peers, *viewer, &packet);
        }
    }

    pub(super) fn stop_tracking_entity(&mut self, level: usize, id: i32) {
        let removed: Vec<_> = self.sights[level].trackers(id).iter().map(|viewer| (*viewer, self.sights[level].unpairing(id, *viewer))).collect();
        self.sights[level].untrack(id);
        for (viewer, packets) in removed {
            if let Some(peer) = self.peers.get(&viewer) {
                for packet in packets {
                    send(&peer.commands, packet);
                }
            }
        }
    }

    pub(super) fn tick_tracking(&mut self, level: usize) {
        self.apply_tracking_changes(level);
        let players = self.level_players(level);
        for id in &players {
            if let Some(Peer {
                listener: Listener::Play(player),
                commands,
                ..
            }) = self.peers.get_mut(id)
            {
                player.update_chunks(commands, &mut self.shared);
            }
        }
        let mut moved = Vec::new();
        for (seat, section) in self.crossed_sections(level) {
            for &viewer in &players {
                self.look(level, seat, viewer);
            }
            let roster = &mut self.sights[level].roster;
            if let Owner::Player(player) = roster.row(seat).owner {
                moved.push(player);
            }
            roster.settle(seat, section);
        }
        for viewer in moved {
            self.update_viewer(level, viewer);
        }
    }

    fn crossed_sections(&mut self, level: usize) -> Vec<(u32, [i32; 3])> {
        self.peers.deal();
        let Game { sights, peers, entities, .. } = self;
        let roster = &mut sights[level].roster;
        roster.place(&entities[level]);
        let mut seats: Vec<u32> = roster.crossed().collect();
        seats.extend(roster.players());
        roster.rank(&mut seats);
        let crossed = seats.into_iter().filter_map(|seat| {
            let row = roster.row(seat);
            let position = match row.owner {
                Owner::Player(player) => peers.card(player).map(|card| card.position),
                Owner::Entity => entities[level].spot_in_slot(row.id, row.slot).map(|spot| spot.position),
            };
            position.map(section_of).filter(|&section| section != row.section).map(|section| (seat, section))
        });
        crossed.collect()
    }

    pub(super) fn send_entity_changes(&mut self, level: usize) {
        let minecart_steps = self.experimental_carts();
        let ticking_version = self.shared.world.levels[level].chunk_map.ticking_version().0;
        let order = self.sights[level].roster.lend_order();
        let mut parcels = std::mem::take(&mut self.parcels);
        parcels.address(self.sights[level].roster.viewers.ids());
        for &seat in &order {
            let Game { sights, entities, shared, .. } = self;
            let roster = &mut sights[level].roster;
            let row = roster.row_mut(seat);
            let (id, owner) = (row.id, row.owner);
            let steady = owner == Owner::Entity && entities[level].facts_in_slot(id, row.slot).is_some_and(|facts| facts.steady);
            let ticking = row.ticks(ticking_version, |chunk| shared.world.levels[level].chunk_map.in_entity_ticking_range(chunk));
            if steady {
                if !ticking && !row.section_changed {
                    continue;
                }
                if row.pass_steadily() {
                    row.section_changed = false;
                    continue;
                }
            }
            let Some((row, tracked, _)) = roster.at(seat) else {
                continue;
            };
            row.wake(tracked);
            if steady && tracked.synced.pass_steadily(tracked.interval) {
                row.section_changed = false;
                row.rest(tracked);
                continue;
            }
            let (section_changed, tick_count) = (row.section_changed, tracked.synced.tick_count());
            let Some((_, needs_sync)) = self.placement_of(level, id, owner) else {
                continue;
            };
            if section_changed || needs_sync || ticking {
                if owner == Owner::Entity && self.shows_map_now(level, id, tick_count) {
                    parcels.deliver(&self.peers);
                    self.tick_framed_map(level, id, tick_count);
                }
                self.send_changes(level, seat, minecart_steps, &mut parcels);
            }
            if let Some((row, tracked, _)) = self.sights[level].roster.at(seat) {
                row.rest(tracked);
            }
        }
        parcels.deliver(&self.peers);
        self.parcels = parcels;
        self.sights[level].roster.give_back(order);
    }

    pub(super) fn player_moved(&mut self, id: ConnectionId, delta: [f64; 3], others: &mut Vec<Vec<u8>>) {
        let waypoint_at = self.flush_signals_moved(id);
        self.move_in_chunk_map_after(id, waypoint_at);
        let obstacles = self.disk_obstacles(id);
        let colliders = self.teleport_facts(id);
        if let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        {
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: others,
            };
            let kept = player.set_teleport_facts(colliders);
            player.land_pending(&mut Grounds {
                commands,
                shared: &mut self.shared,
                scores: &mut scores,
                obstacles: &obstacles,
            });
            player.set_teleport_facts(kept);
        }
        self.flush_signals(id);
        if let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        {
            let mut scores = Scores {
                board: &mut self.scoreboard,
                to_others: others,
            };
            player.award_movement(delta, commands, &self.shared, &mut scores);
        }
    }

    pub(super) fn move_in_chunk_map(&mut self, id: ConnectionId) {
        self.move_in_chunk_map_after(id, None);
    }

    fn move_in_chunk_map_after(&mut self, id: ConnectionId, waypoint_at: Option<[f64; 3]>) {
        let Some(player) = self.player(id).filter(|player| !player.is_removed()) else {
            return;
        };
        let level = player.level_index();
        let own = player.entity_id();
        let position = player.position();
        self.entities[level].move_player(own, position);
        self.update_watchers(level, own);
        self.update_viewer(level, id);
        self.move_chunk_tickets(id);
        let mut view_changed = false;
        if let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        {
            view_changed = player.update_chunks(commands, &mut self.shared);
        }
        if (view_changed || waypoint_at != Some(position)) && self.player(id).is_some_and(|player| player.receive_range() > 0.0) {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.update_player(lookout, id));
        }
    }

    fn send_changes(&mut self, level: usize, seat: u32, minecart_steps: bool, parcels: &mut Parcels) {
        let Game {
            sights,
            peers,
            shared,
            entities,
            ..
        } = self;
        let Some((row, tracked, _)) = sights[level].roster.at(seat) else {
            return;
        };
        row.section_changed = false;
        let (entity, owner) = (row.id, row.owner);
        let (stepped, riding) = match owner {
            Owner::Player(owner) => (true, player_riding(&entities[level], peers, owner)),
            Owner::Entity => match entities[level].get(entity) {
                Some(found) => (found.interpolates_in_steps(), entities[level].riding_for(found)),
                None => (false, Riding::default()),
            },
        };
        let pace = Pace {
            interval: tracked.interval,
            track_delta: tracked.track_delta,
            stepped,
            tuning: &shared.settings.tracking,
            minecart_steps,
        };
        let changes = match owner {
            Owner::Player(owner) => match peers.get_mut(&owner) {
                Some(Peer {
                    listener: Listener::Play(player),
                    ..
                }) => tracked.synced.send_changes(player.as_mut(), &pace, riding),
                _ => return,
            },
            Owner::Entity => match entities[level].tracked_mut(entity) {
                Some(entity) => tracked.synced.send_changes(entity, &pace, riding),
                None => return,
            },
        };
        for (audience, packet) in changes {
            let packet = crate::messages::SharedPacket::new(packet);
            parcels.add(&tracked.seen_by, &packet);
            if audience == Audience::TrackersAndSelf
                && let Owner::Player(owner) = owner
            {
                parcels.add(&[owner], &packet);
            }
        }
    }

    fn placement_of(&self, level: usize, entity: i32, owner: Owner) -> Option<([f64; 3], bool)> {
        match owner {
            Owner::Player(player) => self.player(player).map(PlayListener::placement),
            Owner::Entity => self.entities[level].get(entity).map(|entity| (entity.body.position, entity.body.needs_sync)),
        }
    }

    pub(super) fn level_players(&self, level: usize) -> Vec<ConnectionId> {
        self.entities[level]
            .players_in_order()
            .into_iter()
            .filter(|id| self.player(*id).is_some_and(|player| player.level_index() == level && !player.is_removed()))
            .collect()
    }
}

pub(in crate::game) fn entity_pairing(entity: &Entity, shot_owner: Option<i32>) -> Vec<Vec<u8>> {
    let live = entity.live();
    let unridden = Riding::default();
    let data = shot_owner.unwrap_or_else(|| entity.add_entity_data());
    Synced::new(&live, entity.data.pairing(entity.id)).pairing(&live, entity, (entity.kind as i32, data), &unridden)
}

fn player_riding(entities: &Entities, peers: &PosMap<ConnectionId, Peer>, owner: ConnectionId) -> Riding {
    Riding {
        passengers: player_of(peers, owner).map(|player| entities.borne_by(player.entity_id()).to_vec()).unwrap_or_default(),
        vehicle: player_of(peers, owner).and_then(PlayListener::vehicle).and_then(|vehicle| entities.carrier(vehicle)),
        leash_holder: None,
    }
}

fn player_of(peers: &PosMap<ConnectionId, Peer>, id: ConnectionId) -> Option<&PlayListener> {
    match &peers.get(&id)?.listener {
        Listener::Play(player) => Some(player),
        _ => None,
    }
}

fn send_shared(peers: &PosMap<ConnectionId, Peer>, id: ConnectionId, packet: &Arc<crate::messages::SharedPacket>) {
    if let Some(peer) = peers.get(&id) {
        let _ = peer.commands.send(Command::SendShared(Arc::clone(packet)));
    }
}

fn section_of(position: [f64; 3]) -> [i32; 3] {
    position.map(|value| floor(value) >> SECTION_SHIFT)
}
