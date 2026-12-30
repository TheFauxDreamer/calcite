use std::time::Duration;

use super::join::Session;
use super::window::missed_sync;

#[derive(Default)]
pub struct Stepping {
    armed: bool,
    started: bool,
    last: Option<i64>,
    ended: bool,
}

impl Stepping {
    pub fn arm(&mut self) {
        *self = Stepping { armed: true, ..Stepping::default() };
    }

    pub fn ticking_step(&mut self) {
        self.started |= self.armed;
    }

    pub fn time_sync(&mut self, game_time: i64) {
        if !self.started || self.ended {
            return;
        }
        self.ended = self.last == Some(game_time);
        self.last = Some(game_time);
    }

    pub fn take_ended(&mut self) -> bool {
        let ended = self.ended;
        if ended {
            *self = Stepping::default();
        }
        ended
    }

    pub fn disarm(&mut self) {
        *self = Stepping::default();
    }
}

const SYNC_LIMIT: Duration = Duration::from_secs(5);

const FORCED_SEND_SYNCS: u64 = 3;

pub fn synced_step(session: &mut Session, label: &str, packets: &[Vec<u8>], quiet: Duration) -> u64 {
    let next = session.transcript.time_syncs + 1;
    step_at_sync(session, next, label, packets, quiet);
    next
}

pub fn step_at_sync(session: &mut Session, sync: u64, label: &str, packets: &[Vec<u8>], quiet: Duration) {
    if session.transcript.time_syncs >= sync || !session.listen_for_sync(sync, SYNC_LIMIT) {
        session.transcript.note(missed_sync(label));
    }
    session.step(label, packets, quiet);
}

/// A burst sent right after a tick's time sync, so that the server handles all of it before the tick after ends.
pub fn burst_after_sync(session: &mut Session, label: &str, packets: &[Vec<u8>]) {
    let next = session.transcript.time_syncs + 1;
    if !session.listen_for_sync(next, SYNC_LIMIT) {
        session.transcript.note(missed_sync(label));
    }
    session.burst(label, packets);
}

pub fn in_forced_send_phase(session: &Session, summoned: u64) -> u64 {
    let passed = session.transcript.time_syncs + 1 - summoned;
    summoned + passed.div_ceil(FORCED_SEND_SYNCS) * FORCED_SEND_SYNCS
}

pub fn step_ticks_at_sync(session: &mut Session, sync: u64, label: &str, packets: &[Vec<u8>]) {
    if session.transcript.time_syncs >= sync || !session.listen_for_sync(sync, SYNC_LIMIT) {
        session.transcript.note(missed_sync(label));
    }
    session.step_ticks(label, packets);
}
