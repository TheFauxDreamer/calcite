use super::roster::{BLOCK, Roster, seats};
use super::{BLOCKS_PER_CHUNK, Bar, Owner, Riding, Subject, player_of, player_riding, unpairing};
use crate::game::entities::{Entities, shot_owner_id};
use crate::game::peers::Peers;
use crate::game::play::{Card, PlayListener, chunk_of};
use crate::game::shared::Shared;
use crate::game::{Game, Listener, Peer, send};
use crate::messages::ConnectionId;
use crate::outbox::Outbox;

struct Sight<'a> {
    card: &'a Card,
    watching: &'a PlayListener,
    commands: &'a Outbox,
    shared: &'a Shared,
    view_blocks: i32,
}

impl<'a> Sight<'a> {
    fn of(peers: &'a Peers, shared: &'a Shared, viewer: ConnectionId) -> Option<Sight<'a>> {
        let card = peers.card(viewer)?;
        let Peer { listener: Listener::Play(watching), commands, .. } = peers.get(&viewer)? else {
            return None;
        };
        Some(Sight { card, watching, commands, shared, view_blocks: card.view_blocks(shared.properties.view_distance) })
    }

    fn reach(&self, range: i32) -> f64 {
        f64::from(self.shared.scaled_tracking_range(range).min(self.view_blocks))
    }

    fn tracks(&self, chunk: (i32, i32)) -> bool {
        self.card.covers(chunk) && (!self.card.awaits_chunks || self.watching.tracks_chunk(chunk))
    }

    fn shows_player(&self, subject: &Card, range: i32) -> bool {
        is_within(self.reach(range), self.card.position, subject.position) && subject.is_shown_to(self.card) && self.tracks(chunk_of(subject.position))
    }
}

fn is_within(reach: f64, from: [f64; 3], to: [f64; 3]) -> bool {
    let (dx, dz) = (from[0] - to[0], from[2] - to[2]);
    dx * dx + dz * dz <= reach * reach
}

impl Game {
    pub(super) fn look_at(&mut self, level: usize, entity: i32, viewer: ConnectionId) {
        if let Some(seat) = self.sights[level].roster.seat(entity) {
            self.look(level, seat, viewer);
        }
    }

    pub(super) fn look(&mut self, level: usize, seat: u32, viewer: ConnectionId) {
        self.peers.deal();
        let Game { sights, peers, shared, entities, .. } = self;
        let Some(sight) = Sight::of(peers, shared, viewer) else {
            return;
        };
        let roster = &mut sights[level].roster;
        let at = roster.viewers.find_or_add(viewer);
        refresh_sight(&sight, (level, seat, at), roster, peers, entities);
    }

    pub(super) fn update_watchers(&mut self, level: usize, entity: i32) {
        self.peers.deal();
        let Game { sights, peers, shared, entities, .. } = self;
        let roster = &mut sights[level].roster;
        let Some(seat) = roster.seat(entity) else {
            return;
        };
        let (owner, range) = (roster.row(seat).owner, roster.row(seat).range);
        let Owner::Player(owner) = owner else {
            return;
        };
        let Some(subject) = peers.card(owner) else {
            return;
        };
        for at in 0..roster.viewers.len() {
            let viewer = roster.viewers.at_mut(at);
            let (id, seen) = (viewer.id, viewer.sees(seat));
            let Some(card) = peers.card_near(&mut viewer.card, id).filter(|card| id != owner && card.level == level && !card.removed) else {
                continue;
            };
            let reach = shared.scaled_tracking_range(range).min(card.view_blocks(shared.properties.view_distance));
            let near = is_within(f64::from(reach), card.position, subject.position);
            if near == seen && (!near || subject.is_shown_to(card) && !card.awaits_chunks && card.covers(chunk_of(subject.position))) {
                continue;
            }
            if let Some(sight) = Sight::of(peers, shared, id).filter(|sight| sight.shows_player(subject, range) != seen) {
                refresh_sight(&sight, (level, seat, at), roster, peers, entities);
            }
        }
    }

    pub(super) fn update_viewer(&mut self, level: usize, viewer: ConnectionId) {
        self.peers.deal();
        let Game { sights, peers, shared, entities, .. } = self;
        let Some(sight) = Sight::of(peers, shared, viewer) else {
            return;
        };
        let roster = &mut sights[level].roster;
        roster.place(&entities[level]);
        roster.scale(shared, sight.view_blocks);
        let at = roster.viewers.find_or_add(viewer);
        for seat in concerned(&sight, roster, at, peers) {
            refresh_sight(&sight, (level, seat, at), roster, peers, entities);
        }
    }
}

fn concerned(sight: &Sight, roster: &mut Roster, at: usize, peers: &Peers) -> Vec<u32> {
    let card = sight.card;
    let view_changes = roster.viewers.at_mut(at).view_changes.replace(card.view_changes);
    let recheck = if view_changes == Some(card.view_changes) { 0 } else { u64::MAX };
    let viewer = roster.viewers.at(at);
    let blocks = roster.blocks();
    let due = blocks.iter().zip(viewer.seen.iter().zip(&viewer.unsure)).map(|(block, (seen, unsure))| {
        let near = if card.removed { 0 } else { block.near(card.position) };
        let doubtful = (near | seen) & (block.strayed | unsure | recheck);
        ((near ^ seen) | doubtful | block.carrying) & !block.players
    });
    let mut concerned: Vec<u32> = seats(due).collect();
    concerned.retain(|&seat| {
        let (block, at) = (&blocks[seat as usize / BLOCK], seat as usize % BLOCK);
        viewer.sees(seat) || block.carrying >> at & 1 != 0 || card.covers(chunk_of([block.x[at], 0.0, block.z[at]]))
    });
    for &seat in roster.players() {
        let row = roster.row(seat);
        if let Owner::Player(owner) = row.owner
            && owner != card.id
            && let Some(subject) = peers.card(owner)
            && sight.shows_player(subject, row.range) != viewer.sees(seat)
        {
            concerned.push(seat);
        }
    }
    roster.rank(&mut concerned);
    concerned
}

fn riding_of(entities: &Entities, peers: &Peers, owner: Owner, entity: i32) -> Riding {
    match owner {
        Owner::Player(owner) => player_riding(entities, peers, owner),
        Owner::Entity => entities.riding(entity),
    }
}

fn refresh_sight(sight: &Sight, (level, seat, at): (usize, u32, usize), roster: &mut Roster, peers: &Peers, entities: &[Entities]) {
    let viewer = sight.card.id;
    let Some((row, tracked, viewers)) = roster.at(seat) else {
        return;
    };
    let (entity, owner) = (row.id, row.owner);
    if owner == Owner::Player(viewer) {
        return;
    }
    let subject = match owner {
        Owner::Player(owner) => match (peers.card(owner), player_of(peers, owner)) {
            (Some(card), Some(player)) => Some((card, player)),
            _ => return,
        },
        Owner::Entity => None,
    };
    let (position, carrying) = match subject {
        Some((card, _)) => (card.position, false),
        None => match entities[level].spot_in_slot(entity, row.slot) {
            Some(spot) => (spot.position, spot.carrying),
            None => return,
        },
    };
    let effective_range = if carrying { row.range.max(entities[level].widest_passenger_range(entity) * BLOCKS_PER_CHUNK) } else { row.range };
    let watching = viewers.at_mut(at);
    let chunk = chunk_of(position);
    let near = is_within(sight.reach(effective_range), sight.card.position, position);
    let shown = subject.map_or(!sight.card.removed, |(card, _)| card.is_shown_to(sight.card));
    let seen = watching.sees(seat);
    let visible = near && shown && sight.tracks(chunk);
    watching.note(seat, visible, subject.is_none() && chunk != row.chunk());
    let commands = sight.commands;
    match (visible, seen) {
        (true, false) => {
            let player = subject.map(|(_, player)| player);
            let subject: &dyn Subject = match player {
                Some(player) => player,
                None => match entities[level].get(entity) {
                    Some(entity) => entity,
                    None => {
                        watching.note(seat, false, true);
                        return;
                    }
                },
            };
            let live = subject.live();
            let index = tracked.seen_by.binary_search(&viewer).unwrap_or_else(|index| index);
            tracked.seen_by.insert(index, viewer);
            let shot_owner = match owner {
                Owner::Entity => entities[level].get(entity).and_then(|shot| shot_owner_id(entities, peers.keys().filter_map(|&id| player_of(peers, id)), shot)),
                Owner::Player(_) => None,
            };
            let data = shot_owner.unwrap_or_else(|| subject.add_entity_data());
            let riding = riding_of(&entities[level], peers, owner, entity);
            for packet in tracked.synced.pairing(&live, subject, (tracked.kind, data), &riding) {
                send(commands, packet);
            }
            if let Some(packet) = entities[level].get(entity).and_then(crate::game::entities::mob::boss_bar_added) {
                send(commands, packet);
            }
            if let Some(Bar::Aether(_)) = tracked.boss_bar.as_deref()
                && let Some(entity) = entities[level].get(entity)
            {
                for packet in crate::game::entities::mob::aether::boss::seen(entity, viewer, sight.watching.uuid()) {
                    send(commands, packet);
                }
            }
            if crate::modded::aether::present() {
                let worn = match player {
                    Some(player) => player.aether().map(|aether| aether.accessories.full_packet(entity)),
                    None => crate::game::aether_players::worn_by_mob(&entities[level], entity),
                };
                if let Some(packet) = worn {
                    send(commands, packet);
                }
            }
        }
        (false, true) => {
            if let Ok(index) = tracked.seen_by.binary_search(&viewer) {
                tracked.seen_by.remove(index);
            }
            for packet in unpairing(entity, tracked.boss_bar.as_deref(), viewer) {
                send(commands, packet);
            }
        }
        _ => {}
    }
}
