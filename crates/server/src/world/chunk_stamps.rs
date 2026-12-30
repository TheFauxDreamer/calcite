type ChunkPos = (i32, i32);

const SIDE_BITS: u32 = 6;
const SIDE: i32 = 1 << SIDE_BITS;
const SLOTS: usize = 1 << (2 * SIDE_BITS);

pub struct ChunkStamps {
    marks: Box<[u64]>,
    owners: Box<[[i32; 2]]>,
    evicted: Box<[u64]>,
}

impl Default for ChunkStamps {
    fn default() -> ChunkStamps {
        ChunkStamps { marks: vec![0; SLOTS].into(), owners: vec![[0; 2]; SLOTS].into(), evicted: vec![0; SLOTS].into() }
    }
}

impl ChunkStamps {
    pub fn mark(&mut self, pos: ChunkPos, clock: u64) {
        let slot = usize::from(ChunkStamps::slot(pos));
        let mark = std::mem::replace(&mut self.marks[slot], clock);
        if self.owners[slot] != [pos.0, pos.1] || mark == 0 {
            self.owners[slot] = [pos.0, pos.1];
            self.evicted[slot] = if mark == 0 { clock } else { mark };
        }
    }

    #[inline]
    pub fn quiet_since(&self, pos: ChunkPos, clock: u64) -> bool {
        let slot = ChunkStamps::slot(pos);
        self.slot_quiet_since(slot, clock) || self.owners[usize::from(slot)] != [pos.0, pos.1] && self.evicted[usize::from(slot)] <= clock
    }

    #[inline(always)]
    pub fn slot_quiet_since(&self, slot: u16, clock: u64) -> bool {
        self.marks[usize::from(slot)] <= clock
    }

    pub fn slot((x, z): ChunkPos) -> u16 {
        ((x & (SIDE - 1)) << SIDE_BITS | (z & (SIDE - 1))) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::ChunkStamps;

    #[test]
    fn a_change_is_seen_only_by_its_own_chunk() {
        let mut stamps = ChunkStamps::default();
        stamps.mark((-3, 7), 12);
        assert!(!stamps.quiet_since((-3, 7), 11));
        assert!(stamps.quiet_since((-3, 7), 12));
        assert!(stamps.quiet_since((-2, 7), 0));
        assert!(!stamps.quiet_since((-3 + 64, 7), 11));
    }

    #[test]
    fn a_chunk_far_away_keeps_its_stamp_when_another_takes_its_slot() {
        let mut stamps = ChunkStamps::default();
        stamps.mark((5, 9), 3);
        stamps.mark((5 + 64, 9), 20);
        stamps.mark((5 + 64, 9), 25);
        assert!(stamps.quiet_since((5, 9), 3));
        assert!(!stamps.quiet_since((5, 9), 2));
        assert!(!stamps.quiet_since((5 + 64, 9), 20));
        stamps.mark((5, 9), 30);
        assert!(!stamps.quiet_since((5 + 64, 9), 24));
        assert!(stamps.quiet_since((5 + 64, 9), 25));
        assert!(!stamps.quiet_since((5, 9), 29));
    }
}
