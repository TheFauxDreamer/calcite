use super::connection::Connection;
use super::lookout::Lookout;
use super::postings::Postings;
use super::settled::{Pair, Settled, Turns};
use super::waypoint_row::Row;
use crate::game::play::{WaypointReceiver, WaypointSource};
use crate::messages::ConnectionId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Transmitter {
    Player(ConnectionId),
    Entity(i32),
}

struct Receiver {
    id: ConnectionId,
    listed: bool,
    tidy: bool,
    seat: usize,
    row: Row,
}

#[derive(Default)]
pub struct Waypoints {
    receivers: Vec<Receiver>,
    waypoints: Vec<Transmitter>,
    sorted: Vec<Transmitter>,
    changes: u64,
    settled: Settled,
}

impl Waypoints {
    pub fn transmitters(&self) -> &[Transmitter] {
        &self.waypoints
    }

    pub fn tracks(&self, waypoint: Transmitter) -> bool {
        self.sorted.binary_search(&waypoint).is_ok()
    }

    pub fn track_waypoint(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        if let Err(index) = self.sorted.binary_search(&waypoint) {
            self.sorted.insert(index, waypoint);
            self.waypoints.push(waypoint);
            self.changes += 1;
        }
        self.remake_connections(lookout, waypoint);
    }

    pub fn update_waypoint(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        let Ok(rank) = self.sorted.binary_search(&waypoint) else {
            return;
        };
        if !lookout.locator_bar {
            return;
        }
        let turn = match waypoint {
            Transmitter::Player(id) => lookout.turn(id, self.settled.seat(rank)),
            Transmitter::Entity(_) => 0,
        };
        let Some(source) = lookout.source(waypoint, &mut 0) else {
            return;
        };
        let mut postings = Postings::default();
        let mut unconnected = Vec::new();
        for (index, receiver) in self.receivers.iter_mut().enumerate() {
            if !receiver.listed || Transmitter::Player(receiver.id) == waypoint {
                continue;
            }
            let pair = Pair { rank, receiver: index, turns: Turns::of(turn, lookout.turn(receiver.id, &mut receiver.seat)) };
            if self.settled.holds(pair) {
                continue;
            }
            let Some(sight) = lookout.receiver(receiver.id, &mut receiver.seat) else {
                continue;
            };
            match receiver.row.find_near(rank, &waypoint) {
                Ok(at) if receiver.row.refresh(lookout, (receiver.id, at), (&source, &sight), &mut postings) => {
                    self.settled.note(pair, Some(receiver.row.connection(at)), (&source, &sight));
                }
                _ => unconnected.push((pair, sight)),
            }
        }
        for (pair, sight) in unconnected {
            let receiver = &mut self.receivers[pair.receiver];
            receiver.connect(lookout, waypoint, &source, &sight);
            self.settled.note(pair, receiver.linked(&waypoint), (&source, &sight));
        }
    }

    pub fn untrack_waypoint(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        if let Some(source) = lookout.source(waypoint, &mut 0) {
            for receiver in self.receivers.iter_mut().filter(|receiver| receiver.listed) {
                if receiver.row.remove(&waypoint).is_some() {
                    lookout.send(receiver.id, Connection::disconnect(&source, lookout.tuning));
                }
            }
        }
        self.waypoints.retain(|&other| other != waypoint);
        self.sorted.retain(|&other| other != waypoint);
        self.changes += 1;
        self.unsettle();
    }

    pub fn add_player(&mut self, lookout: &Lookout, player: ConnectionId) {
        let index = self.find_or_add(player);
        let receiver = &mut self.receivers[index];
        receiver.listed = true;
        for &waypoint in &self.waypoints {
            receiver.remake(lookout, waypoint);
        }
        self.unsettle();
        if lookout.source(Transmitter::Player(player), &mut 0).is_some_and(|source| source.transmit_range > 0.0) {
            self.track_waypoint(lookout, Transmitter::Player(player));
        }
    }

    pub fn update_player(&mut self, lookout: &Lookout, player: ConnectionId) {
        if !lookout.locator_bar {
            return;
        }
        let index = self.find_or_add(player);
        let receiver = &mut self.receivers[index];
        let turn = lookout.turn(player, &mut receiver.seat);
        let Some(sight) = lookout.receiver(player, &mut receiver.seat) else {
            return;
        };
        let mut postings = Postings::default();
        let mut at = 0;
        if receiver.tidy {
            for (rank, waypoint) in self.sorted.iter().enumerate().take(self.settled.players()) {
                let Transmitter::Player(transmitter) = *waypoint else {
                    continue;
                };
                let pair = Pair { rank, receiver: index, turns: Turns::of(lookout.turn(transmitter, self.settled.seat(rank)), turn) };
                if transmitter == player || self.settled.holds(pair) {
                    continue;
                }
                if let Ok(at) = receiver.row.find_near(rank, waypoint)
                    && let Some(source) = receiver.row.source(lookout, at)
                {
                    let kept = receiver.row.refresh(lookout, (player, at), (&source, &sight), &mut postings);
                    self.settled.note(pair, kept.then(|| receiver.row.connection(at)), (&source, &sight));
                }
            }
            at = if self.sorted.len() == self.settled.players() { receiver.row.len() } else { receiver.row.first_entity() };
        } else {
            self.settled.forget_receiver(index);
        }
        while at < receiver.row.len() {
            let kept = match receiver.row.source(lookout, at) {
                Some(source) => receiver.row.refresh(lookout, (player, at), (&source, &sight), &mut postings),
                None => true,
            };
            if kept {
                at += 1;
            }
        }
        if receiver.row.joins(&self.sorted, self.changes, player) {
            return;
        }
        for &waypoint in self.waypoints.iter().filter(|&&waypoint| waypoint != Transmitter::Player(player)) {
            if receiver.row.find(&waypoint).is_err()
                && let Some(source) = lookout.source(waypoint, &mut 0)
            {
                receiver.connect(lookout, waypoint, &source, &sight);
                receiver.tidy &= receiver.linked(&waypoint).is_none();
            }
        }
        if !receiver.tidy {
            self.settled.forget_receiver(index);
            receiver.tidy = receiver.row.is_within(&self.sorted);
        }
    }

    pub fn update_all_players(&mut self, lookout: &Lookout) {
        for index in 0..self.receivers.len() {
            if self.receivers[index].listed {
                self.update_player(lookout, self.receivers[index].id);
            }
        }
    }

    pub fn break_all_connections(&mut self, lookout: &Lookout) {
        for receiver in &mut self.receivers {
            for waypoint in receiver.row.clear() {
                if let Some(source) = lookout.source(waypoint, &mut 0) {
                    lookout.send(receiver.id, Connection::disconnect(&source, lookout.tuning));
                }
            }
        }
        self.unsettle();
    }

    pub fn remove_player(&mut self, lookout: &Lookout, player: ConnectionId) {
        if let Some(index) = self.receiver_index(player) {
            for waypoint in self.receivers[index].row.clear() {
                if let Some(source) = lookout.source(waypoint, &mut 0) {
                    lookout.send(player, Connection::disconnect(&source, lookout.tuning));
                }
            }
        }
        self.untrack_waypoint(lookout, Transmitter::Player(player));
        self.receivers.retain(|receiver| receiver.id != player);
        self.unsettle();
    }

    pub fn remake_connections(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        for receiver in self.receivers.iter_mut().filter(|receiver| receiver.listed) {
            receiver.remake(lookout, waypoint);
        }
        self.unsettle();
    }

    fn unsettle(&mut self) {
        let players = self.sorted.partition_point(|waypoint| matches!(waypoint, Transmitter::Player(_)));
        self.settled.reshape(players, self.receivers.len());
        for receiver in &mut self.receivers {
            receiver.tidy = receiver.row.is_within(&self.sorted);
        }
    }

    fn receiver_index(&self, player: ConnectionId) -> Option<usize> {
        self.receivers.iter().position(|receiver| receiver.id == player)
    }

    fn find_or_add(&mut self, player: ConnectionId) -> usize {
        self.receiver_index(player).unwrap_or_else(|| {
            self.receivers.push(Receiver { id: player, listed: false, tidy: true, seat: 0, row: Row::default() });
            self.unsettle();
            self.receivers.len() - 1
        })
    }
}

impl Receiver {
    fn linked(&self, waypoint: &Transmitter) -> Option<&Connection> {
        self.row.find(waypoint).ok().map(|at| self.row.connection(at))
    }

    fn remake(&mut self, lookout: &Lookout, waypoint: Transmitter) {
        if Transmitter::Player(self.id) == waypoint || !lookout.locator_bar {
            return;
        }
        let Some(source) = lookout.source(waypoint, &mut 0) else {
            return;
        };
        let Some(sight) = lookout.receiver(self.id, &mut self.seat) else {
            return;
        };
        self.connect(lookout, waypoint, &source, &sight);
    }

    fn connect(&mut self, lookout: &Lookout, waypoint: Transmitter, source: &WaypointSource, sight: &WaypointReceiver) {
        match Connection::make(source, sight, lookout.tuning, &|| lookout.emblem(waypoint)) {
            Some(connection) => {
                lookout.send(self.id, connection.connect(source, lookout.tuning));
                self.row.insert(waypoint, connection);
            }
            None => {
                if self.row.remove(&waypoint).is_some() {
                    lookout.send(self.id, Connection::disconnect(source, lookout.tuning));
                }
            }
        }
    }
}
