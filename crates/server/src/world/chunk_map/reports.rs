use std::collections::VecDeque;

use super::holders::FullStatus;
use super::{ChunkMap, ChunkPos, Readiness};

#[derive(Clone, Copy)]
enum Report {
    Ticking(ChunkPos),
    Confirmed(ChunkPos, FullStatus),
}

impl Report {
    fn pos(self) -> ChunkPos {
        match self {
            Report::Ticking(pos) | Report::Confirmed(pos, _) => pos,
        }
    }
}

#[derive(Default)]
pub struct Reports {
    queue: VecDeque<Report>,
    scheduled: Vec<(ChunkPos, FullStatus)>,
    shown: crate::world::pos_hash::PosMap<ChunkPos, FullStatus>,
    heard: Vec<(ChunkPos, FullStatus)>,
}

impl Reports {
    pub(super) fn queued(&self) -> usize {
        self.queue.len()
    }
}

impl ChunkMap {
    pub(super) fn level_reported(&mut self, pos: ChunkPos, old: u8, new: u8) {
        let (was, now) = (FullStatus::of_level(old), FullStatus::of_level(new));
        let mut cancelled = now < was;
        for status in [FullStatus::Full, FullStatus::BlockTicking, FullStatus::EntityTicking] {
            if was < status && status <= now {
                self.reports.scheduled.push((pos, status));
                cancelled = true;
            }
        }
        if cancelled && let Some(holder) = self.holders.get_mut(&pos) {
            holder.confirming = None;
        }
        if now < was {
            self.show(pos, now);
        }
    }

    pub(super) fn schedule_confirmations(&mut self, from: usize) {
        for (pos, status) in std::mem::take(&mut self.reports.scheduled) {
            let Some(holder) = self.holders.get_mut(&pos) else {
                continue;
            };
            let complete = match status {
                FullStatus::Full => holder.promoted >= FullStatus::Full,
                FullStatus::EntityTicking => holder.promoted == FullStatus::EntityTicking,
                FullStatus::Inaccessible | FullStatus::BlockTicking => false,
            };
            holder.confirming = (!complete).then_some(status);
            if complete {
                self.reports.queue.push_back(Report::Confirmed(pos, status));
            }
        }
        let holders = &self.holders;
        self.reports.queue.make_contiguous()[from..].sort_by_key(|report| holders.get(&report.pos()).map_or(u8::MAX, |holder| holder.level));
    }

    pub(super) fn confirm(&mut self, pos: ChunkPos, status: FullStatus) {
        if let Some(holder) = self.holders.get_mut(&pos)
            && holder.confirming == Some(status)
        {
            holder.confirming = None;
            self.reports.queue.push_back(Report::Confirmed(pos, status));
        }
    }

    pub(super) fn ticking_reached(&mut self, pos: ChunkPos) {
        self.reports.queue.push_back(Report::Ticking(pos));
    }

    pub fn run_report(&mut self) -> bool {
        match self.reports.queue.pop_front() {
            Some(Report::Ticking(pos)) => self.confirm(pos, FullStatus::BlockTicking),
            Some(Report::Confirmed(pos, status)) => self.show(pos, status),
            None => return false,
        }
        true
    }

    fn show(&mut self, pos: ChunkPos, status: FullStatus) {
        if status == FullStatus::Inaccessible {
            self.reports.shown.remove(&pos);
        } else {
            self.reports.shown.insert(pos, status);
        }
        self.reports.heard.push((pos, status));
        self.news.note(pos);
    }

    pub fn take_shown(&mut self) -> Vec<(ChunkPos, FullStatus)> {
        std::mem::take(&mut self.reports.heard)
    }

    pub fn entities_shown(&self, pos: ChunkPos) -> bool {
        self.reports.shown.contains_key(&pos)
    }

    pub fn can_position_tick(&self, pos: ChunkPos) -> bool {
        self.reports.shown.get(&pos) == Some(&FullStatus::EntityTicking)
    }

    pub fn awaits_entities(&self, pos: ChunkPos) -> bool {
        if self.entities_shown(pos) {
            return true;
        }
        let queued = |report: &Report| matches!(report, Report::Confirmed(at, status) if *at == pos && *status >= FullStatus::Full);
        if self.reports.queue.iter().any(queued) {
            return true;
        }
        let Some(holder) = self.holders.get(&pos).filter(|holder| holder.promoted >= FullStatus::Full) else {
            return false;
        };
        match holder.confirming {
            Some(FullStatus::BlockTicking) => self.range_readiness(pos, 1) != Readiness::Unavailable,
            Some(FullStatus::EntityTicking) => self.range_readiness(pos, 2) != Readiness::Unavailable,
            _ => false,
        }
    }
}
