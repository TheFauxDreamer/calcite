use super::connection::Connection;
use crate::game::play::{WaypointReceiver, WaypointSource};

const UNSETTLED: u64 = 0;

#[derive(Default)]
pub struct Settled {
    pairs: Vec<u64>,
    seats: Vec<usize>,
    receivers: usize,
}

#[derive(Clone, Copy)]
pub struct Pair {
    pub rank: usize,
    pub receiver: usize,
    pub turns: Turns,
}

#[derive(Clone, Copy)]
pub struct Turns(u64);

impl Turns {
    pub fn of(source: u32, receiver: u32) -> Turns {
        Turns(if source == 0 || receiver == 0 { UNSETTLED } else { u64::from(source) << 32 | u64::from(receiver) })
    }
}

impl Settled {
    pub fn reshape(&mut self, players: usize, receivers: usize) {
        self.receivers = receivers;
        self.pairs.clear();
        self.pairs.resize(players * receivers, UNSETTLED);
        self.seats.resize(players, 0);
    }

    pub fn players(&self) -> usize {
        self.seats.len()
    }

    pub fn seat(&mut self, rank: usize) -> &mut usize {
        &mut self.seats[rank]
    }

    pub fn holds(&self, Pair { rank, receiver, turns }: Pair) -> bool {
        turns.0 != UNSETTLED && rank < self.seats.len() && self.pairs[rank * self.receivers + receiver] == turns.0
    }

    pub fn note(&mut self, Pair { rank, receiver, turns }: Pair, link: Option<&Connection>, (source, sight): (&WaypointSource, &WaypointReceiver)) {
        if rank < self.seats.len() {
            let settles = turns.0 != UNSETTLED && Connection::settles(link, source, sight);
            self.pairs[rank * self.receivers + receiver] = if settles { turns.0 } else { UNSETTLED };
        }
    }

    pub fn forget_receiver(&mut self, receiver: usize) {
        for pair in self.pairs.iter_mut().skip(receiver).step_by(self.receivers.max(1)) {
            *pair = UNSETTLED;
        }
    }
}
