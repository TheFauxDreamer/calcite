use super::ChunkPos;
use super::status::ChunkStatus;
use crate::world::pos_hash::PosMap;

pub(super) type Rank = (u8, u64, u8);

#[derive(Default)]
pub(super) struct StepQueue {
    woken: Vec<ChunkPos>,
    retries: Vec<ChunkPos>,
    waiting: PosMap<ChunkPos, Vec<ChunkPos>>,
    checked: PosMap<ChunkPos, (ChunkStatus, usize)>,
    ranks: PosMap<ChunkPos, Rank>,
}

impl StepQueue {
    pub(super) fn restart(&mut self, ranks: PosMap<ChunkPos, Rank>) {
        self.woken.clear();
        self.retries.clear();
        self.waiting.clear();
        self.ranks = ranks;
    }

    pub(super) fn has_woken(&self) -> bool {
        !self.woken.is_empty()
    }

    pub(super) fn wake(&mut self, pos: ChunkPos) {
        self.woken.push(pos);
    }

    pub(super) fn changed(&mut self, pos: ChunkPos) {
        self.woken.push(pos);
        if let Some(waiting) = self.waiting.remove(&pos) {
            self.woken.extend(waiting);
        }
    }

    pub(super) fn wait_for(&mut self, needed: ChunkPos, pos: ChunkPos) {
        self.waiting.entry(needed).or_default().push(pos);
    }

    pub(super) fn retry(&mut self, pos: ChunkPos) {
        self.retries.push(pos);
    }

    pub(super) fn take_woken(&mut self) -> Vec<ChunkPos> {
        let mut woken = std::mem::take(&mut self.woken);
        woken.append(&mut self.retries);
        woken
    }

    pub(super) fn rank(&self, pos: ChunkPos) -> Option<Rank> {
        self.ranks.get(&pos).copied()
    }

    pub(super) fn drop_rank(&mut self, pos: ChunkPos) {
        self.ranks.remove(&pos);
    }

    pub(super) fn checked(&self, pos: ChunkPos, status: ChunkStatus) -> usize {
        self.checked.get(&pos).filter(|(checked, _)| *checked == status).map_or(0, |&(_, count)| count)
    }

    pub(super) fn note_checked(&mut self, pos: ChunkPos, status: ChunkStatus, count: usize) {
        self.checked.insert(pos, (status, count));
    }

    pub(super) fn forget_checked(&mut self) {
        self.checked.clear();
    }
}
