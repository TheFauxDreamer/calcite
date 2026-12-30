use std::ops::Deref;

use calcite_world::pos_hash::PosMap;

use super::play::Card;
use super::{Listener, Peer};
use crate::messages::ConnectionId;

const NO_SEAT: usize = usize::MAX;

#[derive(Default)]
pub(super) struct Peers {
    map: PosMap<ConnectionId, Peer>,
    clock: u64,
    cards: Vec<Card>,
    touched: Vec<ConnectionId>,
    turn: u32,
}

pub(super) struct Seating {
    seat: usize,
    touched: bool,
}

impl Default for Seating {
    fn default() -> Seating {
        Seating { seat: NO_SEAT, touched: false }
    }
}

impl Deref for Peers {
    type Target = PosMap<ConnectionId, Peer>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

fn next_turn(turn: &mut u32) -> u32 {
    *turn = turn.wrapping_add(1).max(1);
    *turn
}

impl Peers {
    pub fn get_mut(&mut self, id: &ConnectionId) -> Option<&mut Peer> {
        self.clock += 1;
        let peer = self.map.get_mut(id)?;
        peer.stamp = self.clock;
        if !peer.seating.touched {
            peer.seating.touched = true;
            self.touched.push(*id);
        }
        Some(peer)
    }

    pub fn insert(&mut self, id: ConnectionId, mut peer: Peer) -> Option<Peer> {
        self.clock += 1;
        peer.stamp = self.clock;
        peer.seating = Seating { seat: NO_SEAT, touched: true };
        self.touched.push(id);
        let replaced = self.map.insert(id, peer);
        if let Some(replaced) = &replaced {
            self.leave(replaced.seating.seat);
        }
        replaced
    }

    pub fn remove(&mut self, id: &ConnectionId) -> Option<Peer> {
        self.clock += 1;
        let peer = self.map.remove(id)?;
        self.leave(peer.seating.seat);
        Some(peer)
    }

    pub fn stamp(&self, id: &ConnectionId) -> Option<u64> {
        self.map.get(id).map(|peer| peer.stamp)
    }

    pub fn deal(&mut self) {
        while let Some(id) = self.touched.pop() {
            let Some(peer) = self.map.get_mut(&id) else {
                continue;
            };
            peer.seating.touched = false;
            let seat = peer.seating.seat;
            match (&peer.listener, self.cards.get_mut(seat)) {
                (Listener::Play(player), Some(card)) => {
                    let mut fresh = player.card(id);
                    fresh.turn = if card.looks_alike_from_afar(&fresh) { card.turn } else { next_turn(&mut self.turn) };
                    *card = fresh;
                }
                (Listener::Play(player), None) => {
                    peer.seating.seat = self.cards.len();
                    let mut fresh = player.card(id);
                    fresh.turn = next_turn(&mut self.turn);
                    self.cards.push(fresh);
                }
                (_, Some(_)) => {
                    peer.seating.seat = NO_SEAT;
                    self.leave(seat);
                }
                (_, None) => {}
            }
        }
    }

    pub fn card(&self, id: ConnectionId) -> Option<&Card> {
        self.cards.get(self.map.get(&id)?.seating.seat)
    }

    pub fn lack_player(&self, uuid: u128) -> bool {
        self.touched.is_empty() && !self.cards.iter().any(|card| card.has_uuid(uuid))
    }

    pub fn card_near(&self, hint: &mut usize, id: ConnectionId) -> Option<&Card> {
        if self.cards.get(*hint).is_none_or(|card| card.id != id) {
            *hint = self.map.get(&id)?.seating.seat;
        }
        self.cards.get(*hint)
    }

    fn leave(&mut self, seat: usize) {
        if seat >= self.cards.len() {
            return;
        }
        self.cards.swap_remove(seat);
        if let Some(peer) = self.cards.get(seat).and_then(|moved| self.map.get_mut(&moved.id)) {
            peer.seating.seat = seat;
        }
    }
}
